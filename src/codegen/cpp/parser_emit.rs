//! CPP parser-side emitters: CST node, parser struct,
//! rule/alt/block fns, entry point, and errors. Split from `cpp.rs`.
use super::{DEFAULT_MAX_DEPTH};


use crate::analysis::ProcessedGrammar;
use crate::analysis::first_follow::string_literal_to_token_name;
use crate::codegen::{collect_alt_blocks, eof_aware_token, escape_string, pascal_case, };
use crate::grammar::ast::*;
use super::cpp_token_ident;

pub(super) fn gen_node_class(w: &mut crate::codegen::CodeWriter, name: &str, _pg: &ProcessedGrammar) {
    w.line(&format!("struct {}Node {{", name));
    w.indent();
    w.line("std::string kind;");
    w.line(&format!("std::vector<std::shared_ptr<{}Node>> children;", name));
    w.line("std::optional<std::string> text;");
    w.line(&format!("std::optional<{}TokenKind> token_kind;", name));
    w.blank();
    w.line(&format!("explicit {}Node(const std::string& k) : kind(k) {{}}", name));
    w.blank();

    w.line(&format!("void add_child(std::shared_ptr<{}Node> child) {{", name));
    w.indent();
    w.line("children.push_back(std::move(child));");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("std::string to_string(int indent = 0) const {");
    w.indent();
    w.line("std::ostringstream ss;");
    w.line("ss << std::string(indent, ' ') << kind;");
    w.line("if (text) ss << \": '\" << *text << \"'\";");
    w.line("ss << '\\n';");
    w.line("for (auto& child : children) ss << child->to_string(indent + 2);");
    w.line("return ss.str();");
    w.dedent();
    w.line("}");

    w.dedent();
    w.line("};");
    w.blank();
}

pub(super) fn gen_parser_class(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    w.line(&format!("class {}Parser {{", name));
    w.indent();
    w.line("public:");
    w.indent();
    w.line(&format!("explicit {}Parser(const std::vector<{}Token>& tokens) : tokens_(tokens), pos_(0) {{}}", name, name));
    w.blank();

    w.line(&format!("std::shared_ptr<{}Node> parse() {{", name));
    w.indent();
    let all_parser_rules: Vec<&Rule> = pg.transformed_rules.iter().chain(
        pg.grammar.parser_rules().into_iter().filter(|r| !pg.transformed_rules.iter().any(|tr| tr.name == r.name))
    ).collect();
    if let Some(first) = all_parser_rules.first() {
        w.line(&format!("return parse{}();", pascal_case(&first.name)));
    } else {
        w.line("throw std::runtime_error(\"No parser rules defined\");");
    }
    w.dedent();
    w.line("}");
    w.blank();

    w.line("/// Parse `input` end-to-end: run the lexer, then the parser.");
    w.line(&format!("static std::shared_ptr<{}Node> parseInput(const std::string& input) {{", name));
    w.indent();
    w.line(&format!("{}Lexer lexer(input);", name));
    w.line("auto tokens = lexer.tokenize();");
    w.line(&format!("{}Parser parser(tokens);", name));
    w.line("return parser.parse();");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("/// Cap rule-nesting depth; deeply nested input throws instead of overflowing the stack.");
    w.line("void set_depth_limit(size_t limit) { depth_limit_ = limit; }");
    w.blank();
    w.dedent();
    w.blank();

    w.line("private:");
    w.indent();
    w.line(&format!("std::vector<{}Token> tokens_;", name));
    w.line("size_t pos_;");
    w.line("size_t depth_ = 0;");
    w.line(&format!("size_t depth_limit_ = {};", DEFAULT_MAX_DEPTH));
    w.blank();

    w.line(&format!("const {}Token& current() {{", name));
    w.indent();
    // Off-channel tokens (channel != 0) are invisible to the parser.
    w.line("while (pos_ + 1 < tokens_.size() && tokens_[pos_].channel != 0) { ++pos_; }");
    w.line("return pos_ < tokens_.size() ? tokens_[pos_] : tokens_.back();");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("const {}Token* match({}TokenKind kind) {{", name, name));
    w.indent();
    w.line("if (current().kind == kind) { return &tokens_[pos_++]; }");
    w.line("return nullptr;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("const {}Token& expect({}TokenKind kind) {{", name, name));
    w.indent();
    w.line("if (auto* tok = match(kind)) { return *tok; }");
    w.line("auto& cur = current();");
    w.line("throw std::runtime_error(\"Unexpected token at line \" + std::to_string(cur.line));");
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
        w.line(&format!("std::shared_ptr<{}Node> parse{}() {{", name, pascal));
        w.indent();
        w.line("depth_++;");
        w.line("if (depth_ > depth_limit_) {");
        w.indent();
        w.line("depth_--;");
        w.line("throw std::runtime_error(\"Maximum parse depth \" + std::to_string(depth_limit_) + \" exceeded\");");
        w.dedent();
        w.line("}");
        w.line("try {");
        w.indent();
        w.line(&format!("auto result = parse{}Inner();", pascal));
        w.line("depth_--;");
        w.line("return result;");
        w.dedent();
        w.line("} catch (...) {");
        w.indent();
        w.line("depth_--;");
        w.line("throw;");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
        w.blank();
    }

    w.dedent();
    w.line("};");
    w.blank();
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
    w.line(&format!("std::shared_ptr<{}Node> {}() {{", name, method));
    w.indent();
    w.line(&format!("auto node = std::make_shared<{}Node>(\"{}\");", name, rule.name));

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
                    ElementKind::TokenRef(tok) => format!("case {}TokenKind::{}:", name, cpp_token_ident(eof_aware_token(tok, "Eof"))),
                    ElementKind::StringLiteral(lit) => {
                        let tok_name = string_literal_to_token_name(lit);
                        format!("case {}TokenKind::{}:", name, cpp_token_ident(&tok_name))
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
        w.line("throw std::runtime_error(\"Unexpected token\");");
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
    w.line(&format!("std::shared_ptr<{}Node> {}() {{", name, method));
    w.indent();
    w.line(&format!("auto node = std::make_shared<{}Node>(\"{}\");", name, rule.name));
    gen_parse_elements(w, name, &alt.elements, block_ids);
    w.line("return node;");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Viability guard for one alternative: `Some(cond)` when the first element
/// lets us cheaply reject it (current token kind), `None` when it must
/// always be attempted (rule refs, blocks, empty alternatives).
fn alt_viability_cpp(name: &str, alt: &Alternative) -> Option<String> {
    let elem = alt.elements.first()?;
    match &elem.kind {
        ElementKind::TokenRef(tok) => Some(format!(
            "current().kind == {}TokenKind::{}",
            name, cpp_token_ident(eof_aware_token(tok, "Eof"))
        )),
        ElementKind::StringLiteral(lit) => {
            let tok_name = string_literal_to_token_name(lit);
            Some(format!("current().kind == {}TokenKind::{}", name, cpp_token_ident(&tok_name)))
        }
        _ => None,
    }
}

/// Ordered-backtracking dispatcher: alternatives are tried in declaration
/// order, each behind a save/restore of `pos_`. The error from the attempt
/// that reached the furthest position is rethrown.
fn gen_parser_trial_fn(w: &mut crate::codegen::CodeWriter, name: &str, rule: &Rule) {
    let method = format!("parse{}Inner", pascal_case(&rule.name));
    w.line(&format!("std::shared_ptr<{}Node> {}() {{", name, method));
    w.indent();
    w.line("size_t saved = pos_;");
    w.line("std::optional<std::runtime_error> bestErr;");
    w.line("long bestPos = -1;");
    for (j, _) in rule.alternatives.iter().enumerate() {
        let attempt = format!("parse{}Alt{}()", pascal_case(&rule.name), j);
        let emit_trial = |w: &mut crate::codegen::CodeWriter| {
            w.line("try {");
            w.indent();
            w.line(&format!("return {};", attempt));
            w.dedent();
            w.line("} catch (const std::runtime_error& e) {");
            w.indent();
            w.line("if ((long)pos_ > bestPos) { bestPos = (long)pos_; bestErr = e; }");
            w.line("pos_ = saved;");
            w.dedent();
            w.line("}");
        };
        match alt_viability_cpp(name, &rule.alternatives[j]) {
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
    w.line("if (bestErr) throw *bestErr;");
    w.line("throw std::runtime_error(\"Unexpected token\");");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit `blk<N>` matchers for parser-side `( ... )` blocks: a dispatcher
/// that tries alternatives in order (restoring `pos_` on failure, splicing
/// the winner's children into `node`), plus one `blk<N>Alt<j>` fn per
/// alternative that builds a fragment node.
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
        w.line(&format!(
            "bool blk{}(std::shared_ptr<{}Node>& node) {{",
            id, name
        ));
        w.indent();
        w.line("size_t saved = pos_;");
        for j in 0..block.alternatives.len() {
            w.line("try {");
            w.indent();
            w.line(&format!(
                "auto frag = blk{}Alt{}();",
                id, j
            ));
            w.line("node->children.insert(node->children.end(), frag->children.begin(), frag->children.end());");
            w.line("return true;");
            w.dedent();
            w.line("} catch (const std::runtime_error&) {");
            w.indent();
            w.line("pos_ = saved;");
            w.dedent();
            w.line("}");
        }
        if block.alternatives.is_empty() {
            w.line("(void)node;");
        }
        w.line("return false;");
        w.dedent();
        w.line("}");
        w.blank();

        for (j, alt) in block.alternatives.iter().enumerate() {
            w.line(&format!(
                "std::shared_ptr<{}Node> blk{}Alt{}() {{",
                name, id, j
            ));
            w.indent();
            w.line(&format!("auto node = std::make_shared<{}Node>(\"blk\");", name));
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
                let tok = eof_aware_token(tok, "Eof");
                w.line(&format!("{{ auto& t = expect({}TokenKind::{});", name, cpp_token_ident(eof_aware_token(tok, "Eof"))));
                w.line(&format!("  auto tn = std::make_shared<{}Node>(\"Token\"); tn->text = t.text; node->add_child(tn); }}", name));
            }
            ElementKind::StringLiteral(lit) => {
                let tok_name = string_literal_to_token_name(lit);
                w.line(&format!("{{ auto& t = expect({}TokenKind::{});", name, cpp_token_ident(&tok_name)));
                w.line(&format!("  auto tn = std::make_shared<{}Node>(\"Token\"); tn->text = t.text; node->add_child(tn); }}", name));
            }
            ElementKind::RuleRef(r) => {
                w.line(&format!("node->add_child(parse{}());", pascal_case(r)));
            }
            ElementKind::Optional(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line(&format!("blk{}(node);", id));
            }
            ElementKind::ZeroOrMore(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line("while (true) {");
                w.indent();
                w.line("size_t s = pos_;");
                w.line(&format!("if (!blk{}(node)) break;", id));
                w.line("if (pos_ == s) break;");
                w.dedent();
                w.line("}");
            }
            ElementKind::OneOrMore(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line(&format!("if (!blk{}(node)) {{", id));
                w.indent();
                w.line("auto& cur = current();");
                w.line("throw std::runtime_error(\"Unexpected token at line \" + std::to_string(cur.line));");
                w.dedent();
                w.line("}");
                w.line("while (true) {");
                w.indent();
                w.line("size_t s = pos_;");
                w.line(&format!("if (!blk{}(node)) break;", id));
                w.line("if (pos_ == s) break;");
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
                    w.line("auto& cur = current();");
                    w.line("throw std::runtime_error(\"Unexpected token at line \" + std::to_string(cur.line));");
                    w.dedent();
                    w.line("}");
                }
            }
            ElementKind::Predicate(src) => {
                w.line(&format!(
                    "if (!({})) {{ throw std::runtime_error(\"Predicate failed: {}\"); }}",
                    src,
                    escape_string(src)
                ));
            }
            _ => {}
        }
    }
}

