//! TYPESCRIPT lexer-side emitters: token types, the lexer,
//! altset/sequence block matchers, implicit-literal matchers, and mode
//! dispatch. Split from `typescript.rs` — regenerate both halves together.
use super::{DispatchCand};


use crate::analysis::ProcessedGrammar;
use crate::codegen::{channel_expr, collect_alt_blocks, escape_string, lexer_matcher, resolve_lexer_ref, };
use crate::grammar::ast::*;

pub(super) fn gen_token_enum(w: &mut crate::codegen::CodeWriter, name: &str, tokens: &[String], pg: &ProcessedGrammar) {
    w.line(&format!("export enum {}TokenKind {{", name));
    w.indent();
    for tok in tokens {
        w.line(&format!("{},", tok));
    }
    for implicit in &pg.implicit_tokens {
        if !tokens.contains(implicit) {
            w.line(&format!("{},", implicit));
        }
    }
    w.line("Eof = 'EOF',");
    w.dedent();
    w.line("}");
    w.blank();
}

pub(super) fn gen_token_interface(w: &mut crate::codegen::CodeWriter, name: &str) {
    w.line(&format!("export interface {}Token {{", name));
    w.indent();
    w.line(&format!("kind: {}TokenKind;", name));
    w.line("text: string;");
    w.line("line: number;");
    w.line("col: number;");
    w.line("/** Lexer channel: 0 = default (parser-visible), nonzero = off-channel. */");
    w.line("channel: number;");
    w.dedent();
    w.line("}");
    w.blank();
}

pub(super) fn gen_lexer(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    // Collect every AltBlock reachable through quantifier/group elements
    // so each gets a `match_blk_<id>` matcher fn.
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

    w.line(&format!("export type {}LexerMode =", name));
    w.indent();
    for (i, mode) in modes.iter().enumerate() {
        w.line(&format!("'{}'{}", mode, if i + 1 == modes.len() { ";" } else { " |" }));
    }
    w.dedent();
    w.blank();

    w.line(&format!("export type {}LexStep =", name));
    w.indent();
    w.line("| { kind: 'noMatch' }");
    w.line("| { kind: 'skip' }");
    w.line(&format!("| {{ kind: 'token'; token: {}Token }};", name));
    w.dedent();
    w.blank();

    w.line(&format!("export class {}Lexer {{", name));
    w.indent();
    w.line("private input: string;");
    w.line("private pos: number;");
    w.line("private line: number;");
    w.line("private col: number;");
    w.line(&format!("private mode: {}LexerMode;", name));
    w.line(&format!("private modeStack: {}LexerMode[];", name));
    w.blank();

    w.line("constructor(input: string) {");
    w.indent();
    w.line("this.input = input;");
    w.line("this.pos = 0;");
    w.line("this.line = 1;");
    w.line("this.col = 1;");
    w.line(&format!("this.mode = '{}' as {}LexerMode;", DEFAULT_MODE, name));
    w.line("this.modeStack = [];");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("tokenize(): {}Token[] {{", name));
    w.indent();
    w.line(&format!("const tokens: {}Token[] = [];", name));
    w.line("while (this.pos < this.input.length) {");
    w.indent();
    w.line(&format!("let step: {}LexStep = {{ kind: 'noMatch' }};", name));
    w.line("switch (this.mode) {");
    w.indent();
    for mode in &modes {
        w.line(&format!("case '{}': step = this.tryMatchMode{}(); break;", mode, mode));
    }
    w.dedent();
    w.line("}");
    w.line("switch (step.kind) {");
    w.indent();
    w.line("case 'token': tokens.push(step.token); break;");
    w.line("case 'skip': break;");
    w.line("case 'noMatch':");
    w.indent();
    w.line("throw new Error(`Unexpected character '${this.input[this.pos]}' at line ${this.line} col ${this.col}`);");
    w.dedent();
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line(&format!("tokens.push({{ kind: {}TokenKind.Eof, text: '', line: this.line, col: this.col, channel: 0 }});", name));
    w.line("return tokens;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("private advance(): void {");
    w.indent();
    w.line("if (this.pos < this.input.length) {");
    w.indent();
    w.line("if (this.input[this.pos] === '\\n') { this.line++; this.col = 1; }");
    w.line("else { this.col++; }");
    w.line("this.pos++;");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("private peek(offset: number = 0): string | undefined {");
    w.indent();
    w.line("return this.input[this.pos + offset];");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("private lit(s: string): boolean {");
    w.indent();
    w.line("if (this.pos + s.length > this.input.length) { return false; }");
    w.line("for (let i = 0; i < s.length; i++) {");
    w.indent();
    w.line("if (this.input[this.pos + i] !== s[i]) { return false; }");
    w.dedent();
    w.line("}");
    w.line("for (let i = 0; i < s.length; i++) { this.advance(); }");
    w.line("return true;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("private class1(f: (c: string) => boolean): boolean {");
    w.indent();
    w.line("const c = this.peek();");
    w.line("if (c !== undefined && f(c)) { this.advance(); return true; }");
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
    w.line("}");
    w.blank();
}

/// Emit a matcher pair for one alternative set (a lexer rule's
/// alternatives or a `( ... )` block's alternatives):
///
/// - `private match_<set>(): boolean` — tries every alternative from
///   the same start position and keeps the LONGEST match (ANTLR lexer
///   semantics); ties go to the earliest alternative. Leaves
///   `pos`/`line`/`col` at the end of the match; on failure restores
///   all three and returns false.
/// - `private match_<set>_alt<j>(idx: number): boolean` — recursive
///   sequence matcher for alternative `j`. `idx` is the element index;
///   quantifier elements record checkpoints and backtrack into the
///   continuation (`idx + 1`) from most iterations to fewest.
fn gen_altset(
    w: &mut crate::codegen::CodeWriter,
    pg: &ProcessedGrammar,
    set_name: &str,
    alternatives: &[Alternative],
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    w.line(&format!("private {}(): boolean {{", set_name));
    w.indent();
    w.line("const sp = this.pos, sl = this.line, sc = this.col;");
    w.line("let best = -1, bl = 0, bc = 0;");
    w.blank();
    for j in 0..alternatives.len() {
        w.line("this.pos = sp; this.line = sl; this.col = sc;");
        w.line(&format!("if (this.{}_alt{}(0)) {{", set_name, j));
        w.indent();
        w.line("if (this.pos > best) { best = this.pos; bl = this.line; bc = this.col; }");
        w.dedent();
        w.line("}");
    }
    w.blank();
    w.line("if (best < 0) { this.pos = sp; this.line = sl; this.col = sc; return false; }");
    w.line("this.pos = best; this.line = bl; this.col = bc;");
    w.line("return true;");
    w.dedent();
    w.line("}");
    w.blank();

    for (j, alt) in alternatives.iter().enumerate() {
        gen_alt_seq_fn(w, pg, set_name, j, &alt.elements, block_ids);
    }
}

/// Emit `private match_<set>_alt<j>(idx: number): boolean` — a
/// `switch (idx)` dispatch over element positions. Case
/// `elements.len()` is the successful terminal (`true`).
fn gen_alt_seq_fn(
    w: &mut crate::codegen::CodeWriter,
    pg: &ProcessedGrammar,
    set_name: &str,
    alt_idx: usize,
    elements: &[Element],
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    let fn_name = format!("{}_alt{}", set_name, alt_idx);
    let cont = format!("this.{}_alt{}(idx + 1)", set_name, alt_idx);
    w.line(&format!("private {}(idx: number): boolean {{", fn_name));
    w.indent();
    w.line("switch (idx) {");
    w.indent();
    for (i, elem) in elements.iter().enumerate() {
        w.line(&format!("case {}: {{", i));
        w.indent();
        gen_seq_element(w, pg, elem, &cont, block_ids);
        w.dedent();
        w.line("}");
        w.line("break;");
    }
    w.line(&format!("case {}: return true;", elements.len()));
    w.line("default: return false;");
    w.dedent();
    w.line("}");
    w.line("return false;");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit the body of one `case` block: statements that either
/// `return false` on element failure or end with `return <cont>`
/// (the continuation call).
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
            w.line(&format!("if (!this.lit(\"{}\")) {{ return false; }}", escape_string(s)));
            w.line(&ret_cont);
        }
        ElementKind::CharSet(cs) => {
            let pred = ts_charset_expr(cs);
            w.line(&format!(
                "if (!this.class1((c) => {})) {{ return false; }}",
                pred
            ));
            w.line(&ret_cont);
        }
        ElementKind::Range(a, b) => {
            w.line(&format!(
                "if (!this.class1((c) => {} <= c && c <= {})) {{ return false; }}",
                ts_char_lit(a),
                ts_char_lit(b)
            ));
            w.line(&ret_cont);
        }
        ElementKind::Dot => {
            w.line("if (!this.class1((c) => true)) { return false; }");
            w.line(&ret_cont);
        }
        ElementKind::Not(inner) => {
            let pred = ts_char_set_pred(inner);
            w.line(&format!(
                "if (!this.class1((c) => !({}))) {{ return false; }}",
                pred
            ));
            w.line(&ret_cont);
        }
        ElementKind::RuleRef(r) | ElementKind::TokenRef(r) => {
            match resolve_lexer_ref(pg, r) {
                Some(target) => {
                    w.line(&format!("if (!this.{}()) {{ return false; }}", target));
                    w.line(&ret_cont);
                }
                None => {
                    w.line("return false;");
                }
            }
        }
        ElementKind::Group(block) => {
            let id = block_ids[&(block as *const AltBlock as usize)];
            w.line(&format!("if (!this.match_blk_{}()) {{ return false; }}", id));
            w.line(&ret_cont);
        }
        ElementKind::Optional(block) => {
            let id = block_ids[&(block as *const AltBlock as usize)];
            w.line("const s0 = [this.pos, this.line, this.col];");
            w.line(&format!("if (this.match_blk_{}()) {{", id));
            w.indent();
            w.line(&format!("if ({}) {{ return true; }}", cont));
            w.line("this.pos = s0[0]; this.line = s0[1]; this.col = s0[2];");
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
    w.line("const s0 = [this.pos, this.line, this.col];");
    if required {
        w.line(&format!(
            "if (!(this.match_blk_{}() && this.pos > s0[0])) {{",
            block_id
        ));
        w.indent();
        w.line("this.pos = s0[0]; this.line = s0[1]; this.col = s0[2];");
        w.line("return false;");
        w.dedent();
        w.line("}");
    }
    if required {
        w.line("const cps: number[][] = [[this.pos, this.line, this.col]];");
    } else {
        w.line("const cps: number[][] = [s0];");
    }
    w.line("for (;;) {");
    w.indent();
    w.line("const b = [this.pos, this.line, this.col];");
    w.line(&format!("if (this.match_blk_{}() && this.pos > b[0]) {{", block_id));
    w.indent();
    w.line("cps.push([this.pos, this.line, this.col]);");
    w.line("} else {");
    w.indent();
    w.line("break;");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.line("for (let i = cps.length - 1; i >= 0; i--) {");
    w.indent();
    w.line("const cp = cps[i];");
    w.line("this.pos = cp[0]; this.line = cp[1]; this.col = cp[2];");
    w.line(&format!("if ({}) {{ return true; }}", cont));
    w.dedent();
    w.line("}");
    w.line("this.pos = s0[0]; this.line = s0[1]; this.col = s0[2];");
    w.line("return false;");
}

/// Build the TypeScript boolean expression that tests whether `c`
/// (the closure parameter, a single-character string) is a member of
/// `cs`.
fn ts_charset_expr(cs: &CharSetDef) -> String {
    use crate::grammar::ast::CharRange;
    let range_check = |r: &CharRange| -> String {
        if r.start == r.end {
            format!("c === {}", ts_char_lit_char(r.start))
        } else {
            format!("({} <= c && c <= {})", ts_char_lit_char(r.start), ts_char_lit_char(r.end))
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

/// Build the single-char predicate expression (over binding `c`) for
/// the operand of a `~` complement.
fn ts_char_set_pred(kind: &ElementKind) -> String {
    match kind {
        ElementKind::CharSet(cs) => ts_charset_expr(cs),
        ElementKind::StringLiteral(s) => match s.chars().next() {
            Some(c) => format!("c === {}", ts_char_lit_char(c)),
            None => "false".to_string(),
        },
        ElementKind::Range(a, b) => {
            format!("({} <= c && c <= {})", ts_char_lit(a), ts_char_lit(b))
        }
        ElementKind::Dot => "true".to_string(),
        ElementKind::Not(inner) => format!("!({})", ts_char_set_pred(inner)),
        ElementKind::Group(block) => {
            let parts: Vec<String> = block
                .alternatives
                .iter()
                .map(|alt| {
                    if alt.elements.len() == 1 {
                        ts_char_set_pred(&alt.elements[0].kind)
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

/// Render a `.g4` literal's cooked content as a TS `string` literal.
fn ts_char_lit(content: &str) -> String {
    match content.chars().next() {
        Some(c) => ts_char_lit_char(c),
        None => "'\\uFFFD'".to_string(),
    }
}

/// Render a `char` as a TS single-character string literal.
fn ts_char_lit_char(c: char) -> String {
    match c {
        '\\' => "'\\\\'".to_string(),
        '\'' => "'\\''".to_string(),
        '"' => "'\"'".to_string(),
        '\n' => "'\\n'".to_string(),
        '\r' => "'\\r'".to_string(),
        '\t' => "'\\t'".to_string(),
        '\0' => "'\\x00'".to_string(),
        c if (c as u32) < 0x20 || c as u32 == 0x7f => format!("'\\x{:02x}'", c as u32),
        c if (c as u32) <= 0xFFFF => format!("'{}'", c),
        c => format!("'\\u{{{:x}}}'", c as u32),
    }
}

/// Emit `private match_implicit_<tok>()` for a literal that appears
/// in parser rules but has no lexer rule.
fn gen_implicit_matcher(w: &mut crate::codegen::CodeWriter, pg: &ProcessedGrammar, tok_name: &str, lit: &str) {
    let fn_name = lexer_matcher(pg, tok_name).expect("lexer matcher must exist for emitted rule");
    w.line(&format!("private {}(): boolean {{", fn_name));
    w.indent();
    w.line("const sp = this.pos, sl = this.line, sc = this.col;");
    w.line(&format!("if (this.lit(\"{}\")) {{ return true; }}", escape_string(lit)));
    w.line("this.pos = sp; this.line = sl; this.col = sc;");
    w.line("return false;");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit `private tryMatchMode<mode>()` implementing ANTLR's lexer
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

    w.line(&format!("private {}(): {}LexStep {{", fn_name, name));
    w.indent();
    w.line("const sp = this.pos, sl = this.line, sc = this.col;");
    w.line("let bestEnd = -1, bestIdx = -1, bl = 0, bc = 0;");
    w.blank();

    for (idx, cand) in cands.iter().enumerate() {
        let matcher = match cand {
            DispatchCand::Rule(r) => lexer_matcher(pg, &r.name).expect("lexer matcher must exist for emitted rule"),
            DispatchCand::Lit(t) => lexer_matcher(pg, t).expect("lexer matcher must exist for emitted rule"),
        };
        w.line("this.pos = sp; this.line = sl; this.col = sc;");
        w.line(&format!("if (this.{}()) {{", matcher));
        w.indent();
        w.line("if (this.pos > sp && this.pos > bestEnd) {");
        w.indent();
        w.line(&format!("bestEnd = this.pos; bestIdx = {}; bl = this.line; bc = this.col;", idx));
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
    }
    w.blank();

    w.line("if (bestIdx < 0) {");
    w.indent();
    w.line("this.pos = sp; this.line = sl; this.col = sc;");
    w.line("return { kind: 'noMatch' };");
    w.dedent();
    w.line("}");
    w.line("this.pos = bestEnd; this.line = bl; this.col = bc;");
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
                                    "this.modeStack.push(this.mode); this.mode = '{}' as {}LexerMode;",
                                    m, name
                                ));
                            }
                        }
                        "mode" => {
                            if let Some(m) = &cmd.arg {
                                w.line(&format!(
                                    "this.mode = '{}' as {}LexerMode;",
                                    m, name
                                ));
                            }
                        }
                        "popMode" => {
                            w.line(&format!(
                                "this.mode = this.modeStack.pop() ?? '{}' as {}LexerMode;",
                                DEFAULT_MODE, name
                            ));
                        }
                        _ => {}
                    }
                }
                if rule.is_skip() {
                    w.line("return { kind: 'skip' };");
                } else {
                    let kind = rule
                        .commands
                        .iter()
                        .find(|c| c.name == "type")
                        .and_then(|c| c.arg.as_deref())
                        .unwrap_or(&rule.name);
                    w.line("const text = this.input.substring(sp, bestEnd);");
                    let ch = channel_expr(pg, rule);
                    w.line(&format!(
                        "return {{ kind: 'token', token: {{ kind: {}TokenKind.{}, text, line: sl, col: sc, channel: {} }} }};",
                        name, kind, ch
                    ));
                }
            }
            DispatchCand::Lit(tok) => {
                w.line("const text = this.input.substring(sp, bestEnd);");
                w.line(&format!(
                    "return {{ kind: 'token', token: {{ kind: {}TokenKind.{}, text, line: sl, col: sc, channel: 0 }} }};",
                    name, tok
                ));
            }
        }
        w.dedent();
        w.line("}");
        w.line("break;");
    }
    w.dedent();
    w.line("}");
    w.line("return { kind: 'noMatch' };");
    w.dedent();
    w.line("}");
    w.blank();
}

