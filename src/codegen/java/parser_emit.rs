//! JAVA parser-side emitters: CST node, parser struct,
//! rule/alt/block fns, entry point, and errors. Split from `java.rs`.
use super::{DEFAULT_MAX_DEPTH};


use crate::analysis::ProcessedGrammar;
use crate::analysis::first_follow::string_literal_to_token_name;
use crate::codegen::{collect_alt_blocks, escape_string, pascal_case, };
use crate::grammar::ast::*;

pub(super) fn gen_node_class(w: &mut crate::codegen::CodeWriter, name: &str, _pg: &ProcessedGrammar) {
    w.line(&format!("public static class {}Node {{", name));
    w.indent();
    w.line("public final String kind;");
    w.line(&format!("public final List<{}Node> children = new ArrayList<>();", name));
    w.line("public String text;");
    w.line(&format!("public {}TokenKind tokenKind;", name));
    w.blank();

    w.line(&format!("public {}Node(String kind) {{", name));
    w.indent();
    w.line("this.kind = kind;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("public void addChild({}Node child) {{", name));
    w.indent();
    w.line("children.add(child);");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("@Override");
    w.line("public String toString() {");
    w.indent();
    w.line("return toString(0);");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("public String toString(int indent) {");
    w.indent();
    w.line("StringBuilder sb = new StringBuilder();");
    w.line("sb.append(\" \".repeat(indent)).append(kind);");
    w.line("if (text != null) sb.append(\": '\").append(text).append(\"'\");");
    w.line("sb.append('\\n');");
    w.line(&format!("for ({}Node child : children) sb.append(child.toString(indent + 2));", name));
    w.line("return sb.toString();");
    w.dedent();
    w.line("}");

    w.dedent();
    w.line("}");
    w.blank();
}

pub(super) fn gen_parser_inner(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    w.line(&format!("private final List<{}Token> tokens;", name));
    w.line("private int pos;");
    w.line("private int depth;");
    w.line(&format!("private int depthLimit = {};", DEFAULT_MAX_DEPTH));
    w.blank();

    w.line(&format!("public {}Parser(List<{}Token> tokens) {{", name, name));
    w.indent();
    w.line("this.tokens = tokens;");
    w.line("this.pos = 0;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("/** Cap rule-nesting depth; deeply nested input throws instead of overflowing the stack. */");
    w.line("public void setDepthLimit(int limit) {");
    w.indent();
    w.line("this.depthLimit = limit;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("public {}Node parse() {{", name));
    w.indent();
    let all_parser_rules: Vec<&Rule> = pg.transformed_rules.iter().chain(
        pg.grammar.parser_rules().into_iter().filter(|r| !pg.transformed_rules.iter().any(|tr| tr.name == r.name))
    ).collect();
    if let Some(first) = all_parser_rules.first() {
        w.line(&format!("return parse{}();", pascal_case(&first.name)));
    } else {
        w.line("throw new RuntimeException(\"No parser rules defined\");");
    }
    w.dedent();
    w.line("}");
    w.blank();

    w.line("/** Parse `input` end-to-end: run the lexer, then the parser. */");
    w.line(&format!("public static {}Node parseInput(String input) {{", name));
    w.indent();
    w.line(&format!("{}Lexer lexer = new {}Lexer(input);", name, name));
    w.line(&format!("List<{}Token> tokens = lexer.tokenize();", name));
    w.line(&format!("return new {}Parser(tokens).parse();", name));
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("private {}Token current() {{", name));
    w.indent();
    w.line("while (pos + 1 < tokens.size() && tokens.get(pos).channel != 0) { pos++; }");
    w.line("return pos < tokens.size() ? tokens.get(pos) : tokens.get(tokens.size() - 1);");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("private {}Token matchToken({}TokenKind kind) {{", name, name));
    w.indent();
    w.line("if (current().kind == kind) { return tokens.get(pos++); }");
    w.line("return null;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("private {}Token expect({}TokenKind kind) {{", name, name));
    w.indent();
    w.line(&format!("{}Token tok = matchToken(kind);", name));
    w.line("if (tok != null) return tok;");
    w.line(&format!("{}Token cur = current();", name));
    w.line("throw new RuntimeException(String.format(\"Unexpected token %%s ('%%s') at %%d:%%d\", cur.kind, cur.text, cur.line, cur.col));");
    w.dedent();
    w.line("}");
    w.blank();

    // Collect every AltBlock reachable through quantifier/group elements in
    // parser rules so each gets a `blk<N>` matcher — the parser-side
    // equivalent of alternative-set backtracking.
    let mut pblocks: Vec<&AltBlock> = Vec::new();
    for rule in &all_parser_rules {
        for alt in &rule.alternatives {
            collect_alt_blocks(&alt.elements, &mut pblocks);
        }
    }
    let pblock_ids: std::collections::HashMap<usize, usize> = pblocks
        .iter()
        .enumerate()
        .map(|(i, b)| (*b as *const AltBlock as usize, i))
        .collect();
    let pblock_ids = &pblock_ids;

    for rule in &all_parser_rules {
        gen_parser_rule_fn(w, name, rule, pblock_ids);
    }

    gen_parser_block_fns(w, name, &pblocks, pblock_ids);

    // Depth-checked wrappers: every rule invocation funnels through
    // `parse<R>` so nesting depth is counted once per rule call.
    for rule in &all_parser_rules {
        let pascal = pascal_case(&rule.name);
        w.line(&format!("private {}Node parse{}() {{", name, pascal));
        w.indent();
        w.line("depth++;");
        w.line("if (depth > depthLimit) {");
        w.indent();
        w.line("depth--;");
        w.line("throw new RuntimeException(\"Maximum parse depth \" + depthLimit + \" exceeded\");");
        w.dedent();
        w.line("}");
        w.line("try {");
        w.indent();
        w.line(&format!("return parse{}Inner();", pascal));
        w.dedent();
        w.line("} finally {");
        w.indent();
        w.line("depth--;");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
        w.blank();
    }
}

fn gen_parser_rule_fn(
    w: &mut crate::codegen::CodeWriter,
    name: &str,
    rule: &Rule,
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    if rule.alternatives.len() > 1 && crate::codegen::needs_alt_trials(rule) {
        for (j, alt) in rule.alternatives.iter().enumerate() {
            gen_parse_alt_fn(w, name, rule, j, alt, block_ids);
        }
        gen_parser_trial_fn(w, name, rule);
        return;
    }

    let method = format!("parse{}Inner", pascal_case(&rule.name));
    w.line(&format!("private {}Node {}() {{", name, method));
    w.indent();
    w.line(&format!("{}Node node = new {}Node(\"{}\");", name, name, rule.name));

    if rule.alternatives.len() == 1 {
        gen_parse_elements(w, name, &rule.alternatives[0].elements, block_ids);
        w.line("return node;");
    } else {
        w.line("switch (current().kind) {");
        w.indent();
        for alt in &rule.alternatives {
            let first_elem = alt.elements.first();
            let match_arm = if let Some(elem) = first_elem {
                match &elem.kind {
                    ElementKind::TokenRef(tok) => format!("case {}:", tok),
                    ElementKind::StringLiteral(lit) => {
                        let tok_name = string_literal_to_token_name(lit);
                        format!("case {}:", tok_name)
                    }
                    _ => "default:".to_string(),
                }
            } else {
                "default:".to_string()
            };
            w.line(&match_arm);
            w.indent();
            gen_parse_elements(w, name, &alt.elements, block_ids);
            w.line("return node;");
            w.dedent();
        }
        w.line("default:");
        w.indent();
        w.line("throw new RuntimeException(\"Unexpected token: \" + current().kind);");
        w.dedent();
        w.dedent();
        w.line("}");
    }

    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit `parse<Rulename>Alt<j>` — a single-alternative attempt for the
/// backtracking dispatcher. Each attempt builds its own node so a failed
/// attempt leaves no partial AST behind.
fn gen_parse_alt_fn(
    w: &mut crate::codegen::CodeWriter,
    name: &str,
    rule: &Rule,
    idx: usize,
    alt: &Alternative,
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    let method = format!("parse{}Alt{}", pascal_case(&rule.name), idx);
    w.line(&format!("private {}Node {}() {{", name, method));
    w.indent();
    w.line(&format!("{}Node node = new {}Node(\"{}\");", name, name, rule.name));
    gen_parse_elements(w, name, &alt.elements, block_ids);
    w.line("return node;");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Viability guard for one alternative: `Some(cond)` when the first element
/// lets us cheaply reject it (current token kind), `None` when it must
/// always be attempted.
fn alt_viability_java(name: &str, alt: &Alternative) -> Option<String> {
    let elem = alt.elements.first()?;
    match &elem.kind {
        ElementKind::TokenRef(tok) => Some(format!(
            "current().kind == {}TokenKind.{}",
            name, tok
        )),
        ElementKind::StringLiteral(lit) => {
            let tok_name = string_literal_to_token_name(lit);
            Some(format!("current().kind == {}TokenKind.{}", name, tok_name))
        }
        _ => None,
    }
}

/// Ordered-backtracking dispatcher: alternatives are tried in declaration
/// order, each behind a save/restore of `pos`. The error from the attempt
/// that reached the furthest position is rethrown.
fn gen_parser_trial_fn(w: &mut crate::codegen::CodeWriter, name: &str, rule: &Rule) {
    let method = format!("parse{}Inner", pascal_case(&rule.name));
    w.line(&format!("private {}Node {}() {{", name, method));
    w.indent();
    w.line("int saved = pos;");
    w.line("RuntimeException bestErr = null;");
    w.line("int bestPos = -1;");
    for (j, alt) in rule.alternatives.iter().enumerate() {
        let attempt = format!("parse{}Alt{}()", pascal_case(&rule.name), j);
        let emit_trial = |w: &mut crate::codegen::CodeWriter| {
            w.line("try {");
            w.indent();
            w.line(&format!("return {};", attempt));
            w.dedent();
            w.line("} catch (RuntimeException e) {");
            w.indent();
            w.line("if (pos > bestPos) { bestPos = pos; bestErr = e; }");
            w.line("pos = saved;");
            w.dedent();
            w.line("}");
        };
        match alt_viability_java(name, alt) {
            Some(cond) => {
                w.line(&format!("if ({}) {{", cond));
                w.indent();
                emit_trial(w);
                w.dedent();
                w.line("}");
            }
            None => emit_trial(w),
        }
    }
    w.line("if (bestErr != null) throw bestErr;");
    w.line("throw new RuntimeException(\"Unexpected token: \" + current().kind);");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit `blk<N>` matchers for parser-side `( ... )` blocks: a dispatcher
/// `private boolean blk<N>(XNode node)` that tries alternatives in order
/// (restoring pos on failure, splicing the winner's children into `node`),
/// plus one `blk<N>Alt<j>` fn per alternative returning a fragment node.
fn gen_parser_block_fns(
    w: &mut crate::codegen::CodeWriter,
    name: &str,
    blocks: &[&AltBlock],
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    if blocks.is_empty() {
        return;
    }
    w.blank();
    for (id, block) in blocks.iter().enumerate() {
        w.line(&format!("private boolean blk{}({}Node node) {{", id, name));
        w.indent();
        w.line("int saved = pos;");
        for (j, _) in block.alternatives.iter().enumerate() {
            w.line("try {");
            w.indent();
            w.line(&format!("{}Node frag = blk{}Alt{}();", name, id, j));
            w.line("node.children.addAll(frag.children);");
            w.line("return true;");
            w.dedent();
            w.line("} catch (RuntimeException e) {");
            w.indent();
            w.line("pos = saved;");
            w.dedent();
            w.line("}");
        }
        if block.alternatives.is_empty() {
            w.line("// no alternatives");
        }
        w.line("return false;");
        w.dedent();
        w.line("}");
        w.blank();

        for (j, alt) in block.alternatives.iter().enumerate() {
            w.line(&format!("private {}Node blk{}Alt{}() {{", name, id, j));
            w.indent();
            w.line(&format!("{}Node node = new {}Node(\"blk\");", name, name));
            gen_parse_elements(w, name, &alt.elements, block_ids);
            w.line("return node;");
            w.dedent();
            w.line("}");
            w.blank();
        }
    }
}

fn gen_parse_elements(
    w: &mut crate::codegen::CodeWriter,
    name: &str,
    elements: &[Element],
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    for elem in elements {
        match &elem.kind {
            ElementKind::TokenRef(tok) => {
                w.line(&format!("{{ {}Token t = expect({}TokenKind.{}); {}Node n = new {}Node(\"Token\"); n.text = t.text; n.tokenKind = t.kind; node.addChild(n); }}", name, name, tok, name, name));
            }
            ElementKind::StringLiteral(lit) => {
                let tok_name = string_literal_to_token_name(lit);
                w.line(&format!("{{ {}Token t = expect({}TokenKind.{}); {}Node n = new {}Node(\"Token\"); n.text = t.text; n.tokenKind = t.kind; node.addChild(n); }}", name, name, tok_name, name, name));
            }
            ElementKind::RuleRef(r) => {
                w.line(&format!("node.addChild(parse{}());", pascal_case(r)));
            }
            ElementKind::Optional(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line(&format!("blk{}(node);", id));
            }
            ElementKind::ZeroOrMore(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line("while (true) {");
                w.indent();
                w.line("int s = pos;");
                w.line(&format!("if (!blk{}(node)) break;", id));
                w.line("if (pos == s) break;");
                w.dedent();
                w.line("}");
            }
            ElementKind::OneOrMore(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line(&format!("if (!blk{}(node)) {{", id));
                w.indent();
                w.line("throw new RuntimeException(\"Unexpected token: \" + current().kind);");
                w.dedent();
                w.line("}");
                w.line("while (true) {");
                w.indent();
                w.line("int s = pos;");
                w.line(&format!("if (!blk{}(node)) break;", id));
                w.line("if (pos == s) break;");
                w.dedent();
                w.line("}");
            }
            ElementKind::Group(block) => {
                if block.alternatives.len() == 1 {
                    gen_parse_elements(w, name, &block.alternatives[0].elements, block_ids);
                } else {
                    let id = block_ids[&(block as *const AltBlock as usize)];
                    w.line(&format!("if (!blk{}(node)) {{", id));
                    w.indent();
                    w.line("throw new RuntimeException(\"Unexpected token: \" + current().kind);");
                    w.dedent();
                    w.line("}");
                }
            }
            ElementKind::Predicate(src) => {
                w.line(&format!(
                    "if (!({})) {{ throw new RuntimeException(\"Predicate failed: {}\"); }}",
                    src,
                    escape_string(src)
                ));
            }
            _ => {}
        }
    }
}

