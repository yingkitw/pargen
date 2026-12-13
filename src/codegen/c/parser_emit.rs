//! C parser-side emitters: CST node, parser struct,
//! rule/alt/block fns, entry point, and errors. Split from `c.rs`.


use crate::analysis::ProcessedGrammar;
use crate::analysis::first_follow::string_literal_to_token_name;
use crate::codegen::{collect_alt_blocks, snake_case, };
use crate::grammar::ast::*;
use super::DEFAULT_MAX_DEPTH;

pub(super) fn gen_node_struct(w: &mut crate::codegen::CodeWriter, name: &str) {
    w.line(&format!("typedef struct {}Node {{", name));
    w.indent();
    w.line("char* kind;");
    w.line(&format!("struct {}Node** children;", name));
    w.line("int child_count;");
    w.line("int child_capacity;");
    w.line("char* text;");
    w.dedent();
    w.line(&format!("}} {}Node;", name));
    w.blank();
}

pub(super) fn gen_parser_decl(w: &mut crate::codegen::CodeWriter, name: &str) {
    w.line("typedef struct {");
    w.indent();
    w.line(&format!("{}Token* tokens;", name));
    w.line("int count;");
    w.line("int pos;");
    w.line("int failed;");
    w.line("int err_line;");
    w.line("int err_col;");
    w.line("int depth;");
    w.line("int depth_limit;");
    w.dedent();
    w.line(&format!("}} {}Parser;", name));
    w.blank();

    w.line(&format!("{}Parser {}_parser_new({}Token* tokens, int count);", name, snake_case(name), name));
    w.line(&format!("{}Node* {}_parser_parse({}Parser* parser);", name, snake_case(name), name));
    w.line(&format!("void {}_parser_set_depth_limit({}Parser* parser, int limit);", snake_case(name), name));
    w.line(&format!("{}Node* {}_node_new(const char* kind);", name, snake_case(name)));
    w.line(&format!("void {}_node_add_child({}Node* parent, {}Node* child);", snake_case(name), name, name));
    w.line(&format!("void {}_node_free({}Node* node);", snake_case(name), name));
    w.blank();
}

pub(super) fn gen_parser_impl(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    let prefix = snake_case(name);

    w.line(&format!("/* === {} Parser Implementation === */", name));
    w.blank();

    w.line(&format!("{}Node* {}_node_new(const char* kind) {{", name, prefix));
    w.indent();
    w.line(&format!("{}Node* node = malloc(sizeof({}Node));", name, name));
    w.line("node->kind = strdup(kind);");
    w.line("node->children = NULL;");
    w.line("node->child_count = 0;");
    w.line("node->child_capacity = 0;");
    w.line("node->text = NULL;");
    w.line("return node;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("void {}_node_add_child({}Node* parent, {}Node* child) {{", prefix, name, name));
    w.indent();
    w.line("if (parent->child_count >= parent->child_capacity) {");
    w.indent();
    w.line("parent->child_capacity = parent->child_capacity == 0 ? 4 : parent->child_capacity * 2;");
    w.line(&format!("parent->children = realloc(parent->children, sizeof({}Node*) * parent->child_capacity);", name));
    w.dedent();
    w.line("}");
    w.line("parent->children[parent->child_count++] = child;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("{}Parser {}_parser_new({}Token* tokens, int count) {{", name, prefix, name));
    w.indent();
    w.line(&format!("{}Parser parser = {{tokens, count, 0, 0, 0, 0, 0, {}}};", name, DEFAULT_MAX_DEPTH));
    w.line("return parser;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("void {}_parser_set_depth_limit({}Parser* parser, int limit) {{", prefix, name));
    w.indent();
    w.line("parser->depth_limit = limit;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("static {}Token* parser_current({}Parser* p) {{", name, name));
    w.indent();
    w.line("while (p->pos + 1 < p->count && p->tokens[p->pos].channel != 0) { p->pos++; }");
    w.line("if (p->pos < p->count) return &p->tokens[p->pos];");
    w.line("return &p->tokens[p->count - 1];");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("static {}Token* parser_match({}Parser* p, {}TokenKind kind) {{", name, name, name));
    w.indent();
    w.line("if (parser_current(p)->kind == kind) { return &p->tokens[p->pos++]; }");
    w.line("return NULL;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("static {}Token* parser_expect({}Parser* p, {}TokenKind kind) {{", name, name, name));
    w.indent();
    w.line(&format!("{}Token* tok = parser_match(p, kind);", name));
    w.line("if (tok) return tok;");
    w.line(&format!("{}Token* cur = parser_current(p);", name));
    w.line("p->failed = 1;");
    w.line("p->err_line = cur->line;");
    w.line("p->err_col = cur->col;");
    w.line("return NULL;");
    w.dedent();
    w.line("}");
    w.blank();

    let all_parser_rules: Vec<&Rule> = pg.transformed_rules.iter().chain(
        pg.grammar.parser_rules().into_iter().filter(|r| !pg.transformed_rules.iter().any(|tr| tr.name == r.name))
    ).collect();

    // Forward declarations: parse fns and block matchers are mutually
    // recursive, so every callee needs a prototype before its first use.
    for rule in &all_parser_rules {
        w.line(&format!(
            "static {}Node* parse_{}({}Parser* p);",
            name, snake_case(&rule.name), name
        ));
        w.line(&format!(
            "static {}Node* parse_{}__inner({}Parser* p);",
            name, snake_case(&rule.name), name
        ));
    }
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
    for (id, block) in pblocks.iter().enumerate() {
        w.line(&format!("static int blk{}({}Parser* p, {}Node* parent);", id, name, name));
        for j in 0..block.alternatives.len() {
            w.line(&format!(
                "static {}Node* blk{}Alt{}({}Parser* p);",
                name, id, j, name
            ));
        }
    }
    if !all_parser_rules.is_empty() || !pblocks.is_empty() {
        w.blank();
    }

    w.line(&format!("{}Node* {}_parser_parse({}Parser* parser) {{", name, prefix, name));
    w.indent();
    if let Some(first) = all_parser_rules.first() {
        w.line(&format!("{}Node* result = parse_{}(parser);", name, snake_case(&first.name)));
        w.line("if (!result) {");
        w.indent();
        w.line("fprintf(stderr, \"Unexpected token at line %d col %d\\n\", parser->err_line, parser->err_col);");
        w.dedent();
        w.line("}");
        w.line("return result;");
    } else {
        w.line("fprintf(stderr, \"No parser rules\\n\"); exit(1); return NULL;");
    }
    w.dedent();
    w.line("}");
    w.blank();

    for rule in &all_parser_rules {
        gen_parser_rule_fn(w, name, rule, pblock_ids);
    }

    gen_parser_block_fns(w, name, &pblocks, pblock_ids);

    // Depth-checked wrappers: every rule invocation funnels through
    // `parse_<r>` so nesting depth is counted once per rule call.
    for rule in &all_parser_rules {
        let snake = snake_case(&rule.name);
        w.line(&format!("static {}Node* parse_{}({}Parser* p) {{", name, snake, name));
        w.indent();
        w.line("p->depth++;");
        w.line("if (p->depth > p->depth_limit) {");
        w.indent();
        w.line("p->depth--;");
        w.line("p->failed = 1;");
        w.line(&format!("{}Token* cur = parser_current(p);", name));
        w.line("p->err_line = cur->line;");
        w.line("p->err_col = cur->col;");
        w.line("return NULL;");
        w.dedent();
        w.line("}");
        w.line(&format!("{}Node* result = parse_{}__inner(p);", name, snake));
        w.line("p->depth--;");
        w.line("return result;");
        w.dedent();
        w.line("}");
        w.blank();
    }

    w.line(&format!("void {}_node_free({}Node* node) {{", prefix, name));
    w.indent();
    w.line("if (!node) return;");
    w.line("for (int i = 0; i < node->child_count; i++) {");
    w.indent();
    w.line(&format!("{}_node_free(node->children[i]);", prefix));
    w.dedent();
    w.line("}");
    w.line("free(node->children);");
    w.line("free(node->kind);");
    w.line("if (node->text) free(node->text);");
    w.line("free(node);");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit the one-call convenience entry point: lex `input`, then parse
/// the resulting token stream. Frees the token array afterwards —
/// parse nodes copy token text, so the stream is no longer needed.
pub(super) fn gen_parse_input_c(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    let prefix = snake_case(name);
    let _ = pg;
    w.line(&format!("/* === {} parse_input === */", name));
    w.line(&format!("{}Node* {}_parse_input(const char* input) {{", name, prefix));
    w.indent();
    w.line(&format!("{}Lexer lexer = {}_lexer_new(input);", name, prefix));
    w.line("int count = 0;");
    w.line(&format!("{}Token* tokens = {}_lexer_tokenize(&lexer, &count);", name, prefix));
    w.line("if (!tokens) { return NULL; }");
    w.line(&format!("{}Parser parser = {}_parser_new(tokens, count);", name, prefix));
    w.line(&format!("{}Node* node = {}_parser_parse(&parser);", name, prefix));
    w.line("for (int i = 0; i < count; i++) { free(tokens[i].text); }");
    w.line("free(tokens);");
    w.line("return node;");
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

    let fn_name = format!("parse_{}__inner", snake_case(&rule.name));
    w.line(&format!("static {}Node* {}({}Parser* p) {{", name, fn_name, name));
    w.indent();
    w.line(&format!("{}Node* node = {}_node_new(\"{}\");", name, snake_case(name), rule.name));

    if rule.alternatives.len() == 1 {
        gen_parse_elements(w, name, &rule.alternatives[0].elements, block_ids);
        w.line("return node;");
    } else {
        w.line("switch (parser_current(p)->kind) {");
        w.indent();
        for alt in &rule.alternatives {
            let first_elem = alt.elements.first();
            let match_arm = if let Some(elem) = first_elem {
                match &elem.kind {
                    ElementKind::TokenRef(tok) => format!("case {}_Token_{}:", name, tok),
                    ElementKind::StringLiteral(lit) => {
                        let tok_name = string_literal_to_token_name(lit);
                        format!("case {}_Token_{}:", name, tok_name)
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
        w.line("p->failed = 1;");
        w.line(&format!("{}Token* cur = parser_current(p);", name));
        w.line("p->err_line = cur->line;");
        w.line("p->err_col = cur->col;");
        w.line(&format!("{}_node_free(node);", snake_case(name)));
        w.line("return NULL;");
        w.dedent();
        w.dedent();
        w.line("}");
    }

    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit `parse_<rulename>_alt<j>` — a single-alternative attempt for the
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
    let fn_name = format!("parse_{}_alt{}", snake_case(&rule.name), idx);
    w.line(&format!("static {}Node* {}({}Parser* p) {{", name, fn_name, name));
    w.indent();
    w.line(&format!("{}Node* node = {}_node_new(\"{}\");", name, snake_case(name), rule.name));
    gen_parse_elements(w, name, &alt.elements, block_ids);
    w.line("return node;");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Viability guard for one alternative: `Some(cond)` when the first element
/// lets us cheaply reject it (current token kind), `None` when it must
/// always be attempted (rule refs, blocks, empty alternatives).
fn alt_viability_c(name: &str, alt: &Alternative) -> Option<String> {
    let elem = alt.elements.first()?;
    match &elem.kind {
        ElementKind::TokenRef(tok) => Some(format!(
            "parser_current(p)->kind == {}_Token_{}",
            name, tok
        )),
        ElementKind::StringLiteral(lit) => {
            let tok_name = string_literal_to_token_name(lit);
            Some(format!("parser_current(p)->kind == {}_Token_{}", name, tok_name))
        }
        _ => None,
    }
}

/// Ordered-backtracking dispatcher: alternatives are tried in declaration
/// order, each behind a save/restore of `p->pos` and a `p->failed` reset.
/// The error position from the attempt that reached the furthest position
/// is reported.
fn gen_parser_trial_fn(w: &mut crate::codegen::CodeWriter, name: &str, rule: &Rule) {
    let fn_name = format!("parse_{}__inner", snake_case(&rule.name));
    w.line(&format!("static {}Node* {}({}Parser* p) {{", name, fn_name, name));
    w.indent();
    w.line("int saved = p->pos;");
    w.line("int bestPos = -1, bestLine = 0, bestCol = 0;");
    for (j, alt) in rule.alternatives.iter().enumerate() {
        let attempt = format!("parse_{}_alt{}(p)", snake_case(&rule.name), j);
        let emit_trial = |w: &mut crate::codegen::CodeWriter| {
            w.line("{");
            w.indent();
            w.line("p->pos = saved; p->failed = 0;");
            w.line(&format!("{}Node* n = {};", name, attempt));
            w.line("if (!p->failed && n) return n;");
            w.line("if (p->pos > bestPos) { bestPos = p->pos; bestLine = p->err_line; bestCol = p->err_col; }");
            w.line("p->pos = saved; p->failed = 0;");
            w.dedent();
            w.line("}");
        };
        match alt_viability_c(name, alt) {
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
    w.line("p->pos = saved;");
    w.line("p->failed = 1;");
    w.line("if (bestPos >= 0) {");
    w.indent();
    w.line("p->err_line = bestLine;");
    w.line("p->err_col = bestCol;");
    w.dedent();
    w.line("} else {");
    w.indent();
    w.line(&format!("{}Token* cur = parser_current(p);", name));
    w.line("p->err_line = cur->line;");
    w.line("p->err_col = cur->col;");
    w.dedent();
    w.line("}");
    w.line("return NULL;");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit `blk<N>` matchers for parser-side `( ... )` blocks: a dispatcher
/// that tries alternatives in order (restoring `p->pos` on failure,
/// splicing the winner's children into `parent`), plus one `blk<N>Alt<j>`
/// fn per alternative that builds a fragment node.
fn gen_parser_block_fns(
    w: &mut crate::codegen::CodeWriter,
    name: &str,
    blocks: &[&AltBlock],
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    if blocks.is_empty() {
        return;
    }
    let prefix = snake_case(name);
    w.blank();
    for (id, block) in blocks.iter().enumerate() {
        w.line(&format!("static int blk{}({}Parser* p, {}Node* parent) {{", id, name, name));
        w.indent();
        w.line("int saved = p->pos;");
        for j in 0..block.alternatives.len() {
            w.line("p->pos = saved; p->failed = 0;");
            w.line("{");
            w.indent();
            w.line(&format!("{}Node* frag = blk{}Alt{}(p);", name, id, j));
            w.line("if (!p->failed && frag) {");
            w.indent();
            w.line("for (int i = 0; i < frag->child_count; i++) {");
            w.indent();
            w.line(&format!("{}_node_add_child(parent, frag->children[i]);", prefix));
            w.dedent();
            w.line("}");
            w.line("free(frag->children);");
            w.line("free(frag->kind);");
            w.line("if (frag->text) free(frag->text);");
            w.line("free(frag);");
            w.line("return 1;");
            w.dedent();
            w.line("}");
            w.dedent();
            w.line("}");
        }
        if block.alternatives.is_empty() {
            w.line("(void)parent;");
        }
        w.line("p->pos = saved;");
        w.line("p->failed = 0;");
        w.line("return 0;");
        w.dedent();
        w.line("}");
        w.blank();

        for (j, alt) in block.alternatives.iter().enumerate() {
            w.line(&format!("static {}Node* blk{}Alt{}({}Parser* p) {{", name, id, j, name));
            w.indent();
            w.line(&format!("{}Node* node = {}_node_new(\"blk\");", name, prefix));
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
    let prefix = snake_case(name);
    for elem in elements {
        match &elem.kind {
            ElementKind::TokenRef(tok) => {
                w.line(&format!("{{ {}Token* t = parser_expect(p, {}_Token_{});", name, name, tok));
                w.line("if (p->failed) { ");
                w.line(&format!("{}_node_free(node); return NULL; }}", prefix));
                w.line(&format!("  {}Node* tn = {}_node_new(\"Token\"); tn->text = strdup(t->text); {}_node_add_child(node, tn); }}", name, prefix, prefix));
            }
            ElementKind::StringLiteral(lit) => {
                let tok_name = string_literal_to_token_name(lit);
                w.line(&format!("{{ {}Token* t = parser_expect(p, {}_Token_{});", name, name, tok_name));
                w.line("if (p->failed) { ");
                w.line(&format!("{}_node_free(node); return NULL; }}", prefix));
                w.line(&format!("  {}Node* tn = {}_node_new(\"Token\"); tn->text = strdup(t->text); {}_node_add_child(node, tn); }}", name, prefix, prefix));
            }
            ElementKind::RuleRef(r) => {
                w.line(&format!("{{ {}Node* child = parse_{}(p);", name, snake_case(r)));
                w.line("if (p->failed) { ");
                w.line(&format!("{}_node_free(node); return NULL; }}", prefix));
                w.line(&format!("{}_node_add_child(node, child); }}", prefix));
            }
            ElementKind::Optional(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line(&format!("blk{}(p, node);", id));
            }
            ElementKind::ZeroOrMore(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line("while (!p->failed) {");
                w.indent();
                w.line("int s = p->pos;");
                w.line(&format!("if (!blk{}(p, node)) break;", id));
                w.line("if (p->pos == s) break;");
                w.dedent();
                w.line("}");
            }
            ElementKind::OneOrMore(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line(&format!("if (!blk{}(p, node)) {{", id));
                w.indent();
                w.line("p->failed = 1;");
                w.line(&format!("{}Token* cur = parser_current(p);", name));
                w.line("p->err_line = cur->line;");
                w.line("p->err_col = cur->col;");
                w.line(&format!("{}_node_free(node); return NULL;", prefix));
                w.dedent();
                w.line("}");
                w.line("while (!p->failed) {");
                w.indent();
                w.line("int s = p->pos;");
                w.line(&format!("if (!blk{}(p, node)) break;", id));
                w.line("if (p->pos == s) break;");
                w.dedent();
                w.line("}");
            }
            ElementKind::Group(block) => {
                if block.alternatives.len() == 1 {
                    gen_parse_elements(w, name, &block.alternatives[0].elements, block_ids);
                } else {
                    let id = block_ids[&(block as *const AltBlock as usize)];
                    w.line(&format!("if (!blk{}(p, node)) {{", id));
                    w.indent();
                    w.line("p->failed = 1;");
                    w.line(&format!("{}Token* cur = parser_current(p);", name));
                    w.line("p->err_line = cur->line;");
                    w.line("p->err_col = cur->col;");
                    w.line(&format!("{}_node_free(node); return NULL;", prefix));
                    w.dedent();
                    w.line("}");
                }
            }
            ElementKind::Predicate(src) => {
                w.line(&format!("if (!({})) {{", src));
                w.indent();
                w.line("p->failed = 1;");
                w.line(&format!("{}Token* cur = parser_current(p);", name));
                w.line("p->err_line = cur->line;");
                w.line("p->err_col = cur->col;");
                w.line(&format!("{}_node_free(node); return NULL;", prefix));
                w.dedent();
                w.line("}");
            }
            _ => {}
        }
    }
}

