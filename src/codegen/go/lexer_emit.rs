//! GO lexer-side emitters: token types, the lexer,
//! altset/sequence block matchers, implicit-literal matchers, and mode
//! dispatch. Split from `go.rs` — regenerate both halves together.
use super::{DispatchCand};


use crate::analysis::ProcessedGrammar;
use crate::codegen::{channel_expr, collect_alt_blocks, escape_string, lexer_matcher, resolve_lexer_ref, };
use crate::grammar::ast::*;

pub(super) fn gen_token_type(w: &mut crate::codegen::CodeWriter, name: &str, tokens: &[String], pg: &ProcessedGrammar) {
    w.line(&format!("type {}TokenKind int", name));
    w.blank();
    w.line("const (");
    w.indent();
    w.line(&format!("{}TokenEOF {}TokenKind = iota", name, name));
    for tok in tokens {
        w.line(&format!("Token{}", tok));
    }
    for implicit in &pg.implicit_tokens {
        if !tokens.contains(implicit) {
            w.line(&format!("Token{}", implicit));
        }
    }
    w.dedent();
    w.line(")");
    w.blank();

    w.line(&format!("func (k {}TokenKind) String() string {{", name));
    w.indent();
    w.line("switch k {");
    w.indent();
    w.line(&format!("case {}TokenEOF: return \"EOF\"", name));
    for tok in tokens {
        w.line(&format!("case Token{}: return \"{}\"", tok, tok));
    }
    for implicit in &pg.implicit_tokens {
        if !tokens.contains(implicit) {
            w.line(&format!("case Token{}: return \"{}\"", implicit, implicit));
        }
    }
    w.dedent();
    w.line("}");
    w.line("return fmt.Sprintf(\"Unknown(%d)\", int(k))");
    w.dedent();
    w.line("}");
    w.blank();
}

pub(super) fn gen_token_struct(w: &mut crate::codegen::CodeWriter, name: &str) {
    w.line(&format!("type {}Token struct {{", name));
    w.indent();
    w.line(&format!("Kind {}TokenKind", name));
    w.line("Text string");
    w.line("Line int");
    w.line("Col  int");
    w.line("// Channel: 0 = default (parser-visible), nonzero = off-channel.");
    w.line("Channel int");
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

    w.line(&format!("type {}LexerMode int", name));
    w.blank();
    w.line("const (");
    w.indent();
    for mode in &modes {
        w.line(&format!("{}LexerMode{} {}LexerMode = iota", name, mode, name));
    }
    w.dedent();
    w.line(")");
    w.blank();

    w.line(&format!("type {}LexStep int", name));
    w.blank();
    w.line("const (");
    w.indent();
    w.line(&format!("{}LexStepNoMatch {}LexStep = iota", name, name));
    w.line(&format!("{}LexStepSkip", name));
    w.line(&format!("{}LexStepToken", name));
    w.dedent();
    w.line(")");
    w.blank();

    w.line(&format!("type {}Lexer struct {{", name));
    w.indent();
    w.line("input     []rune");
    w.line("pos       int");
    w.line("line      int");
    w.line("col       int");
    w.line(&format!("mode      {}LexerMode", name));
    w.line(&format!("modeStack []{}LexerMode", name));
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("func New{}Lexer(input string) *{}Lexer {{", name, name));
    w.indent();
    w.line(&format!(
        "return &{}Lexer{{input: []rune(input), pos: 0, line: 1, col: 1, mode: {}LexerMode{}, modeStack: nil}}",
        name, name, DEFAULT_MODE
    ));
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("func (l *{}Lexer) Tokenize() ([]{}Token, error) {{", name, name));
    w.indent();
    w.line(&format!("var tokens []{}Token", name));
    w.line("for l.pos < len(l.input) {");
    w.indent();
    w.line(&format!("var step {}LexStep", name));
    w.line(&format!("var tok {}Token", name));
    w.line("switch l.mode {");
    w.indent();
    for mode in &modes {
        w.line(&format!(
            "case {}LexerMode{}: step, tok = l.tryMatchMode{}()",
            name, mode, mode
        ));
    }
    w.dedent();
    w.line("}");
    w.line("switch step {");
    w.indent();
    w.line(&format!("case {}LexStepToken:", name));
    w.indent();
    w.line("tokens = append(tokens, tok)");
    w.dedent();
    w.line(&format!("case {}LexStepSkip:", name));
    w.line(&format!("case {}LexStepNoMatch:", name));
    w.indent();
    w.line("c := l.input[l.pos]");
    w.line("return nil, fmt.Errorf(\"unexpected character %c at line %d col %d\", c, l.line, l.col)");
    w.dedent();
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line(&format!("tokens = append(tokens, {}Token{{Kind: {}TokenEOF, Text: \"\", Line: l.line, Col: l.col, Channel: 0}})", name, name));
    w.line("return tokens, nil");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("func (l *{}Lexer) advance() {{", name));
    w.indent();
    w.line("if l.pos < len(l.input) {");
    w.indent();
    w.line("if l.input[l.pos] == '\\n' { l.line++; l.col = 1 } else { l.col++ }");
    w.line("l.pos++");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("func (l *{}Lexer) peek() (rune, bool) {{", name));
    w.indent();
    w.line("if l.pos < len(l.input) { return l.input[l.pos], true }");
    w.line("return 0, false");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("func (l *{}Lexer) peekAt(off int) (rune, bool) {{", name));
    w.indent();
    w.line("if l.pos+off < len(l.input) { return l.input[l.pos+off], true }");
    w.line("return 0, false");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("func (l *{}Lexer) lit(s string) bool {{", name));
    w.indent();
    w.line("rs := []rune(s)");
    w.line("if l.pos+len(rs) > len(l.input) { return false }");
    w.line("for i, c := range rs {");
    w.indent();
    w.line("if l.input[l.pos+i] != c { return false }");
    w.dedent();
    w.line("}");
    w.line("for range rs { l.advance() }");
    w.line("return true");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("func (l *{}Lexer) class1(f func(rune) bool) bool {{", name));
    w.indent();
    w.line("if c, ok := l.peek(); ok && f(c) {");
    w.indent();
    w.line("l.advance()");
    w.line("return true");
    w.dedent();
    w.line("}");
    w.line("return false");
    w.dedent();
    w.line("}");
    w.blank();

    for (i, block) in blocks.iter().enumerate() {
        gen_altset(w, pg, name, &format!("blk_{}", i), &block.alternatives, block_ids);
    }

    for rule in pg.lexer_rules() {
        let m = lexer_matcher(pg, &rule.name).expect("lexer matcher must exist for emitted rule");
        let set = m.trim_start_matches("match_").to_string();
        gen_altset(w, pg, name, &set, &rule.alternatives, block_ids);
    }

    for (tok_name, lit) in &pg.implicit_literals {
        gen_implicit_matcher(w, name, pg, tok_name, lit);
    }

    for mode in &modes {
        gen_mode_dispatch(w, name, pg, mode);
    }
}

/// Emit a matcher pair for one alternative set (a lexer rule's
/// alternatives or a `( ... )` block's alternatives):
///
/// - `func (l *XLexer) match_<set>() bool` — tries every alternative
///   from the same start position and keeps the LONGEST match (ANTLR
///   lexer semantics); ties go to the earliest alternative. Leaves
///   `pos`/`line`/`col` at the end of the match; on failure restores
///   all three and returns false.
/// - `func (l *XLexer) match_<set>_alt<j>(idx int) bool` — recursive
///   sequence matcher for alternative `j`. `idx` is the element index;
///   quantifier elements record checkpoints and backtrack into the
///   continuation (`idx + 1`) from most iterations to fewest.
fn gen_altset(
    w: &mut crate::codegen::CodeWriter,
    pg: &ProcessedGrammar,
    name: &str,
    set_name: &str,
    alternatives: &[Alternative],
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    w.line(&format!("func (l *{}Lexer) match_{}() bool {{", name, set_name));
    w.indent();
    w.line("sp, sl, sc := l.pos, l.line, l.col");
    w.line("best := -1");
    w.line("var bl, bc int");
    w.blank();
    for j in 0..alternatives.len() {
        w.line("l.pos, l.line, l.col = sp, sl, sc");
        w.line(&format!("if l.match_{}_alt{}(0) {{", set_name, j));
        w.indent();
        w.line("if l.pos > best {");
        w.indent();
        w.line("best = l.pos");
        w.line("bl = l.line");
        w.line("bc = l.col");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
    }
    w.blank();
    w.line("if best < 0 {");
    w.indent();
    w.line("l.pos, l.line, l.col = sp, sl, sc");
    w.line("return false");
    w.dedent();
    w.line("}");
    w.line("l.pos, l.line, l.col = best, bl, bc");
    w.line("return true");
    w.dedent();
    w.line("}");
    w.blank();

    for (j, alt) in alternatives.iter().enumerate() {
        gen_alt_seq_fn(w, pg, name, set_name, j, &alt.elements, block_ids);
    }
}

/// Emit `func (l *XLexer) match_<set>_alt<j>(idx int) bool` — a
/// `switch idx` dispatch over element positions. Case
/// `elements.len()` is the successful terminal (`true`).
fn gen_alt_seq_fn(
    w: &mut crate::codegen::CodeWriter,
    pg: &ProcessedGrammar,
    name: &str,
    set_name: &str,
    alt_idx: usize,
    elements: &[Element],
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    let fn_name = format!("match_{}_alt{}", set_name, alt_idx);
    let cont = format!("l.match_{}_alt{}(idx + 1)", set_name, alt_idx);
    w.line(&format!(
        "func (l *{}Lexer) {}(idx int) bool {{",
        name, fn_name
    ));
    w.indent();
    w.line("switch idx {");
    w.indent();
    for (i, elem) in elements.iter().enumerate() {
        w.line(&format!("case {}:", i));
        w.indent();
        gen_seq_element(w, pg, elem, &cont, block_ids);
        w.dedent();
    }
    w.line(&format!("case {}:", elements.len()));
    w.indent();
    w.line("return true");
    w.dedent();
    w.line("default:");
    w.indent();
    w.line("return false");
    w.dedent();
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit the body of one `case` arm: statements that either
/// `return false` on element failure or end with `return <cont>`
/// (the continuation call).
fn gen_seq_element(
    w: &mut crate::codegen::CodeWriter,
    pg: &ProcessedGrammar,
    elem: &Element,
    cont: &str,
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    let ret_cont = format!("return {}", cont);
    match &elem.kind {
        ElementKind::Action(_) => {
            w.line(&ret_cont);
        }
        ElementKind::Predicate(src) => {
            w.line(&format!("if !({}) {{ return false }}", src));
            w.line(&ret_cont);
        }
        ElementKind::StringLiteral(s) => {
            w.line(&format!("if !l.lit(\"{}\") {{ return false }}", escape_string(s)));
            w.line(&ret_cont);
        }
        ElementKind::CharSet(cs) => {
            let pred = go_charset_expr(cs);
            w.line(&format!(
                "if !l.class1(func(c rune) bool {{ return {} }}) {{ return false }}",
                pred
            ));
            w.line(&ret_cont);
        }
        ElementKind::Range(a, b) => {
            w.line(&format!(
                "if !l.class1(func(c rune) bool {{ return {} <= c && c <= {} }}) {{ return false }}",
                go_char_lit(a),
                go_char_lit(b)
            ));
            w.line(&ret_cont);
        }
        ElementKind::Dot => {
            w.line("if !l.class1(func(c rune) bool { return true }) { return false }");
            w.line(&ret_cont);
        }
        ElementKind::Not(inner) => {
            let pred = go_char_set_pred(inner);
            w.line(&format!(
                "if !l.class1(func(c rune) bool {{ return !({}) }}) {{ return false }}",
                pred
            ));
            w.line(&ret_cont);
        }
        ElementKind::RuleRef(r) | ElementKind::TokenRef(r) => {
            match resolve_lexer_ref(pg, r) {
                Some(target) => {
                    w.line(&format!("if !l.{}() {{ return false }}", target));
                    w.line(&ret_cont);
                }
                None => {
                    // Reference to a token with no lexer rule — the
                    // alternative can never match.
                    w.line("return false");
                }
            }
        }
        ElementKind::Group(block) => {
            let id = block_ids[&(block as *const AltBlock as usize)];
            w.line(&format!("if !l.match_blk_{}() {{ return false }}", id));
            w.line(&ret_cont);
        }
        ElementKind::Optional(block) => {
            let id = block_ids[&(block as *const AltBlock as usize)];
            w.line("s0p, s0l, s0c := l.pos, l.line, l.col");
            w.line(&format!("if l.match_blk_{}() {{", id));
            w.indent();
            w.line(&format!("if {} {{ return true }}", cont));
            w.line("l.pos, l.line, l.col = s0p, s0l, s0c");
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
/// iterations down to the fewest. `required` demands at least one
/// iteration (`X+`); otherwise zero is allowed (`X*`).
fn gen_quantified(
    w: &mut crate::codegen::CodeWriter,
    block_id: usize,
    cont: &str,
    required: bool,
) {
    w.line("s0p, s0l, s0c := l.pos, l.line, l.col");
    if required {
        w.line(&format!("if !(l.match_blk_{}() && l.pos > s0p) {{", block_id));
        w.indent();
        w.line("l.pos, l.line, l.col = s0p, s0l, s0c");
        w.line("return false");
        w.dedent();
        w.line("}");
    }
    if required {
        w.line("cps := [][3]int{{l.pos, l.line, l.col}}");
    } else {
        w.line("cps := [][3]int{{s0p, s0l, s0c}}");
    }
    w.line("for {");
    w.indent();
    w.line("b := [3]int{l.pos, l.line, l.col}");
    w.line(&format!(
        "if l.match_blk_{}() && l.pos > b[0] {{",
        block_id
    ));
    w.indent();
    w.line("cps = append(cps, [3]int{l.pos, l.line, l.col})");
    w.line("} else {");
    w.indent();
    w.line("break");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.line("for i := len(cps) - 1; i >= 0; i-- {");
    w.indent();
    w.line("cp := cps[i]");
    w.line("l.pos, l.line, l.col = cp[0], cp[1], cp[2]");
    w.line(&format!("if {} {{ return true }}", cont));
    w.dedent();
    w.line("}");
    w.line("l.pos, l.line, l.col = s0p, s0l, s0c");
    w.line("return false");
}

/// Build the Go boolean expression that tests whether `c` (the
/// closure parameter) is a member of `cs`.
fn go_charset_expr(cs: &CharSetDef) -> String {
    use crate::grammar::ast::CharRange;
    let range_check = |r: &CharRange| -> String {
        if r.start == r.end {
            format!("c == {}", go_char_lit_char(r.start))
        } else {
            format!(
                "({} <= c && c <= {})",
                go_char_lit_char(r.start),
                go_char_lit_char(r.end)
            )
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
fn go_char_set_pred(kind: &ElementKind) -> String {
    match kind {
        ElementKind::CharSet(cs) => go_charset_expr(cs),
        ElementKind::StringLiteral(s) => match s.chars().next() {
            Some(c) => format!("c == {}", go_char_lit_char(c)),
            None => "false".to_string(),
        },
        ElementKind::Range(a, b) => {
            format!("({} <= c && c <= {})", go_char_lit(a), go_char_lit(b))
        }
        ElementKind::Dot => "true".to_string(),
        ElementKind::Not(inner) => format!("!({})", go_char_set_pred(inner)),
        ElementKind::Group(block) => {
            let parts: Vec<String> = block
                .alternatives
                .iter()
                .map(|alt| {
                    if alt.elements.len() == 1 {
                        go_char_set_pred(&alt.elements[0].kind)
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

/// Render a `.g4` literal's cooked content as a Go `rune` literal.
fn go_char_lit(content: &str) -> String {
    match content.chars().next() {
        Some(c) => go_char_lit_char(c),
        None => "'\\uFFFD'".to_string(),
    }
}

/// Render a `char` as a Go `rune` literal, escaping control and
/// non-ASCII characters.
fn go_char_lit_char(c: char) -> String {
    match c {
        '\\' => "'\\\\'".to_string(),
        '\'' => "'\\''".to_string(),
        '\n' => "'\\n'".to_string(),
        '\r' => "'\\r'".to_string(),
        '\t' => "'\\t'".to_string(),
        '\0' => "'\\x00'".to_string(),
        c if (c as u32) < 0x20 || c as u32 == 0x7f => format!("'\\x{:02x}'", c as u32),
        c if c.is_ascii() => format!("'{}'", c),
        c if (c as u32) <= 0xFFFF => format!("'\\u{:04x}'", c as u32),
        c => format!("'\\U{:08x}'", c as u32),
    }
}

/// Emit `func (l *XLexer) match_implicit_<tok>` for a literal that
/// appears in parser rules but has no lexer rule.
fn gen_implicit_matcher(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar, tok_name: &str, lit: &str) {
    let fn_name = lexer_matcher(pg, tok_name).expect("lexer matcher must exist for emitted rule");
    w.line(&format!("func (l *{}Lexer) {}() bool {{", name, fn_name));
    w.indent();
    w.line("sp, sl, sc := l.pos, l.line, l.col");
    w.line(&format!("if l.lit(\"{}\") {{", escape_string(lit)));
    w.indent();
    w.line("return true");
    w.dedent();
    w.line("}");
    w.line("l.pos, l.line, l.col = sp, sl, sc");
    w.line("return false");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit `func (l *XLexer) tryMatchMode<mode>` implementing ANTLR's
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

    w.line(&format!(
        "func (l *{}Lexer) {}() ({}LexStep, {}Token) {{",
        name, fn_name, name, name
    ));
    w.indent();
    w.line("sp, sl, sc := l.pos, l.line, l.col");
    w.line("bestEnd := -1");
    w.line("bestIdx := -1");
    w.line("var bl, bc int");
    w.blank();

    for (idx, cand) in cands.iter().enumerate() {
        let matcher = match cand {
            DispatchCand::Rule(r) => lexer_matcher(pg, &r.name).expect("lexer matcher must exist for emitted rule"),
            DispatchCand::Lit(t) => lexer_matcher(pg, t).expect("lexer matcher must exist for emitted rule"),
        };
        w.line("l.pos, l.line, l.col = sp, sl, sc");
        w.line(&format!("if l.{}() {{", matcher));
        w.indent();
        w.line("if l.pos > sp && l.pos > bestEnd {");
        w.indent();
        w.line("bestEnd = l.pos");
        w.line(&format!("bestIdx = {}", idx));
        w.line("bl = l.line");
        w.line("bc = l.col");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
    }
    w.blank();

    w.line("if bestIdx < 0 {");
    w.indent();
    w.line("l.pos, l.line, l.col = sp, sl, sc");
    w.line(&format!(
        "return {}LexStepNoMatch, {}Token{{}}",
        name, name
    ));
    w.dedent();
    w.line("}");
    w.line("l.pos, l.line, l.col = bestEnd, bl, bc");
    w.line("switch bestIdx {");
    w.indent();
    for (idx, cand) in cands.iter().enumerate() {
        w.line(&format!("case {}:", idx));
        w.indent();
        match cand {
            DispatchCand::Rule(rule) => {
                for cmd in &rule.commands {
                    match cmd.name.as_str() {
                        "pushMode" => {
                            if let Some(m) = &cmd.arg {
                                w.line(&format!(
                                    "l.modeStack = append(l.modeStack, l.mode); l.mode = {}LexerMode{}",
                                    name, m
                                ));
                            }
                        }
                        "mode" => {
                            if let Some(m) = &cmd.arg {
                                w.line(&format!("l.mode = {}LexerMode{}", name, m));
                            }
                        }
                        "popMode" => {
                            w.line("if n := len(l.modeStack); n > 0 {");
                            w.indent();
                            w.line("l.mode = l.modeStack[n-1]");
                            w.line("l.modeStack = l.modeStack[:n-1]");
                            w.dedent();
                            w.line("} else {");
                            w.indent();
                            w.line(&format!("l.mode = {}LexerMode{}", name, DEFAULT_MODE));
                            w.dedent();
                            w.line("}");
                        }
                        _ => {}
                    }
                }
                if rule.is_skip() {
                    w.line(&format!("return {}LexStepSkip, {}Token{{}}", name, name));
                } else {
                    let kind = rule
                        .commands
                        .iter()
                        .find(|c| c.name == "type")
                        .and_then(|c| c.arg.as_deref())
                        .unwrap_or(&rule.name);
                    w.line("text := string(l.input[sp:bestEnd])");
                    let ch = channel_expr(pg, rule);
                    w.line(&format!(
                        "return {}LexStepToken, {}Token{{Kind: Token{}, Text: text, Line: sl, Col: sc, Channel: {}}}",
                        name, name, kind, ch
                    ));
                }
            }
            DispatchCand::Lit(tok) => {
                w.line("text := string(l.input[sp:bestEnd])");
                w.line(&format!(
                    "return {}LexStepToken, {}Token{{Kind: Token{}, Text: text, Line: sl, Col: sc, Channel: 0}}",
                    name, name, tok
                ));
            }
        }
        w.dedent();
    }
    w.dedent();
    w.line("}");
    w.line(&format!(
        "return {}LexStepNoMatch, {}Token{{}}",
        name, name
    ));
    w.dedent();
    w.line("}");
    w.blank();
}

