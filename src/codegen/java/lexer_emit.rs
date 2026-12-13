//! JAVA lexer-side emitters: token types, the lexer,
//! altset/sequence block matchers, implicit-literal matchers, and mode
//! dispatch. Split from `java.rs` — regenerate both halves together.
use super::{DispatchCand};


use crate::analysis::ProcessedGrammar;
use crate::codegen::{channel_expr, collect_alt_blocks, escape_string, lexer_matcher, resolve_lexer_ref, };
use crate::grammar::ast::*;

pub(super) fn gen_token_enum(w: &mut crate::codegen::CodeWriter, name: &str, tokens: &[String], pg: &ProcessedGrammar) {
    w.line(&format!("public enum {}TokenKind {{", name));
    w.indent();
    for tok in tokens {
        w.line(&format!("{},", tok));
    }
    for implicit in &pg.implicit_tokens {
        if !tokens.contains(implicit) {
            w.line(&format!("{},", implicit));
        }
    }
    w.line("EOF");
    w.dedent();
    w.line("}");
    w.blank();
}

pub(super) fn gen_token_class(w: &mut crate::codegen::CodeWriter, name: &str) {
    w.line(&format!("public static class {}Token {{", name));
    w.indent();
    w.line(&format!("public final {}TokenKind kind;", name));
    w.line("public final String text;");
    w.line("public final int line;");
    w.line("public final int col;");
    w.line("/** Lexer channel: 0 = default (parser-visible), nonzero = off-channel. */");
    w.line("public final int channel;");
    w.blank();
    w.line(&format!("public {}Token({}TokenKind kind, String text, int line, int col) {{", name, name));
    w.indent();
    w.line("this(kind, text, line, col, 0);");
    w.dedent();
    w.line("}");
    w.blank();
    w.line(&format!("public {}Token({}TokenKind kind, String text, int line, int col, int channel) {{", name, name));
    w.indent();
    w.line("this.kind = kind;");
    w.line("this.text = text;");
    w.line("this.line = line;");
    w.line("this.col = col;");
    w.line("this.channel = channel;");
    w.dedent();
    w.line("}");
    w.blank();
    w.line("@Override");
    w.line("public String toString() {");
    w.indent();
    w.line("return String.format(\"%s('%s') at %d:%d\", kind, text, line, col);");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();
}

pub(super) fn gen_lexer_inner(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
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

    w.line(&format!("public static class {}Lexer {{", name));
    w.indent();
    w.line("private enum LexStep { NoMatch, Skip, Token }");
    w.line("private static final class LexResult {");
    w.indent();
    w.line("final LexStep step;");
    w.line(&format!("final {}Token token;", name));
    w.line(&format!("LexResult(LexStep step, {}Token token) {{ this.step = step; this.token = token; }}", name));
    w.dedent();
    w.line("}");
    w.line("private interface CharPred { boolean test(char c); }");
    w.line("private final String input;");
    w.line("private int pos;");
    w.line("private int line;");
    w.line("private int col;");
    w.line("private String mode = \"DEFAULT_MODE\";");
    w.line("private final List<String> modeStack = new ArrayList<>();");
    w.blank();

    w.line(&format!("public {}Lexer(String input) {{", name));
    w.indent();
    w.line("this.input = input;");
    w.line("this.pos = 0;");
    w.line("this.line = 1;");
    w.line("this.col = 1;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("public List<{}Token> tokenize() {{", name));
    w.indent();
    w.line(&format!("List<{}Token> tokens = new ArrayList<>();", name));
    w.line("while (pos < input.length()) {");
    w.indent();
    w.line("LexResult r = new LexResult(LexStep.NoMatch, null);");
    w.line("switch (mode) {");
    w.indent();
    for mode in &modes {
        w.line(&format!(
            "case \"{}\": r = tryMatchMode{}(); break;",
            mode, mode
        ));
    }
    w.dedent();
    w.line("}");
    w.line("if (r.step == LexStep.Token) { tokens.add(r.token); }");
    w.line("else if (r.step == LexStep.NoMatch) {");
    w.indent();
    w.line("throw new RuntimeException(String.format(\"Unexpected character '%%c' at line %%d col %%d\", input.charAt(pos), line, col));");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("tokens.add(new {}Token({}TokenKind.EOF, \"\", line, col));", name, name));
    w.line("return tokens;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("private void advance() {");
    w.indent();
    w.line("if (pos < input.length()) {");
    w.indent();
    w.line("if (input.charAt(pos) == '\\n') { line++; col = 1; }");
    w.line("else { col++; }");
    w.line("pos++;");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("private char peek(int offset) {");
    w.indent();
    w.line("int p = pos + offset;");
    w.line("return p < input.length() ? input.charAt(p) : '\\0';");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("private boolean lit(String s) {");
    w.indent();
    w.line("if (pos + s.length() > input.length()) { return false; }");
    w.line("for (int i = 0; i < s.length(); i++) {");
    w.indent();
    w.line("if (input.charAt(pos + i) != s.charAt(i)) { return false; }");
    w.dedent();
    w.line("}");
    w.line("for (int i = 0; i < s.length(); i++) { advance(); }");
    w.line("return true;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("private boolean class1(CharPred f) {");
    w.indent();
    w.line("if (pos < input.length()) {");
    w.indent();
    w.line("char c = input.charAt(pos);");
    w.line("if (f.test(c)) { advance(); return true; }");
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
    w.line("}");
    w.blank();
}

/// Emit a matcher pair for one alternative set (a lexer rule's
/// alternatives or a `( ... )` block's alternatives):
///
/// - `private boolean match_<set>()` — tries every alternative from
///   the same start position and keeps the LONGEST match (ANTLR lexer
///   semantics); ties go to the earliest alternative. Leaves
///   `pos`/`line`/`col` at the end of the match; on failure restores
///   all three and returns false.
/// - `private boolean match_<set>_alt<j>(int idx)` — recursive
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
    w.line(&format!("private boolean {}() {{", set_name));
    w.indent();
    w.line("int sp = pos, sl = line, sc = col;");
    w.line("int best = -1, bl = 0, bc = 0;");
    w.blank();
    for j in 0..alternatives.len() {
        w.line("pos = sp; line = sl; col = sc;");
        w.line(&format!("if ({}_alt{}(0)) {{", set_name, j));
        w.indent();
        w.line("if (pos > best) { best = pos; bl = line; bc = col; }");
        w.dedent();
        w.line("}");
    }
    w.blank();
    w.line("if (best < 0) { pos = sp; line = sl; col = sc; return false; }");
    w.line("pos = best; line = bl; col = bc;");
    w.line("return true;");
    w.dedent();
    w.line("}");
    w.blank();

    for (j, alt) in alternatives.iter().enumerate() {
        gen_alt_seq_fn(w, pg, set_name, j, &alt.elements, block_ids);
    }
}

/// Emit `private boolean match_<set>_alt<j>(int idx)` — an
/// `if (idx == ...)` chain over element positions. The final `idx`
/// case is the successful terminal (`true`).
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
    w.line(&format!("private boolean {}(int idx) {{", fn_name));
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
            let pred = java_charset_expr(cs);
            w.line(&format!("if (!class1(c -> {})) {{ return false; }}", pred));
            w.line(&ret_cont);
        }
        ElementKind::Range(a, b) => {
            w.line(&format!(
                "if (!class1(c -> {} <= c && c <= {})) {{ return false; }}",
                java_char_lit(a),
                java_char_lit(b)
            ));
            w.line(&ret_cont);
        }
        ElementKind::Dot => {
            w.line("if (!class1(c -> true)) { return false; }");
            w.line(&ret_cont);
        }
        ElementKind::Not(inner) => {
            let pred = java_char_set_pred(inner);
            w.line(&format!("if (!class1(c -> !({}))) {{ return false; }}", pred));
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
            w.line("int[] s0 = { pos, line, col };");
            w.line(&format!("if (match_blk_{}()) {{", id));
            w.indent();
            w.line(&format!("if ({}) {{ return true; }}", cont));
            w.line("pos = s0[0]; line = s0[1]; col = s0[2];");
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
    w.line("int[] s0 = { pos, line, col };");
    if required {
        w.line(&format!("if (!(match_blk_{}() && pos > s0[0])) {{", block_id));
        w.indent();
        w.line("pos = s0[0]; line = s0[1]; col = s0[2];");
        w.line("return false;");
        w.dedent();
        w.line("}");
    }
    w.line("List<int[]> cps = new ArrayList<>();");
    if required {
        w.line("cps.add(new int[] { pos, line, col });");
    } else {
        w.line("cps.add(s0);");
    }
    w.line("while (true) {");
    w.indent();
    w.line("int[] b = { pos, line, col };");
    w.line(&format!("if (!(match_blk_{}() && pos > b[0])) {{ break; }}", block_id));
    w.line("cps.add(new int[] { pos, line, col });");
    w.dedent();
    w.line("}");
    w.line("for (int i = cps.size() - 1; i >= 0; i--) {");
    w.indent();
    w.line("int[] cp = cps.get(i);");
    w.line("pos = cp[0]; line = cp[1]; col = cp[2];");
    w.line(&format!("if ({}) {{ return true; }}", cont));
    w.dedent();
    w.line("}");
    w.line("pos = s0[0]; line = s0[1]; col = s0[2];");
    w.line("return false;");
}

/// Build the Java boolean expression that tests whether `c` (the
/// lambda parameter) is a member of `cs`.
fn java_charset_expr(cs: &CharSetDef) -> String {
    use crate::grammar::ast::CharRange;
    let range_check = |r: &CharRange| -> String {
        if r.start == r.end {
            format!("c == {}", java_char_lit_char(r.start))
        } else {
            format!("({} <= c && c <= {})", java_char_lit_char(r.start), java_char_lit_char(r.end))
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
fn java_char_set_pred(kind: &ElementKind) -> String {
    match kind {
        ElementKind::CharSet(cs) => java_charset_expr(cs),
        ElementKind::StringLiteral(s) => match s.chars().next() {
            Some(c) => format!("c == {}", java_char_lit_char(c)),
            None => "false".to_string(),
        },
        ElementKind::Range(a, b) => {
            format!("({} <= c && c <= {})", java_char_lit(a), java_char_lit(b))
        }
        ElementKind::Dot => "true".to_string(),
        ElementKind::Not(inner) => format!("!({})", java_char_set_pred(inner)),
        ElementKind::Group(block) => {
            let parts: Vec<String> = block
                .alternatives
                .iter()
                .map(|alt| {
                    if alt.elements.len() == 1 {
                        java_char_set_pred(&alt.elements[0].kind)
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

/// Render a `.g4` literal's cooked content as a Java `char` literal.
fn java_char_lit(content: &str) -> String {
    match content.chars().next() {
        Some(c) => java_char_lit_char(c),
        None => "'\\uFFFD'".to_string(),
    }
}

/// Render a `char` as a Java `char` literal (UTF-16 code unit).
fn java_char_lit_char(c: char) -> String {
    match c {
        '\\' => "'\\\\'".to_string(),
        '\'' => "'\\''".to_string(),
        '"' => "'\"'".to_string(),
        '\n' => "'\\n'".to_string(),
        '\r' => "'\\r'".to_string(),
        '\t' => "'\\t'".to_string(),
        '\0' => "'\\0'".to_string(),
        c if (c as u32) < 0x20 || c as u32 == 0x7f => format!("'\\u{:04x}'", c as u32),
        c if c.is_ascii() => format!("'{}'", c),
        c if (c as u32) <= 0xFFFF => format!("'\\u{:04x}'", c as u32),
        // Astral chars can't fit a Java `char`; emit the high surrogate
        // (single-char predicates can't match surrogate pairs anyway).
        c => format!("'\\u{:04x}'", (c as u32).wrapping_sub(0x10000) / 0x400 + 0xD800),
    }
}

/// Emit `private boolean match_implicit_<tok>()` for a literal that
/// appears in parser rules but has no lexer rule.
fn gen_implicit_matcher(w: &mut crate::codegen::CodeWriter, pg: &ProcessedGrammar, tok_name: &str, lit: &str) {
    let fn_name = lexer_matcher(pg, tok_name).expect("lexer matcher must exist for emitted rule");
    let escaped = escape_string(lit);

    w.line(&format!("private boolean {}() {{", fn_name));
    w.indent();
    w.line("int sp = pos, sl = line, sc = col;");
    w.line(&format!("if (lit(\"{}\")) {{ return true; }}", escaped));
    w.line("pos = sp; line = sl; col = sc;");
    w.line("return false;");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit `private LexResult tryMatchMode<mode>()` implementing ANTLR's
/// lexer dispatch: every non-fragment rule in the mode (plus implicit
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

    w.line(&format!("private LexResult {}() {{", fn_name));
    w.indent();
    w.line("int sp = pos, sl = line, sc = col;");
    w.line("int bestEnd = -1, bestIdx = -1, bl = 0, bc = 0;");
    w.blank();

    for (idx, cand) in cands.iter().enumerate() {
        let matcher = match cand {
            DispatchCand::Rule(r) => format!("{}()", lexer_matcher(pg, &r.name).expect("lexer matcher must exist for emitted rule")),
            DispatchCand::Lit(t) => format!("{}()", lexer_matcher(pg, t).expect("lexer matcher must exist for emitted rule")),
        };
        w.line("pos = sp; line = sl; col = sc;");
        w.line(&format!("if ({}) {{", matcher));
        w.indent();
        w.line("if (pos > sp && pos > bestEnd) {");
        w.indent();
        w.line(&format!("bestEnd = pos; bestIdx = {}; bl = line; bc = col;", idx));
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
    }
    w.blank();

    w.line("if (bestIdx < 0) {");
    w.indent();
    w.line("pos = sp; line = sl; col = sc;");
    w.line("return new LexResult(LexStep.NoMatch, null);");
    w.dedent();
    w.line("}");
    w.line("pos = bestEnd; line = bl; col = bc;");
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
                                    "modeStack.add(mode); mode = \"{}\";",
                                    m
                                ));
                            }
                        }
                        "mode" => {
                            if let Some(m) = &cmd.arg {
                                w.line(&format!("mode = \"{}\";", m));
                            }
                        }
                        "popMode" => {
                            w.line(&format!(
                                "mode = modeStack.isEmpty() ? \"{}\" : modeStack.remove(modeStack.size() - 1);",
                                DEFAULT_MODE
                            ));
                        }
                        _ => {}
                    }
                }
                if rule.is_skip() {
                    w.line("return new LexResult(LexStep.Skip, null);");
                } else {
                    let kind = rule
                        .commands
                        .iter()
                        .find(|c| c.name == "type")
                        .and_then(|c| c.arg.as_deref())
                        .unwrap_or(&rule.name);
                    w.line("String text = input.substring(sp, bestEnd);");
                    let ch = channel_expr(pg, rule);
                    w.line(&format!(
                        "return new LexResult(LexStep.Token, new {}Token({}TokenKind.{}, text, sl, sc, {}));",
                        name, name, kind, ch
                    ));
                }
            }
            DispatchCand::Lit(tok) => {
                w.line("String text = input.substring(sp, bestEnd);");
                w.line(&format!(
                    "return new LexResult(LexStep.Token, new {}Token({}TokenKind.{}, text, sl, sc));",
                    name, name, tok
                ));
            }
        }
        w.dedent();
        w.line("}");
    }
    w.dedent();
    w.line("}");
    w.line("return new LexResult(LexStep.NoMatch, null);");
    w.dedent();
    w.line("}");
    w.blank();
}

