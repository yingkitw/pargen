//! TYPESCRIPT parser-side emitters: CST node, parser struct,
//! rule/alt/block fns, entry point, and errors. Split from `typescript.rs`.
use super::{DEFAULT_MAX_DEPTH};


use crate::analysis::ProcessedGrammar;
use crate::analysis::first_follow::string_literal_to_token_name;
use crate::codegen::{collect_alt_blocks, eof_aware_token, escape_string, pascal_case, };
use crate::grammar::ast::*;

pub(super) fn gen_node(w: &mut crate::codegen::CodeWriter, name: &str, _pg: &ProcessedGrammar) {
    w.line(&format!("export interface {}Node {{", name));
    w.indent();
    w.line("kind: string;");
    w.line(&format!("children: {}Node[];", name));
    w.line("text?: string;");
    w.line(&format!("tokenKind?: {}TokenKind;", name));
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("export function create{}Node(kind: string): {}Node {{", name, name));
    w.indent();
    w.line("return { kind, children: [] };");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("export function createTokenNode(text: string, kind: {}TokenKind): {}Node {{", name, name));
    w.indent();
    w.line("return { kind: 'Token', children: [], text, tokenKind: kind };");
    w.dedent();
    w.line("}");
    w.blank();
}

pub(super) fn gen_parser(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    w.line(&format!("export class {}Parser {{", name));
    w.indent();
    w.line(&format!("private tokens: {}Token[];", name));
    w.line("private pos: number;");
    w.line("private depth: number;");
    w.line("private depthLimit: number;");
    w.blank();

    w.line(&format!("constructor(tokens: {}Token[]) {{", name));
    w.indent();
    w.line("this.tokens = tokens;");
    w.line("this.pos = 0;");
    w.line("this.depth = 0;");
    w.line(&format!("this.depthLimit = {};", DEFAULT_MAX_DEPTH));
    w.dedent();
    w.line("}");
    w.blank();

    w.line("/** Cap rule-nesting depth; deeply nested input throws instead of overflowing the stack. */");
    w.line("setDepthLimit(limit: number): void {");
    w.indent();
    w.line("this.depthLimit = limit;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("parse(): {}Node {{", name));
    w.indent();
    let all_parser_rules: Vec<&Rule> = pg.transformed_rules.iter().chain(
        pg.grammar.parser_rules().into_iter().filter(|r| !pg.transformed_rules.iter().any(|tr| tr.name == r.name))
    ).collect();
    if let Some(first) = all_parser_rules.first() {
        w.line(&format!("return this.parse{}();", pascal_case(&first.name)));
    } else {
        w.line("throw new Error('No parser rules defined');");
    }
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("private current(): {}Token {{", name));
    w.indent();
    // Off-channel tokens (channel !== 0) are invisible to the parser.
    w.line("while (this.pos + 1 < this.tokens.length && this.tokens[this.pos].channel !== 0) {");
    w.indent();
    w.line("this.pos++;");
    w.dedent();
    w.line("}");
    w.line("return this.tokens[this.pos] || this.tokens[this.tokens.length - 1];");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("private matchToken(kind: {}TokenKind): {}Token | null {{", name, name));
    w.indent();
    w.line("if (this.current().kind === kind) {");
    w.indent();
    w.line("return this.tokens[this.pos++];");
    w.dedent();
    w.line("}");
    w.line("return null;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("private expect(kind: {}TokenKind): {}Token {{", name, name));
    w.indent();
    w.line("const tok = this.matchToken(kind);");
    w.line("if (!tok) {");
    w.indent();
    w.line("const cur = this.current();");
    w.line("throw new Error(`Unexpected token ${cur.kind} ('${cur.text}') at line ${cur.line} col ${cur.col}`);");
    w.dedent();
    w.line("}");
    w.line("return tok;");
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
        w.line(&format!("private parse{}(): {}Node {{", pascal, name));
        w.indent();
        w.line("this.depth++;");
        w.line("if (this.depth > this.depthLimit) {");
        w.indent();
        w.line("this.depth--;");
        w.line("throw new Error(`Maximum parse depth ${this.depthLimit} exceeded`);");
        w.dedent();
        w.line("}");
        w.line("try {");
        w.indent();
        w.line(&format!("return this.parse{}Inner();", pascal));
        w.dedent();
        w.line("} finally {");
        w.indent();
        w.line("this.depth--;");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
        w.blank();
    }

    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit the one-call convenience entry point: lex `input`, then parse
/// the resulting token stream.
pub(super) fn gen_parse_input(w: &mut crate::codegen::CodeWriter, name: &str) {
    w.line("/** Parse `input` end-to-end: run the lexer, then the parser. */");
    w.line(&format!("export function parse{}(input: string): {}Node {{", name, name));
    w.indent();
    w.line(&format!("const tokens = new {}Lexer(input).tokenize();", name));
    w.line(&format!("return new {}Parser(tokens).parse();", name));
    w.dedent();
    w.line("}");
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

    let fn_name = format!("parse{}Inner", pascal_case(&rule.name));
    w.line(&format!("private {}(): {}Node {{", fn_name, name));
    w.indent();
    w.line(&format!("const node = create{}Node(\"{}\");", name, rule.name));

    if rule.alternatives.len() == 1 {
        gen_parse_elements(w, name, &rule.alternatives[0].elements, block_ids);
        w.line("return node;");
    } else {
        w.line("switch (this.current().kind) {");
        w.indent();
        for alt in &rule.alternatives {
            let first_elem = alt.elements.first();
            let match_arm = if let Some(elem) = first_elem {
                match &elem.kind {
                    ElementKind::TokenRef(tok) => format!("case {}TokenKind.{}:", name, eof_aware_token(tok, "Eof")),
                    ElementKind::StringLiteral(lit) => {
                        let tok_name = string_literal_to_token_name(lit);
                        format!("case {}TokenKind.{}:", name, tok_name)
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
        if !rule.alternatives.iter().any(|a| a.elements.is_empty()) {
            w.line("default:");
            w.indent();
            w.line("const cur = this.current();");
            w.line("throw new Error(`Unexpected token ${cur.kind} at line ${cur.line}`);");
            w.dedent();
        }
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
    let fn_name = format!("parse{}Alt{}", pascal_case(&rule.name), idx);
    w.line(&format!("private {}(): {}Node {{", fn_name, name));
    w.indent();
    w.line(&format!("const node = create{}Node(\"{}\");", name, rule.name));
    gen_parse_elements(w, name, &alt.elements, block_ids);
    w.line("return node;");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Viability guard for one alternative: `Some(cond)` when the first element
/// lets us cheaply reject it (current token kind), `None` when it must
/// always be attempted.
fn alt_viability_ts(name: &str, alt: &Alternative) -> Option<String> {
    let elem = alt.elements.first()?;
    match &elem.kind {
        ElementKind::TokenRef(tok) => Some(format!(
            "this.current().kind === {}TokenKind.{}",
            name,
            eof_aware_token(tok, "Eof")
        )),
        ElementKind::StringLiteral(lit) => {
            let tok_name = string_literal_to_token_name(lit);
            Some(format!("this.current().kind === {}TokenKind.{}", name, tok_name))
        }
        _ => None,
    }
}

/// Ordered-backtracking dispatcher: alternatives are tried in declaration
/// order, each behind a save/restore of `this.pos`. The error from the
/// attempt that reached the furthest position is rethrown.
fn gen_parser_trial_fn(w: &mut crate::codegen::CodeWriter, name: &str, rule: &Rule) {
    let fn_name = format!("parse{}Inner", pascal_case(&rule.name));
    w.line(&format!("private {}(): {}Node {{", fn_name, name));
    w.indent();
    w.line("const saved = this.pos;");
    w.line("let bestErr: unknown = null;");
    w.line("let bestPos = -1;");
    for (j, alt) in rule.alternatives.iter().enumerate() {
        let attempt = format!("this.parse{}Alt{}()", pascal_case(&rule.name), j);
        let emit_trial = |w: &mut crate::codegen::CodeWriter| {
            w.line("try {");
            w.indent();
            w.line(&format!("return {};", attempt));
            w.dedent();
            w.line("} catch (e) {");
            w.indent();
            w.line("if (this.pos > bestPos) { bestPos = this.pos; bestErr = e; }");
            w.line("this.pos = saved;");
            w.dedent();
            w.line("}");
        };
        match alt_viability_ts(name, alt) {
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
    w.line("if (bestErr !== null) { throw bestErr; }");
    w.line("const cur = this.current();");
    w.line("throw new Error(`Unexpected token ${cur.kind} at line ${cur.line}`);");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit `blk<N>` matchers for parser-side `( ... )` blocks: a dispatcher
/// `private blk<N>(node): boolean` that tries alternatives in order
/// (restoring pos on failure, splicing the winner's children into `node`),
/// plus one `blk<N>Alt<j>` fn per alternative returning a children array.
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
        w.line(&format!("private blk{}(node: {}Node): boolean {{", id, name));
        w.indent();
        w.line("const saved = this.pos;");
        for (j, _) in block.alternatives.iter().enumerate() {
            w.line("try {");
            w.indent();
            w.line(&format!("const cs = this.blk{}Alt{}();", id, j));
            w.line("node.children.push(...cs);");
            w.line("return true;");
            w.dedent();
            w.line("} catch (e) {");
            w.indent();
            w.line("this.pos = saved;");
            w.dedent();
            w.line("}");
        }
        if block.alternatives.is_empty() {
            w.line("void node;");
        }
        w.line("return false;");
        w.dedent();
        w.line("}");
        w.blank();

        for (j, alt) in block.alternatives.iter().enumerate() {
            w.line(&format!("private blk{}Alt{}(): {}Node[] {{", id, j, name));
            w.indent();
            w.line(&format!("const node = create{}Node(\"blk\");", name));
            gen_parse_elements(w, name, &alt.elements, block_ids);
            w.line("return node.children;");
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
                w.line(&format!("node.children.push(createTokenNode(this.expect({}TokenKind.{}).text, {}TokenKind.{}));", name, tok, name, tok));
            }
            ElementKind::StringLiteral(lit) => {
                let tok_name = string_literal_to_token_name(lit);
                w.line(&format!("node.children.push(createTokenNode(this.expect({}TokenKind.{}).text, {}TokenKind.{}));", name, tok_name, name, tok_name));
            }
            ElementKind::RuleRef(r) => {
                w.line(&format!("node.children.push(this.parse{}());", pascal_case(r)));
            }
            ElementKind::Optional(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line(&format!("this.blk{}(node);", id));
            }
            ElementKind::ZeroOrMore(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line("while (true) {");
                w.indent();
                w.line("const s = this.pos;");
                w.line(&format!("if (!this.blk{}(node)) {{ break; }}", id));
                w.line("if (this.pos === s) { break; }");
                w.dedent();
                w.line("}");
            }
            ElementKind::OneOrMore(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line(&format!("if (!this.blk{}(node)) {{", id));
                w.indent();
                w.line("const cur = this.current();");
                w.line("throw new Error(`Unexpected token ${cur.kind} at line ${cur.line}`);");
                w.dedent();
                w.line("}");
                w.line("while (true) {");
                w.indent();
                w.line("const s = this.pos;");
                w.line(&format!("if (!this.blk{}(node)) {{ break; }}", id));
                w.line("if (this.pos === s) { break; }");
                w.dedent();
                w.line("}");
            }
            ElementKind::Group(block) => {
                if block.alternatives.len() == 1 {
                    gen_parse_elements(w, name, &block.alternatives[0].elements, block_ids);
                } else {
                    let id = block_ids[&(block as *const AltBlock as usize)];
                    w.line(&format!("if (!this.blk{}(node)) {{", id));
                    w.indent();
                    w.line("const cur = this.current();");
                    w.line("throw new Error(`Unexpected token ${cur.kind} at line ${cur.line}`);");
                    w.dedent();
                    w.line("}");
                }
            }
            ElementKind::Predicate(src) => {
                w.line(&format!(
                    "if (!({})) {{ throw new Error(\"Predicate failed: {}\"); }}",
                    src,
                    escape_string(src)
                ));
            }
            _ => {}
        }
    }
}

