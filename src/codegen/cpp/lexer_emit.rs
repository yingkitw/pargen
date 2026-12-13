//! CPP lexer-side emitters: token types, the lexer,
//! altset/sequence block matchers, implicit-literal matchers, and mode
//! dispatch. Split from `cpp.rs` — regenerate both halves together.
use super::{DispatchCand};


use crate::analysis::ProcessedGrammar;
use crate::codegen::{channel_expr, collect_alt_blocks, escape_string, lexer_matcher, resolve_lexer_ref, };
use crate::grammar::ast::*;
use super::cpp_token_ident;

pub(super) fn gen_token_enum(w: &mut crate::codegen::CodeWriter, name: &str, tokens: &[String], pg: &ProcessedGrammar) {
    w.line(&format!("enum class {}TokenKind {{", name));
    w.indent();
    for tok in tokens {
        w.line(&format!("{},", cpp_token_ident(tok)));
    }
    for implicit in &pg.implicit_tokens {
        if !tokens.contains(implicit) {
            w.line(&format!("{},", cpp_token_ident(implicit)));
        }
    }
    w.line("Eof,");
    w.dedent();
    w.line("};");
    w.blank();
}

pub(super) fn gen_token_struct(w: &mut crate::codegen::CodeWriter, name: &str) {
    w.line(&format!("struct {}Token {{", name));
    w.indent();
    w.line(&format!("{}TokenKind kind;", name));
    w.line("std::string text;");
    w.line("int line = 0;");
    w.line("int col = 0;");
    w.line("int channel = 0;  // 0 = default (parser-visible), nonzero = off-channel");
    w.dedent();
    w.line("};");
    w.blank();
}

pub(super) fn gen_lexer_class(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    // Collect every AltBlock reachable through quantifier/group
    // elements so each gets a `match_blk_<id>` matcher fn.
    let mut blocks: Vec<&AltBlock> = Vec::new();
    for rule in pg.lexer_rules() {
        for alt in &rule.alternatives {
            collect_alt_blocks(&alt.elements, &mut blocks);
        }
    }
    let block_ids: std::collections::HashMap<usize, usize> = blocks
        .iter()
        .enumerate()
        .map(|(i, b)| (*b as *const AltBlock as usize, i))
        .collect();
    let block_ids = &block_ids;
    let modes = pg.grammar.lexer_modes();

    w.line(&format!("class {}Lexer {{", name));
    w.indent();
    w.line("public:");
    w.indent();
    w.line(&format!("explicit {}Lexer(const std::string& input) : input_(input), pos_(0), line_(1), col_(1), mode_(\"DEFAULT_MODE\") {{}}", name));
    w.blank();

    w.line(&format!("std::vector<{}Token> tokenize() {{", name));
    w.indent();
    w.line(&format!("std::vector<{}Token> tokens;", name));
    w.line("while (pos_ < input_.size()) {");
    w.indent();
    w.line("LexResult r;");
    for (i, mode) in modes.iter().enumerate() {
        let kw = if i == 0 { "if" } else { "else if" };
        w.line(&format!(
            "{} (mode_ == \"{}\") {{ r = tryMatchMode{}(); }}",
            kw, mode, mode
        ));
    }
    w.line("else { r.step = LexStep::NoMatch; }");
    w.line("if (r.step == LexStep::Token) { tokens.push_back(*r.token); }");
    w.line("else if (r.step == LexStep::NoMatch) {");
    w.indent();
    w.line("throw std::runtime_error(\"Unexpected character at line \" + std::to_string(line_) + \" col \" + std::to_string(col_));");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("tokens.push_back({}Token{{{name}TokenKind::Eof, \"\", line_, col_}});", name, name = name));
    w.line("return tokens;");
    w.dedent();
    w.line("}");
    w.dedent();
    w.blank();

    w.line("private:");
    w.indent();
    w.line("enum class LexStep { NoMatch, Skip, Token };");
    w.line("struct LexResult {");
    w.indent();
    w.line("LexStep step = LexStep::NoMatch;");
    w.line(&format!("std::optional<{}Token> token;", name));
    w.dedent();
    w.line("};");
    w.line("struct Pos { size_t p; int l; int c; };");
    w.line("std::string input_;");
    w.line("size_t pos_;");
    w.line("int line_;");
    w.line("int col_;");
    w.line("std::string mode_;");
    w.line("std::vector<std::string> modeStack_;");
    w.blank();

    w.line("void advance() {");
    w.indent();
    w.line("if (pos_ < input_.size()) {");
    w.indent();
    w.line("if (input_[pos_] == '\\n') { line_++; col_ = 1; }");
    w.line("else { col_++; }");
    w.line("pos_++;");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("bool lit(const std::string& s) {");
    w.indent();
    w.line("if (pos_ + s.size() > input_.size()) { return false; }");
    w.line("for (size_t i = 0; i < s.size(); i++) {");
    w.indent();
    w.line("if (input_[pos_ + i] != s[i]) { return false; }");
    w.dedent();
    w.line("}");
    w.line("for (size_t i = 0; i < s.size(); i++) { advance(); }");
    w.line("return true;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("template <typename F>");
    w.line("bool class1(F f) {");
    w.indent();
    w.line("if (pos_ < input_.size()) {");
    w.indent();
    w.line("char c = input_[pos_];");
    w.line("if (f(c)) { advance(); return true; }");
    w.dedent();
    w.line("}");
    w.line("return false;");
    w.dedent();
    w.line("}");
    w.blank();

    for (i, block) in blocks.iter().enumerate() {
        gen_altset(w, pg, &format!("match_blk_{}", i), &block.alternatives, block_ids);
    }

    for rule in pg.lexer_rules() {
        gen_altset(w, pg, &lexer_matcher(pg, &rule.name).expect("lexer matcher must exist for emitted rule"), &rule.alternatives, block_ids);
    }

    for (tok_name, lit) in &pg.implicit_literals {
        gen_implicit_matcher(w, pg, tok_name, lit);
    }

    for mode in &modes {
        gen_mode_dispatch(w, name, pg, mode);
    }

    w.dedent();
    w.line("};");
    w.blank();
}

/// Emit a matcher pair for one alternative set (a lexer rule's
/// alternatives or a `( ... )` block's alternatives):
///
/// - `bool match_<set>()` — tries every alternative from the same
///   start position and keeps the LONGEST match (ANTLR lexer
///   semantics); ties go to the earliest alternative. Leaves
///   `pos_`/`line_`/`col_` at the end of the match; on failure
///   restores all three and returns false.
/// - `bool match_<set>_alt<j>(size_t idx)` — recursive sequence
///   matcher for alternative `j`. `idx` is the element index;
///   quantifier elements record checkpoints and backtrack into the
///   continuation (`idx + 1`) from most iterations to fewest.
fn gen_altset(
    w: &mut crate::codegen::CodeWriter,
    pg: &ProcessedGrammar,
    set_name: &str,
    alternatives: &[Alternative],
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    w.line(&format!("bool {}() {{", set_name));
    w.indent();
    w.line("Pos sp{pos_, line_, col_};");
    w.line("Pos best{0, 0, 0};");
    w.line("bool found = false;");
    w.blank();
    for j in 0..alternatives.len() {
        w.line("pos_ = sp.p; line_ = sp.l; col_ = sp.c;");
        w.line(&format!("if ({}_alt{}(0)) {{", set_name, j));
        w.indent();
        w.line("if (!found || pos_ > best.p) { best = Pos{pos_, line_, col_}; found = true; }");
        w.dedent();
        w.line("}");
    }
    w.blank();
    w.line("if (!found) { pos_ = sp.p; line_ = sp.l; col_ = sp.c; return false; }");
    w.line("pos_ = best.p; line_ = best.l; col_ = best.c;");
    w.line("return true;");
    w.dedent();
    w.line("}");
    w.blank();

    for (j, alt) in alternatives.iter().enumerate() {
        gen_alt_seq_fn(w, pg, set_name, j, &alt.elements, block_ids);
    }
}

/// Emit `bool match_<set>_alt<j>(size_t idx)` — an `if (idx == ...)`
/// chain over element positions. The final `idx` case is the
/// successful terminal (`true`).
fn gen_alt_seq_fn(
    w: &mut crate::codegen::CodeWriter,
    pg: &ProcessedGrammar,
    set_name: &str,
    alt_idx: usize,
    elements: &[Element],
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    let fn_name = format!("{}_alt{}", set_name, alt_idx);
    let cont = format!("{}_alt{}(idx + 1)", set_name, alt_idx);
    w.line(&format!("bool {}(size_t idx) {{", fn_name));
    w.indent();
    for (i, elem) in elements.iter().enumerate() {
        w.line(&format!("if (idx == {}) {{", i));
        w.indent();
        gen_seq_element(w, pg, elem, &cont, block_ids);
        w.dedent();
        w.line("}");
    }
    w.line(&format!("if (idx == {}) {{ return true; }}", elements.len()));
    w.line("return false;");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit the body of one `if (idx == ...)` branch: statements that
/// either `return false` on element failure or end with
/// `return <cont>;` (the continuation call).
fn gen_seq_element(
    w: &mut crate::codegen::CodeWriter,
    pg: &ProcessedGrammar,
    elem: &Element,
    cont: &str,
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    let ret_cont = format!("return {};", cont);
    match &elem.kind {
        ElementKind::Action(_) => {
            w.line(&ret_cont);
        }
        ElementKind::Predicate(src) => {
            w.line(&format!("if (!({})) {{ return false; }}", src));
            w.line(&ret_cont);
        }
        ElementKind::StringLiteral(s) => {
            w.line(&format!("if (!lit(\"{}\")) {{ return false; }}", escape_string(s)));
            w.line(&ret_cont);
        }
        ElementKind::CharSet(cs) => {
            let pred = cpp_charset_expr(cs);
            w.line(&format!("if (!class1([](char c) {{ return {}; }})) {{ return false; }}", pred));
            w.line(&ret_cont);
        }
        ElementKind::Range(a, b) => {
            w.line(&format!(
                "if (!class1([](char c) {{ return {} <= c && c <= {}; }})) {{ return false; }}",
                cpp_char_lit(a),
                cpp_char_lit(b)
            ));
            w.line(&ret_cont);
        }
        ElementKind::Dot => {
            w.line("if (!class1([](char c) { return true; })) { return false; }");
            w.line(&ret_cont);
        }
        ElementKind::Not(inner) => {
            let pred = cpp_charset_pred(inner);
            w.line(&format!("if (!class1([](char c) {{ return !({}); }})) {{ return false; }}", pred));
            w.line(&ret_cont);
        }
        ElementKind::RuleRef(r) | ElementKind::TokenRef(r) => {
            match resolve_lexer_ref(pg, r) {
                Some(target) => {
                    w.line(&format!("if (!{}()) {{ return false; }}", target));
                    w.line(&ret_cont);
                }
                None => {
                    w.line("return false;");
                }
            }
        }
        ElementKind::Group(block) => {
            let id = block_ids[&(block as *const AltBlock as usize)];
            w.line(&format!("if (!match_blk_{}()) {{ return false; }}", id));
            w.line(&ret_cont);
        }
        ElementKind::Optional(block) => {
            let id = block_ids[&(block as *const AltBlock as usize)];
            w.line("Pos s0{pos_, line_, col_};");
            w.line(&format!("if (match_blk_{}()) {{", id));
            w.indent();
            w.line(&format!("if ({}) {{ return true; }}", cont));
            w.line("pos_ = s0.p; line_ = s0.l; col_ = s0.c;");
            w.dedent();
            w.line("}");
            w.line(&ret_cont);
        }
        ElementKind::ZeroOrMore(block) => {
            let id = block_ids[&(block as *const AltBlock as usize)];
            gen_quantified(w, id, cont, false);
        }
        ElementKind::OneOrMore(block) => {
            let id = block_ids[&(block as *const AltBlock as usize)];
            gen_quantified(w, id, cont, true);
        }
    }
}

/// Emit a greedy quantified block (`X*` / `X+`) with checkpoint
/// backtracking: consume as many iterations as possible while they
/// make progress, then retry the continuation (`cont`) from the most
/// iterations down to the fewest.
fn gen_quantified(w: &mut crate::codegen::CodeWriter, block_id: usize, cont: &str, required: bool) {
    w.line("Pos s0{pos_, line_, col_};");
    if required {
        w.line(&format!("if (!(match_blk_{}() && pos_ > s0.p)) {{", block_id));
        w.indent();
        w.line("pos_ = s0.p; line_ = s0.l; col_ = s0.c;");
        w.line("return false;");
        w.dedent();
        w.line("}");
    }
    w.line("std::vector<Pos> cps;");
    w.line("cps.push_back(Pos{pos_, line_, col_});");
    w.line("while (true) {");
    w.indent();
    w.line("Pos b{pos_, line_, col_};");
    w.line(&format!("if (!(match_blk_{}() && pos_ > b.p)) {{ break; }}", block_id));
    w.line("cps.push_back(Pos{pos_, line_, col_});");
    w.dedent();
    w.line("}");
    w.line("for (auto it = cps.rbegin(); it != cps.rend(); ++it) {");
    w.indent();
    w.line("pos_ = it->p; line_ = it->l; col_ = it->c;");
    w.line(&format!("if ({}) {{ return true; }}", cont));
    w.dedent();
    w.line("}");
    w.line("pos_ = s0.p; line_ = s0.l; col_ = s0.c;");
    w.line("return false;");
}

/// Emit `bool match_implicit_<tok>()` for a literal that appears in
/// parser rules but has no lexer rule.
fn gen_implicit_matcher(w: &mut crate::codegen::CodeWriter, pg: &ProcessedGrammar, tok_name: &str, lit: &str) {
    let fn_name = lexer_matcher(pg, tok_name).expect("lexer matcher must exist for emitted rule");
    let escaped = escape_string(lit);

    w.line(&format!("bool {}() {{", fn_name));
    w.indent();
    w.line("Pos sp{pos_, line_, col_};");
    w.line(&format!("if (lit(\"{}\")) {{ return true; }}", escaped));
    w.line("pos_ = sp.p; line_ = sp.l; col_ = sp.c;");
    w.line("return false;");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit `LexResult tryMatchMode<mode>()` implementing ANTLR's lexer
/// dispatch: every non-fragment rule in the mode (plus implicit
/// literals in the default mode) is trial-matched from the same
/// position; the LONGEST match wins, ties break by rule order. The
/// winner's `->` commands (`skip`, `type(X)`, `mode(X)`,
/// `pushMode(X)`, `popMode`) are applied before returning the step.
fn gen_mode_dispatch(
    w: &mut crate::codegen::CodeWriter,
    name: &str,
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

    w.line(&format!("LexResult {}() {{", fn_name));
    w.indent();
    w.line("Pos sp{pos_, line_, col_};");
    w.line("size_t bestEnd = 0;");
    w.line("int bestIdx = -1;");
    w.line("Pos best{0, 0, 0};");
    w.line("bool found = false;");
    w.blank();

    for (idx, cand) in cands.iter().enumerate() {
        let matcher = match cand {
            DispatchCand::Rule(r) => format!("{}()", lexer_matcher(pg, &r.name).expect("lexer matcher must exist for emitted rule")),
            DispatchCand::Lit(t) => format!("{}()", lexer_matcher(pg, t).expect("lexer matcher must exist for emitted rule")),
        };
        w.line("pos_ = sp.p; line_ = sp.l; col_ = sp.c;");
        w.line(&format!("if ({}) {{", matcher));
        w.indent();
        w.line("if (pos_ > sp.p && (!found || pos_ > bestEnd)) {");
        w.indent();
        w.line(&format!("bestEnd = pos_; bestIdx = {}; best = Pos{{pos_, line_, col_}}; found = true;", idx));
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
    }
    w.blank();

    w.line("if (!found) {");
    w.indent();
    w.line("pos_ = sp.p; line_ = sp.l; col_ = sp.c;");
    w.line("return LexResult{};");
    w.dedent();
    w.line("}");
    w.line("pos_ = bestEnd; line_ = best.l; col_ = best.c;");
    w.line("LexResult r;");
    w.line("switch (bestIdx) {");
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
                                    "modeStack_.push_back(mode_); mode_ = \"{}\";",
                                    m
                                ));
                            }
                        }
                        "mode" => {
                            if let Some(m) = &cmd.arg {
                                w.line(&format!("mode_ = \"{}\";", m));
                            }
                        }
                        "popMode" => {
                            w.line(&format!(
                                "mode_ = modeStack_.empty() ? \"{}\" : modeStack_.back(); if (!modeStack_.empty()) modeStack_.pop_back();",
                                DEFAULT_MODE
                            ));
                        }
                        _ => {}
                    }
                }
                if rule.is_skip() {
                    w.line("r.step = LexStep::Skip; return r;");
                } else {
                    let kind = rule
                        .commands
                        .iter()
                        .find(|c| c.name == "type")
                        .and_then(|c| c.arg.as_deref())
                        .unwrap_or(&rule.name);
                    w.line("r.step = LexStep::Token;");
                    let ch = channel_expr(pg, rule);
                    w.line(&format!(
                        "r.token = {}Token{{{name}TokenKind::{}, std::string(input_.substr(sp.p, bestEnd - sp.p)), sp.l, sp.c, {}}};",
                        name, cpp_token_ident(kind), ch
                    ));
                    w.line("return r;");
                }
            }
            DispatchCand::Lit(tok) => {
                w.line("r.step = LexStep::Token;");
                w.line(&format!(
                    "r.token = {}Token{{{name}TokenKind::{}, input_.substr(sp.p, bestEnd - sp.p), sp.l, sp.c}};",
                    name, cpp_token_ident(tok)
                ));
                w.line("return r;");
            }
        }
        w.dedent();
        w.line("}");
    }
    w.dedent();
    w.line("}");
    w.line("return r;");
    w.dedent();
    w.line("}");
    w.blank();
}

fn cpp_charset_pred(kind: &ElementKind) -> String {
    match kind {
        ElementKind::CharSet(cs) => cpp_charset_expr(cs),
        ElementKind::StringLiteral(s) => match s.chars().next() {
            Some(c) => format!("c == {}", cpp_char_lit_char(c)),
            None => "false".to_string(),
        },
        ElementKind::Range(a, b) => {
            format!("({} <= c && c <= {})", cpp_char_lit(a), cpp_char_lit(b))
        }
        ElementKind::Dot => "true".to_string(),
        ElementKind::Not(inner) => format!("!({})", cpp_charset_pred(inner)),
        ElementKind::Group(block) => {
            let parts: Vec<String> = block
                .alternatives
                .iter()
                .map(|alt| {
                    if alt.elements.len() == 1 {
                        cpp_charset_pred(&alt.elements[0].kind)
                    } else {
                        "false".to_string()
                    }
                })
                .collect();
            format!("({})", parts.join(" || "))
        }
        _ => "false".to_string(),
    }
}

fn cpp_charset_expr(cs: &CharSetDef) -> String {
    let range_check = |r: &CharRange| -> String {
        if r.start == r.end {
            format!("c == {}", cpp_char_lit_char(r.start))
        } else {
            format!("({} <= c && c <= {})", cpp_char_lit_char(r.start), cpp_char_lit_char(r.end))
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
        buf.push_str("false");
    }
    if cs.negated {
        return format!("!({})", buf);
    }
    buf
}

fn cpp_char_lit(content: &str) -> String {
    match content.chars().next() {
        Some(c) => cpp_char_lit_char(c),
        None => "'\\uFFFD'".to_string(),
    }
}

fn cpp_char_lit_char(c: char) -> String {
    match c {
        '\\' => "'\\\\'".to_string(),
        '\'' => "'\\\''".to_string(),
        '\n' => "'\\n'".to_string(),
        '\r' => "'\\r'".to_string(),
        '\t' => "'\\t'".to_string(),
        '\0' => "'\\0'".to_string(),
        c if (c as u32) < 0x20 || (c as u32) > 0x7E => format!("(char)0x{:02X}", c as u32),
        c => format!("'{}'", c),
    }
}

