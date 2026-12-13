//! C lexer-side emitters: token types, the lexer,
//! altset/sequence block matchers, implicit-literal matchers, and mode
//! dispatch. Split from `c.rs` — regenerate both halves together.


use crate::analysis::ProcessedGrammar;
use crate::codegen::{channel_expr, collect_alt_blocks, escape_string, lexer_matcher, resolve_lexer_ref, snake_case, };
use crate::grammar::ast::*;
use super::DispatchCand;

pub(super) fn gen_token_enum(w: &mut crate::codegen::CodeWriter, name: &str, tokens: &[String], pg: &ProcessedGrammar) {
    w.line("typedef enum {");
    w.indent();
    for tok in tokens {
        w.line(&format!("{}_Token_{},", name, tok));
    }
    for implicit in &pg.implicit_tokens {
        if !tokens.contains(implicit) {
            w.line(&format!("{}_Token_{},", name, implicit));
        }
    }
    w.line(&format!("{}_Token_EOF,", name));
    w.dedent();
    w.line(&format!("}} {}TokenKind;", name));
    w.blank();
}

pub(super) fn gen_token_struct(w: &mut crate::codegen::CodeWriter, name: &str) {
    w.line("typedef struct {");
    w.indent();
    w.line(&format!("{}TokenKind kind;", name));
    w.line("char* text;");
    w.line("int line;");
    w.line("int col;");
    w.line("int channel;  /* 0 = default (parser-visible), nonzero = off-channel */");
    w.dedent();
    w.line(&format!("}} {}Token;", name));
    w.blank();
}

pub(super) fn gen_lexer_decl(w: &mut crate::codegen::CodeWriter, name: &str) {
    w.line("typedef struct {");
    w.indent();
    w.line("const char* input;");
    w.line("int pos;");
    w.line("int line;");
    w.line("int col;");
    w.line("const char* mode;");
    w.line("const char* mode_stack[64];");
    w.line("int mode_depth;");
    w.dedent();
    w.line(&format!("}} {}Lexer;", name));
    w.blank();

    w.line(&format!("{}Lexer {}_lexer_new(const char* input);", name, snake_case(name)));
    w.line(&format!("{}Token* {}_lexer_tokenize({}Lexer* lexer, int* out_count);", name, snake_case(name), name));
    w.blank();
}

pub(super) fn gen_lexer_impl(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    let prefix = snake_case(name);

    // Collect every AltBlock reachable through quantifier/group
    // elements so each gets a `match_blk_<id>` matcher fn, and gather
    // the single-char predicate expressions used by charset/range/dot/
    // complement elements (deduplicated, in first-seen order).
    let mut blocks: Vec<&AltBlock> = Vec::new();
    let mut preds: Vec<String> = Vec::new();
    for rule in pg.lexer_rules() {
        for alt in &rule.alternatives {
            collect_alt_blocks(&alt.elements, &mut blocks);
            collect_char_preds(&alt.elements, &mut preds);
        }
    }
    let block_ids: std::collections::HashMap<usize, usize> = blocks
        .iter()
        .enumerate()
        .map(|(i, b)| (*b as *const AltBlock as usize, i))
        .collect();
    let block_ids = &block_ids;
    let modes = pg.grammar.lexer_modes();

    // Forward declarations for every matcher fn.
    let mut fwd: Vec<(String, bool)> = Vec::new(); // (name, has_idx)
    for (i, b) in blocks.iter().enumerate() {
        fwd.push((format!("match_blk_{}", i), false));
        for j in 0..b.alternatives.len() {
            fwd.push((format!("match_blk_{}_alt{}", i, j), true));
        }
    }
    for rule in pg.lexer_rules() {
        let set = lexer_matcher(pg, &rule.name).expect("lexer matcher must exist for emitted rule");
        fwd.push((set.clone(), false));
        for j in 0..rule.alternatives.len() {
            fwd.push((format!("{}_alt{}", set, j), true));
        }
    }
    for (tok_name, _) in &pg.implicit_literals {
        fwd.push((lexer_matcher(pg, tok_name).expect("lexer matcher must exist for emitted rule"), false));
    }

    w.line(&format!("/* === {} Lexer Implementation === */", name));
    w.blank();

    w.line(&format!("{}Lexer {}_lexer_new(const char* input) {{", name, prefix));
    w.indent();
    w.line(&format!("{}Lexer lexer = {{input, 0, 1, 1, \"DEFAULT_MODE\"}};", name));
    w.line("return lexer;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("static void lexer_advance({}Lexer* l) {{", name));
    w.indent();
    w.line("if (l->pos < (int)strlen(l->input)) {");
    w.indent();
    w.line("if (l->input[l->pos] == '\\n') { l->line++; l->col = 1; }");
    w.line("else { l->col++; }");
    w.line("l->pos++;");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("static int {}_lit({}Lexer* l, const char* s) {{", prefix, name));
    w.indent();
    w.line("int slen = (int)strlen(s);");
    w.line("int len = (int)strlen(l->input);");
    w.line("if (l->pos + slen > len) { return 0; }");
    w.line("for (int i = 0; i < slen; i++) {");
    w.indent();
    w.line("if (l->input[l->pos + i] != s[i]) { return 0; }");
    w.dedent();
    w.line("}");
    w.line("for (int i = 0; i < slen; i++) { lexer_advance(l); }");
    w.line("return 1;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("static int {}_class1({}Lexer* l, int (*pred)(char)) {{", prefix, name));
    w.indent();
    w.line("int len = (int)strlen(l->input);");
    w.line("if (l->pos < len && pred(l->input[l->pos])) { lexer_advance(l); return 1; }");
    w.line("return 0;");
    w.dedent();
    w.line("}");
    w.blank();

    for (i, expr) in preds.iter().enumerate() {
        w.line(&format!("static int {}_cs{}(char c) {{ return {}; }}", prefix, i, expr));
    }
    if !preds.is_empty() {
        w.blank();
    }

    for (f, has_idx) in &fwd {
        if *has_idx {
            w.line(&format!("static int {}({}Lexer* l, int idx);", f, name));
        } else {
            w.line(&format!("static int {}({}Lexer* l);", f, name));
        }
    }
    if !fwd.is_empty() {
        w.blank();
    }

    w.line("typedef struct {");
    w.indent();
    w.line("int step;   /* 0 = no match, 1 = skip, 2 = token */");
    w.line(&format!("{}TokenKind kind;", name));
    w.line("char* text;");
    w.line("int line;");
    w.line("int col;");
    w.line("int channel;");
    w.dedent();
    w.line("} XLexResult;");
    w.blank();

    for mode in &modes {
        w.line(&format!("static void tryMatchMode{}({}Lexer* l, XLexResult* out);", mode, name));
    }
    if !modes.is_empty() {
        w.blank();
    }

    w.line(&format!("{}Token* {}_lexer_tokenize({}Lexer* lexer, int* out_count) {{", name, prefix, name));
    w.indent();
    w.line("int capacity = 64;");
    w.line(&format!("{}Token* tokens = malloc(sizeof({}Token) * capacity);", name, name));
    w.line("int count = 0;");
    w.line("int input_len = (int)strlen(lexer->input);");
    w.blank();
    w.line("while (lexer->pos < input_len) {");
    w.indent();
    w.line(&format!("XLexResult r = {{0, {}_Token_EOF, NULL, 0, 0, 0}};", name));
    for (i, mode) in modes.iter().enumerate() {
        let kw = if i == 0 { "if" } else { "else if" };
        w.line(&format!("{} (strcmp(lexer->mode, \"{}\") == 0) {{ tryMatchMode{}(lexer, &r); }}", kw, mode, mode));
    }
    w.line("if (r.step == 2) {");
    w.indent();
    w.line("if (count >= capacity) { capacity *= 2; tokens = realloc(tokens, sizeof(tokens[0]) * capacity); }");
    w.line("tokens[count].kind = r.kind;");
    w.line("tokens[count].text = r.text;");
    w.line("tokens[count].line = r.line;");
    w.line("tokens[count].col = r.col;");
    w.line("tokens[count].channel = r.channel;");
    w.line("count++;");
    w.dedent();
    w.line("} else if (r.step == 0) {");
    w.indent();
    w.line("fprintf(stderr, \"Unexpected character '%c' at line %d col %d\\n\", lexer->input[lexer->pos], lexer->line, lexer->col);");
    w.line("free(tokens); return NULL;");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("if (count >= capacity) { capacity++; tokens = realloc(tokens, sizeof(tokens[0]) * capacity); }");
    w.line(&format!("tokens[count].kind = {}_Token_EOF;", name));
    w.line("tokens[count].text = strdup(\"\");");
    w.line("tokens[count].line = lexer->line;");
    w.line("tokens[count].col = lexer->col;");
    w.line("tokens[count].channel = 0;");
    w.line("count++;");
    w.blank();
    w.line("*out_count = count;");
    w.line("return tokens;");
    w.dedent();
    w.line("}");
    w.blank();

    for (i, block) in blocks.iter().enumerate() {
        gen_altset(w, name, &prefix, pg, &format!("match_blk_{}", i), &block.alternatives, block_ids, &preds);
    }

    for rule in pg.lexer_rules() {
        gen_altset(w, name, &prefix, pg, &lexer_matcher(pg, &rule.name).expect("lexer matcher must exist for emitted rule"), &rule.alternatives, block_ids, &preds);
    }

    for (tok_name, lit) in &pg.implicit_literals {
        gen_implicit_matcher(w, name, &prefix, pg, tok_name, lit);
    }

    for mode in &modes {
        gen_mode_dispatch(w, name, &prefix, pg, mode);
    }
}

/// Emit a matcher pair for one alternative set (a lexer rule's
/// alternatives or a `( ... )` block's alternatives):
///
/// - `static int match_<set>(XLexer* l)` — tries every alternative
///   from the same start position and keeps the LONGEST match (ANTLR
///   lexer semantics); ties go to the earliest alternative. Leaves
///   `pos`/`line`/`col` at the end of the match; on failure restores
///   all three and returns 0.
/// - `static int match_<set>_alt<j>(XLexer* l, int idx)` — recursive
///   sequence matcher for alternative `j`. `idx` is the element index;
///   quantifier elements record checkpoints and backtrack into the
///   continuation (`idx + 1`) from most iterations to fewest.
#[allow(clippy::too_many_arguments)]
fn gen_altset(
    w: &mut crate::codegen::CodeWriter,
    name: &str,
    prefix: &str,
    pg: &ProcessedGrammar,
    set_name: &str,
    alternatives: &[Alternative],
    block_ids: &std::collections::HashMap<usize, usize>,
    preds: &[String],
) {
    w.line(&format!("static int {}({}Lexer* l) {{", set_name, name));
    w.indent();
    w.line("int sp = l->pos, sl = l->line, sc = l->col;");
    w.line("int best = -1, bl = 0, bc = 0;");
    w.blank();
    for j in 0..alternatives.len() {
        w.line("l->pos = sp; l->line = sl; l->col = sc;");
        w.line(&format!("if ({}_alt{}(l, 0)) {{", set_name, j));
        w.indent();
        w.line("if (l->pos > best) { best = l->pos; bl = l->line; bc = l->col; }");
        w.dedent();
        w.line("}");
    }
    w.blank();
    w.line("if (best < 0) { l->pos = sp; l->line = sl; l->col = sc; return 0; }");
    w.line("l->pos = best; l->line = bl; l->col = bc;");
    w.line("return 1;");
    w.dedent();
    w.line("}");
    w.blank();

    for (j, alt) in alternatives.iter().enumerate() {
        gen_alt_seq_fn(w, name, prefix, pg, set_name, j, &alt.elements, block_ids, preds);
    }
}

/// Emit `static int match_<set>_alt<j>(XLexer* l, int idx)` — an
/// `if (idx == ...)` chain over element positions. The final `idx`
/// case is the successful terminal (`1`).
#[allow(clippy::too_many_arguments)]
fn gen_alt_seq_fn(
    w: &mut crate::codegen::CodeWriter,
    name: &str,
    prefix: &str,
    pg: &ProcessedGrammar,
    set_name: &str,
    alt_idx: usize,
    elements: &[Element],
    block_ids: &std::collections::HashMap<usize, usize>,
    preds: &[String],
) {
    let fn_name = format!("{}_alt{}", set_name, alt_idx);
    let cont = format!("{}_alt{}(l, idx + 1)", set_name, alt_idx);
    w.line(&format!("static int {}({}Lexer* l, int idx) {{", fn_name, name));
    w.indent();
    for (i, elem) in elements.iter().enumerate() {
        w.line(&format!("if (idx == {}) {{", i));
        w.indent();
        gen_seq_element(w, name, prefix, pg, elem, &cont, block_ids, preds);
        w.dedent();
        w.line("}");
    }
    w.line(&format!("if (idx == {}) {{ return 1; }}", elements.len()));
    w.line("return 0;");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit the body of one `if (idx == ...)` branch: statements that
/// either `return 0` on element failure or end with
/// `return <cont>;` (the continuation call).
#[allow(clippy::too_many_arguments)]
fn gen_seq_element(
    w: &mut crate::codegen::CodeWriter,
    name: &str,
    prefix: &str,
    pg: &ProcessedGrammar,
    elem: &Element,
    cont: &str,
    block_ids: &std::collections::HashMap<usize, usize>,
    preds: &[String],
) {
    let ret_cont = format!("return {};", cont);
    match &elem.kind {
        ElementKind::Action(_) => {
            w.line(&ret_cont);
        }
        ElementKind::Predicate(src) => {
            w.line(&format!("if (!({})) {{ return 0; }}", src));
            w.line(&ret_cont);
        }
        ElementKind::StringLiteral(s) => {
            w.line(&format!("if (!{}_lit(l, \"{}\")) {{ return 0; }}", prefix, escape_string(s)));
            w.line(&ret_cont);
        }
        ElementKind::CharSet(_) | ElementKind::Range(..) | ElementKind::Dot => {
            let expr = c_elem_pred(&elem.kind);
            let idx = preds.iter().position(|p| p == &expr).unwrap_or(0);
            w.line(&format!("if (!{}_class1(l, {}_cs{})) {{ return 0; }}", prefix, prefix, idx));
            w.line(&ret_cont);
        }
        ElementKind::Not(inner) => {
            let expr = format!("!({})", c_operand_expr(inner));
            let idx = preds.iter().position(|p| p == &expr).unwrap_or(0);
            w.line(&format!("if (!{}_class1(l, {}_cs{})) {{ return 0; }}", prefix, prefix, idx));
            w.line(&ret_cont);
        }
        ElementKind::RuleRef(r) | ElementKind::TokenRef(r) => {
            match resolve_lexer_ref(pg, r) {
                Some(target) => {
                    w.line(&format!("if (!{}(l)) {{ return 0; }}", target));
                    w.line(&ret_cont);
                }
                None => {
                    w.line("return 0;");
                }
            }
        }
        ElementKind::Group(block) => {
            let id = block_ids[&(block as *const AltBlock as usize)];
            w.line(&format!("if (!match_blk_{}(l)) {{ return 0; }}", id));
            w.line(&ret_cont);
        }
        ElementKind::Optional(block) => {
            let id = block_ids[&(block as *const AltBlock as usize)];
            w.line("int s0p = l->pos, s0l = l->line, s0c = l->col;");
            w.line(&format!("if (match_blk_{}(l)) {{", id));
            w.indent();
            w.line(&format!("if ({}) {{ return 1; }}", cont));
            w.line("l->pos = s0p; l->line = s0l; l->col = s0c;");
            w.dedent();
            w.line("}");
            w.line(&ret_cont);
        }
        ElementKind::ZeroOrMore(block) => {
            let id = block_ids[&(block as *const AltBlock as usize)];
            gen_quantified(w, name, prefix, id, cont, false);
        }
        ElementKind::OneOrMore(block) => {
            let id = block_ids[&(block as *const AltBlock as usize)];
            gen_quantified(w, name, prefix, id, cont, true);
        }
    }
}

/// Emit a greedy quantified block (`X*` / `X+`) with checkpoint
/// backtracking: consume as many iterations as possible while they
/// make progress, then retry the continuation (`cont`) from the most
/// iterations down to the fewest.
fn gen_quantified(
    w: &mut crate::codegen::CodeWriter,
    name: &str,
    prefix: &str,
    block_id: usize,
    cont: &str,
    required: bool,
) {
    let _ = name;
    let _ = prefix;
    w.line("int s0p = l->pos, s0l = l->line, s0c = l->col;");
    if required {
        w.line(&format!("if (!(match_blk_{}(l) && l->pos > s0p)) {{", block_id));
        w.indent();
        w.line("l->pos = s0p; l->line = s0l; l->col = s0c;");
        w.line("return 0;");
        w.dedent();
        w.line("}");
    }
    w.line("int cp_count = 0, cp_cap = 8;");
    w.line("int (*cps)[3] = malloc(sizeof(int[3]) * cp_cap);");
    w.line("cps[cp_count][0] = l->pos; cps[cp_count][1] = l->line; cps[cp_count][2] = l->col; cp_count++;");
    w.line("while (1) {");
    w.indent();
    w.line("int bp = l->pos;");
    w.line(&format!("if (!(match_blk_{}(l) && l->pos > bp)) {{ break; }}", block_id));
    w.line("if (cp_count >= cp_cap) { cp_cap *= 2; cps = realloc(cps, sizeof(int[3]) * cp_cap); }");
    w.line("cps[cp_count][0] = l->pos; cps[cp_count][1] = l->line; cps[cp_count][2] = l->col; cp_count++;");
    w.dedent();
    w.line("}");
    w.line("int ok = 0;");
    w.line("for (int i = cp_count - 1; i >= 0; i--) {");
    w.indent();
    w.line("l->pos = cps[i][0]; l->line = cps[i][1]; l->col = cps[i][2];");
    w.line(&format!("if ({}) {{ ok = 1; break; }}", cont));
    w.dedent();
    w.line("}");
    w.line("free(cps);");
    w.line("if (ok) { return 1; }");
    w.line("l->pos = s0p; l->line = s0l; l->col = s0c;");
    w.line("return 0;");
}

/// Emit `static int match_implicit_<tok>(XLexer* l)` for a literal
/// that appears in parser rules but has no lexer rule.
fn gen_implicit_matcher(w: &mut crate::codegen::CodeWriter, name: &str, prefix: &str, pg: &ProcessedGrammar, tok_name: &str, lit: &str) {
    let fn_name = lexer_matcher(pg, tok_name).expect("lexer matcher must exist for emitted rule");
    let escaped = escape_string(lit);

    w.line(&format!("static int {}({}Lexer* l) {{", fn_name, name));
    w.indent();
    w.line("int sp = l->pos, sl = l->line, sc = l->col;");
    w.line(&format!("if ({}_lit(l, \"{}\")) {{ return 1; }}", prefix, escaped));
    w.line("l->pos = sp; l->line = sl; l->col = sc;");
    w.line("return 0;");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit `static void tryMatchMode<mode>(XLexer* l, XLexResult* out)`
/// implementing ANTLR's lexer dispatch: every non-fragment rule in
/// the mode (plus implicit literals in the default mode) is
/// trial-matched from the same position; the LONGEST match wins,
/// ties break by rule order. The winner's `->` commands (`skip`,
/// `type(X)`, `mode(X)`, `pushMode(X)`, `popMode`) are applied
/// before filling `out`.
fn gen_mode_dispatch(
    w: &mut crate::codegen::CodeWriter,
    name: &str,
    _prefix: &str,
    pg: &ProcessedGrammar,
    mode: &str,
) {
    let mode_opt = if mode == DEFAULT_MODE {
        None
    } else {
        Some(mode)
    };
    let fn_name = format!("tryMatchMode{}", mode);

    let mut cands: Vec<DispatchCand> = Vec::new();
    // Implicit literals (string literals in parser rules) are defined
    // before lexer rules, matching ANTLR: `'let'` beats `ID: [a-z]+` on
    // equal-length matches because ties break by candidate order.
    if mode == DEFAULT_MODE {
        for (tok, _) in &pg.implicit_literals {
            cands.push(DispatchCand::Lit(tok.as_str()));
        }
    }
    for rule in pg.grammar.lexer_rules_in_mode(mode_opt) {
        if !rule.is_fragment {
            cands.push(DispatchCand::Rule(rule));
        }
    }

    w.line(&format!("static void {}({}Lexer* l, XLexResult* out) {{", fn_name, name));
    w.indent();
    w.line("int sp = l->pos, sl = l->line, sc = l->col;");
    w.line("int best_end = -1, best_idx = -1, bl = 0, bc = 0;");
    w.blank();

    for (idx, cand) in cands.iter().enumerate() {
        let matcher = match cand {
            DispatchCand::Rule(r) => lexer_matcher(pg, &r.name).expect("lexer matcher must exist for emitted rule"),
            DispatchCand::Lit(t) => lexer_matcher(pg, t).expect("lexer matcher must exist for emitted rule"),
        };
        w.line("l->pos = sp; l->line = sl; l->col = sc;");
        w.line(&format!("if ({}(l)) {{", matcher));
        w.indent();
        w.line("if (l->pos > sp && l->pos > best_end) {");
        w.indent();
        w.line(&format!("best_end = l->pos; best_idx = {}; bl = l->line; bc = l->col;", idx));
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
    }
    w.blank();

    w.line("if (best_idx < 0) {");
    w.indent();
    w.line("l->pos = sp; l->line = sl; l->col = sc;");
    w.line("return;");
    w.dedent();
    w.line("}");
    w.line("l->pos = best_end; l->line = bl; l->col = bc;");
    w.line("switch (best_idx) {");
    w.indent();
    for (idx, cand) in cands.iter().enumerate() {
        w.line(&format!("case {}: {{", idx));
        w.indent();
        match cand {
            DispatchCand::Rule(rule) => {
                for cmd in &rule.commands {
                    match cmd.name.as_str() {
                        "pushMode" => {
                            if let Some(m) = &cmd.arg {
                                w.line(&format!(
                                    "if (l->mode_depth < 64) {{ l->mode_stack[l->mode_depth++] = l->mode; }} l->mode = \"{}\";",
                                    m
                                ));
                            }
                        }
                        "mode" => {
                            if let Some(m) = &cmd.arg {
                                w.line(&format!("l->mode = \"{}\";", m));
                            }
                        }
                        "popMode" => {
                            w.line(&format!(
                                "l->mode = l->mode_depth > 0 ? l->mode_stack[--l->mode_depth] : \"{}\";",
                                DEFAULT_MODE
                            ));
                        }
                        _ => {}
                    }
                }
                if rule.is_skip() {
                    w.line("out->step = 1; return;");
                } else {
                    let kind = rule
                        .commands
                        .iter()
                        .find(|c| c.name == "type")
                        .and_then(|c| c.arg.as_deref())
                        .unwrap_or(&rule.name);
                    w.line("out->step = 2;");
                    w.line(&format!("out->kind = {}_Token_{};", name, kind));
                    w.line("out->text = malloc(best_end - sp + 1);");
                    w.line("memcpy(out->text, l->input + sp, best_end - sp);");
                    w.line("out->text[best_end - sp] = '\\0';");
                    w.line("out->line = sl; out->col = sc;");
                    let ch = channel_expr(pg, rule);
                    w.line(&format!("out->channel = {};", ch));
                    w.line("return;");
                }
            }
            DispatchCand::Lit(tok) => {
                w.line("out->step = 2;");
                w.line(&format!("out->kind = {}_Token_{};", name, tok));
                w.line("out->text = malloc(best_end - sp + 1);");
                w.line("memcpy(out->text, l->input + sp, best_end - sp);");
                w.line("out->text[best_end - sp] = '\\0';");
                w.line("out->line = sl; out->col = sc;");
                w.line("out->channel = 0;");
                w.line("return;");
            }
        }
        w.dedent();
        w.line("}");
    }
    w.dedent();
    w.line("}");
    w.line("return;");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Recursively collect the single-char predicate expressions needed
/// by charset/range/dot/complement elements, deduplicated in
/// first-seen order.
fn collect_char_preds(elements: &[Element], preds: &mut Vec<String>) {
    for elem in elements {
        match &elem.kind {
            ElementKind::CharSet(_) | ElementKind::Range(..) | ElementKind::Dot => {
                let expr = c_elem_pred(&elem.kind);
                if !preds.contains(&expr) {
                    preds.push(expr);
                }
            }
            ElementKind::Not(inner) => {
                let expr = format!("!({})", c_operand_expr(inner));
                if !preds.contains(&expr) {
                    preds.push(expr);
                }
            }
            ElementKind::Group(block) | ElementKind::Optional(block)
            | ElementKind::ZeroOrMore(block) | ElementKind::OneOrMore(block) => {
                for alt in &block.alternatives {
                    collect_char_preds(&alt.elements, preds);
                }
            }
            _ => {}
        }
    }
}

/// The predicate expression (over binding `c`) for an element that
/// consumes exactly one char when it matches.
fn c_elem_pred(kind: &ElementKind) -> String {
    match kind {
        ElementKind::CharSet(cs) => c_charset_expr(cs),
        ElementKind::Range(a, b) => {
            format!("({} <= c && c <= {})", c_char_lit(a), c_char_lit(b))
        }
        ElementKind::Dot => "1".to_string(),
        ElementKind::Not(inner) => format!("!({})", c_operand_expr(inner)),
        _ => "0".to_string(),
    }
}

/// The predicate expression (over binding `c`) for the operand of a
/// `~` complement — mirrors `cpp_charset_pred`.
fn c_operand_expr(kind: &ElementKind) -> String {
    match kind {
        ElementKind::CharSet(cs) => c_charset_expr(cs),
        ElementKind::StringLiteral(s) => match s.chars().next() {
            Some(c) => format!("c == {}", c_char_lit_char(c)),
            None => "0".to_string(),
        },
        ElementKind::Range(a, b) => {
            format!("({} <= c && c <= {})", c_char_lit(a), c_char_lit(b))
        }
        ElementKind::Dot => "1".to_string(),
        ElementKind::Not(inner) => format!("!({})", c_operand_expr(inner)),
        ElementKind::Group(block) => {
            let parts: Vec<String> = block
                .alternatives
                .iter()
                .map(|alt| {
                    if alt.elements.len() == 1 {
                        c_operand_expr(&alt.elements[0].kind)
                    } else {
                        "0".to_string()
                    }
                })
                .collect();
            format!("({})", parts.join(" || "))
        }
        _ => "0".to_string(),
    }
}

fn c_charset_expr(cs: &CharSetDef) -> String {
    let range_check = |r: &CharRange| -> String {
        if r.start == r.end {
            format!("c == {}", c_char_lit_char(r.start))
        } else {
            format!("({} <= c && c <= {})", c_char_lit_char(r.start), c_char_lit_char(r.end))
        }
    };

    let mut buf = String::new();
    for (i, r) in cs.ranges.iter().enumerate() {
        if i > 0 {
            buf.push_str(" || ");
        }
        buf.push_str(&range_check(r));
    }
    if cs.ranges.is_empty() {
        buf.push('0');
    }
    if cs.negated {
        return format!("!({})", buf);
    }
    buf
}

fn c_char_lit(content: &str) -> String {
    match content.chars().next() {
        Some(c) => c_char_lit_char(c),
        None => "'\\uFFFD'".to_string(),
    }
}

fn c_char_lit_char(c: char) -> String {
    match c {
        '\\' => "'\\\\'".to_string(),
        '\'' => "'\\''".to_string(),
        '\n' => "'\\n'".to_string(),
        '\r' => "'\\r'".to_string(),
        '\t' => "'\\t'".to_string(),
        '\0' => "'\\0'".to_string(),
        c if (c as u32) < 0x20 || (c as u32) > 0x7E => format!("(char)0x{:02X}", c as u32),
        c => format!("'{}'", c),
    }
}

