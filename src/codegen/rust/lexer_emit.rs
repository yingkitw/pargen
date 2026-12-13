//! Rust lexer-side emitters: token enum/struct, the lexer struct and its
//! matchers, altset/sequence block fns, implicit-literal matchers, and
//! mode dispatch. Split from `rust.rs` — regenerate both halves together.

use crate::analysis::ProcessedGrammar;
use crate::codegen::{collect_alt_blocks, escape_string, lexer_matcher, resolve_lexer_ref};
use crate::grammar::ast::*;

pub(super) fn gen_token_enum(w: &mut crate::codegen::CodeWriter, name: &str, tokens: &[String], pg: &ProcessedGrammar) {
    w.line("#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]");
    w.line(&format!("pub enum {}TokenKind {{", name));
    w.indent();
    for tok in tokens {
        w.line(&format!("{},", tok));
    }
    for implicit in &pg.implicit_tokens {
        if !tokens.contains(implicit) {
            w.line(&format!("{},", implicit));
        }
    }
    w.line("Eof,");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("impl fmt::Display for {}TokenKind {{", name));
    w.indent();
    w.line("fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {");
    w.indent();
    w.line("match self {");
    w.indent();
    for tok in tokens {
        w.line(&format!("{name}TokenKind::{tok} => write!(f, \"{tok}\"),"));
    }
    for implicit in &pg.implicit_tokens {
        if !tokens.contains(implicit) {
            w.line(&format!("{name}TokenKind::{implicit} => write!(f, \"{implicit}\"),"));
        }
    }
    w.line(&format!("{name}TokenKind::Eof => write!(f, \"EOF\"),"));
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();
}

pub(super) fn gen_token_struct(w: &mut crate::codegen::CodeWriter, name: &str) {
    w.line("#[derive(Debug, Clone)]");
    w.line(&format!("pub struct {}Token {{", name));
    w.indent();
    w.line(&format!("pub kind: {}TokenKind,", name));
    w.line("pub text: String,");
    w.line("pub line: usize,");
    w.line("pub col: usize,");
    w.line("/// Lexer channel index: 0 = default (parser-visible), nonzero = off-channel.");
    w.line("pub channel: u8,");
    w.dedent();
    w.line("}");
    w.blank();
}

pub(super) fn gen_lexer(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar, modes: &[String]) {
    // Collect every AltBlock reachable through quantifier/group elements
    // so each gets a `match_blk_<id>` matcher fn. Blocks inside `~(...)`
    // complements are inlined as char predicates and are not collected.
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

    w.line("#[derive(Debug, Clone, Copy, PartialEq, Eq)]");
    w.line(&format!("pub enum {}LexerMode {{", name));
    w.indent();
    for mode in modes {
        w.line(&format!("{},", mode));
    }
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("enum {}LexStep {{", name));
    w.indent();
    w.line("NoMatch,");
    w.line("Skip,");
    w.line(&format!("Token({}Token),", name));
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("pub struct {}Lexer {{", name));
    w.indent();
    w.line("input: Vec<char>,");
    w.line("pos: usize,");
    w.line("line: usize,");
    w.line("col: usize,");
    w.line(&format!("mode: {}LexerMode,", name));
    w.line(&format!("mode_stack: Vec<{}LexerMode>,", name));
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("impl {}Lexer {{", name));
    w.indent();
    w.line("pub fn new(input: &str) -> Self {");
    w.indent();
    w.line(&format!(
        "Self {{ input: input.chars().collect(), pos: 0, line: 1, col: 1, mode: {}LexerMode::{}, mode_stack: Vec::new() }}",
        name, DEFAULT_MODE
    ));
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("pub fn tokenize(&mut self) -> Result<Vec<{}Token>, {}LexError> {{", name, name));
    w.indent();
    w.line("let mut tokens = Vec::new();");
    w.line("while self.pos < self.input.len() {");
    w.indent();
    w.line("let step = match self.mode {");
    w.indent();
    for mode in modes {
        let mode_fn = format!("try_match_mode_{}", mode.to_ascii_lowercase());
        w.line(&format!("{}LexerMode::{} => self.{}(),", name, mode, mode_fn));
    }
    w.dedent();
    w.line("};");
    w.line("match step {");
    w.indent();
    w.line(&format!("{}LexStep::Token(t) => tokens.push(t),", name));
    w.line(&format!("{}LexStep::Skip => {{}}", name));
    w.line(&format!("{}LexStep::NoMatch => {{", name));
    w.indent();
    w.line("let c = self.input[self.pos];");
    w.line(&format!("return Err({}LexError::UnexpectedChar(c, self.line, self.col));", name));
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("tokens.push({}Token {{ kind: {}TokenKind::Eof, text: String::new(), line: self.line, col: self.col, channel: 0 }});", name, name));
    w.line("Ok(tokens)");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("fn advance(&mut self) {");
    w.indent();
    w.line("if self.pos < self.input.len() {");
    w.indent();
    w.line("if self.input[self.pos] == '\\n' { self.line += 1; self.col = 1; }");
    w.line("else { self.col += 1; }");
    w.line("self.pos += 1;");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("fn peek(&self) -> Option<char> {");
    w.indent();
    w.line("self.input.get(self.pos).copied()");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("fn peek_at(&self, offset: usize) -> Option<char> {");
    w.indent();
    w.line("self.input.get(self.pos + offset).copied()");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("fn make_token(&self, kind: {}TokenKind, text: String, start_line: usize, start_col: usize, channel: u8) -> {}Token {{", name, name));
    w.indent();
    w.line(&format!("{name}Token {{ kind, text, line: start_line, col: start_col, channel }}"));
    w.dedent();
    w.line("}");
    w.blank();

    w.line("fn lit(&mut self, s: &str) -> bool {");
    w.indent();
    w.line("for (i, c) in s.chars().enumerate() {");
    w.indent();
    w.line("if self.peek_at(i) != Some(c) { return false; }");
    w.dedent();
    w.line("}");
    w.line("for _ in s.chars() { self.advance(); }");
    w.line("true");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("fn class1(&mut self, f: impl Fn(char) -> bool) -> bool {");
    w.indent();
    w.line("match self.peek() {");
    w.indent();
    w.line("Some(c) if f(c) => { self.advance(); true }");
    w.line("_ => false,");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    for (i, block) in blocks.iter().enumerate() {
        gen_altset(w, pg, &format!("blk_{}", i), &block.alternatives, block_ids);
    }

    for rule in pg.lexer_rules() {
        let m = lexer_matcher(pg, &rule.name).expect("lexer matcher must exist for emitted rule");
        let set = m.trim_start_matches("match_").to_string();
        gen_altset(w, pg, &set, &rule.alternatives, block_ids);
    }

    for (tok_name, lit) in &pg.implicit_literals {
        gen_implicit_matcher(w, pg, tok_name, lit);
    }

    for mode in modes {
        gen_mode_dispatch(w, name, pg, mode);
    }

    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit a matcher pair for one alternative set (a lexer rule's
/// alternatives or a `( ... )` block's alternatives):
///
/// - `fn match_<set>(&mut self) -> Option<usize>` — tries every
///   alternative from the same start position and keeps the LONGEST
///   match (ANTLR lexer semantics); ties go to the earliest alternative.
///   Returns the consumed length and leaves `pos`/`line`/`col` at the
///   end of the match; on failure restores all three and returns `None`.
/// - `fn match_<set>_alt<j>(&mut self, idx: usize) -> bool` — recursive
///   sequence matcher for alternative `j`. `idx` is the element index;
///   quantifier elements record checkpoints and backtrack into the
///   continuation (`idx + 1`) from most iterations to fewest, which is
///   what lets `'"' (ESC|SAFE)* '"'` give the closing quote back to the
///   trailing literal.
fn gen_altset(
    w: &mut crate::codegen::CodeWriter,
    pg: &ProcessedGrammar,
    set_name: &str,
    alternatives: &[Alternative],
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    w.line(&format!("fn match_{}(&mut self) -> Option<usize> {{", set_name));
    w.indent();
    w.line("let sp = self.pos;");
    w.line("let sl = self.line;");
    w.line("let sc = self.col;");
    w.line("let mut best: Option<(usize, usize, usize)> = None;");
    w.blank();
    for j in 0..alternatives.len() {
        w.line("self.pos = sp; self.line = sl; self.col = sc;");
        w.line(&format!("if self.match_{}_alt{}(0) {{", set_name, j));
        w.indent();
        w.line("let e = self.pos;");
        w.line("if best.map_or(true, |b| e > b.0) {");
        w.indent();
        w.line("best = Some((e, self.line, self.col));");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
    }
    w.blank();
    w.line("match best {");
    w.indent();
    w.line("Some((p, l, c)) => { self.pos = p; self.line = l; self.col = c; Some(p - sp) }");
    w.line("None => { self.pos = sp; self.line = sl; self.col = sc; None }");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    for (j, alt) in alternatives.iter().enumerate() {
        gen_alt_seq_fn(w, pg, set_name, j, &alt.elements, block_ids);
    }
}

/// Emit `fn match_<set>_alt<j>(&mut self, idx: usize) -> bool` — a
/// `match idx` dispatch over element positions. Arm `elements.len()`
/// is the successful terminal (`true`).
fn gen_alt_seq_fn(
    w: &mut crate::codegen::CodeWriter,
    pg: &ProcessedGrammar,
    set_name: &str,
    alt_idx: usize,
    elements: &[Element],
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    let fn_name = format!("match_{}_alt{}", set_name, alt_idx);
    let cont = format!("self.match_{}_alt{}(idx + 1)", set_name, alt_idx);
    w.line(&format!("fn {}(&mut self, idx: usize) -> bool {{", fn_name));
    w.indent();
    w.line("match idx {");
    w.indent();
    for (i, elem) in elements.iter().enumerate() {
        w.line(&format!("{} => {{", i));
        w.indent();
        gen_seq_element(w, pg, elem, &cont, block_ids);
        w.dedent();
        w.line("}");
    }
    w.line(&format!("{} => true,", elements.len()));
    w.line("_ => unreachable!(),");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit the body of one `match idx` arm: statements that either
/// `return false` on element failure or fall through to `cont` (the
/// continuation call), which is emitted as the arm's tail expression.
fn gen_seq_element(
    w: &mut crate::codegen::CodeWriter,
    pg: &ProcessedGrammar,
    elem: &Element,
    cont: &str,
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    match &elem.kind {
        ElementKind::Action(_) => {
            w.line(cont);
        }
        ElementKind::Predicate(src) => {
            // Semantic predicate: evaluate the embedded expression; false
            // means this alternative is not viable.
            w.line(&format!("if !({}) {{ return false; }}", src));
            w.line(cont);
        }
        ElementKind::StringLiteral(s) => {
            w.line(&format!("if !self.lit(\"{}\") {{ return false; }}", escape_string(s)));
            w.line(cont);
        }
        ElementKind::CharSet(cs) => {
            let pred = charset_match_expr(cs);
            w.line(&format!("if !self.class1(|c| {}) {{ return false; }}", pred));
            w.line(cont);
        }
        ElementKind::Range(a, b) => {
            w.line(&format!(
                "if !self.class1(|c| ({}..={}).contains(&c)) {{ return false; }}",
                rust_char_lit(a),
                rust_char_lit(b)
            ));
            w.line(cont);
        }
        ElementKind::Dot => {
            w.line("if !self.class1(|_| true) { return false; }");
            w.line(cont);
        }
        ElementKind::Not(inner) => {
            let pred = char_set_pred(inner);
            w.line(&format!("if !self.class1(|c| !({})) {{ return false; }}", pred));
            w.line(cont);
        }
        ElementKind::RuleRef(r) | ElementKind::TokenRef(r) => {
            match resolve_lexer_ref(pg, r) {
                Some(target) => {
                    w.line(&format!("if self.{}().is_none() {{ return false; }}", target));
                    w.line(cont);
                }
                None => {
                    // Reference to a token with no lexer rule — the
                    // alternative can never match.
                    w.line("false");
                }
            }
        }
        ElementKind::Group(block) => {
            let id = block_ids[&(block as *const AltBlock as usize)];
            w.line(&format!("if self.match_blk_{}().is_none() {{ return false; }}", id));
            w.line(cont);
        }
        ElementKind::Optional(block) => {
            let id = block_ids[&(block as *const AltBlock as usize)];
            w.line("let s0 = (self.pos, self.line, self.col);");
            w.line(&format!("if self.match_blk_{}().is_some() {{", id));
            w.indent();
            w.line(&format!("if {} {{ return true; }}", cont));
            w.line("self.pos = s0.0; self.line = s0.1; self.col = s0.2;");
            w.dedent();
            w.line("}");
            w.line(cont);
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
fn gen_quantified(w: &mut crate::codegen::CodeWriter, block_id: usize, cont: &str, required: bool) {
    w.line("let s0 = (self.pos, self.line, self.col);");
    if required {
        w.line("let b0 = (self.pos, self.line, self.col);");
        w.line(&format!("match self.match_blk_{}() {{", block_id));
        w.line("Some(_) if self.pos > b0.0 => {}");
        w.line("_ => {");
        w.indent();
        w.line("self.pos = s0.0; self.line = s0.1; self.col = s0.2;");
        w.line("return false;");
        w.dedent();
        w.line("}");
        w.line("}");
    }
    if required {
        w.line("let mut cps: Vec<(usize, usize, usize)> = vec![(self.pos, self.line, self.col)];");
    } else {
        w.line("let mut cps: Vec<(usize, usize, usize)> = vec![s0];");
    }
    w.line("loop {");
    w.indent();
    w.line("let b = (self.pos, self.line, self.col);");
    w.line(&format!("match self.match_blk_{}() {{", block_id));
    w.line("Some(_) if self.pos > b.0 => cps.push((self.pos, self.line, self.col)),");
    w.line("_ => break,");
    w.line("}");
    w.dedent();
    w.line("}");
    w.line("while let Some(cp) = cps.pop() {");
    w.indent();
    w.line("self.pos = cp.0; self.line = cp.1; self.col = cp.2;");
    w.line(&format!("if {} {{ return true; }}", cont));
    w.dedent();
    w.line("}");
    w.line("self.pos = s0.0; self.line = s0.1; self.col = s0.2;");
    w.line("false");
}

/// Build the single-char predicate expression (over binding `c`) for
/// the operand of a `~` complement. Multi-element groups degrade to
/// `false` per alternative — ANTLR only allows set operands here anyway.
fn char_set_pred(kind: &ElementKind) -> String {
    match kind {
        ElementKind::CharSet(cs) => charset_match_expr(cs),
        ElementKind::StringLiteral(s) => match s.chars().next() {
            Some(c) => format!("c == {}", rust_char_lit_char(c)),
            None => "false".to_string(),
        },
        ElementKind::Range(a, b) => {
            format!("({}..={}).contains(&c)", rust_char_lit(a), rust_char_lit(b))
        }
        ElementKind::Dot => "true".to_string(),
        ElementKind::Not(inner) => format!("!({})", char_set_pred(inner)),
        ElementKind::Group(block) => {
            let parts: Vec<String> = block
                .alternatives
                .iter()
                .map(|alt| {
                    if alt.elements.len() == 1 {
                        char_set_pred(&alt.elements[0].kind)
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

/// Render a `.g4` literal's cooked content (a `String` holding the
/// actual character(s)) as a Rust `char` literal for range endpoints.
fn rust_char_lit(content: &str) -> String {
    match content.chars().next() {
        Some(c) => rust_char_lit_char(c),
        None => "'\\u{FFFD}'".to_string(),
    }
}

/// Render a `char` as a Rust `char` literal, escaping control and
/// non-ASCII characters.
fn rust_char_lit_char(c: char) -> String {
    match c {
        '\\' => "'\\\\'".to_string(),
        '\'' => "'\\''".to_string(),
        '\n' => "'\\n'".to_string(),
        '\r' => "'\\r'".to_string(),
        '\t' => "'\\t'".to_string(),
        '\0' => "'\\0'".to_string(),
        c if (c as u32) < 0x20 => format!("'\\u{{{:02X}}}'", c as u32),
        c if (c as u32) > 0x7E => format!("'\\u{{{:X}}}'", c as u32),
        c => format!("'{}'", c),
    }
}

/// Emit `fn match_implicit_<tok>` for a literal that appears in parser
/// rules but has no lexer rule. These compete in the default-mode
/// dispatch after all explicit rules (ANTLR gives implicit tokens the
/// lowest lexer priority).
fn gen_implicit_matcher(w: &mut crate::codegen::CodeWriter, pg: &ProcessedGrammar, tok_name: &str, lit: &str) {
    let fn_name = lexer_matcher(pg, tok_name).expect("lexer matcher must exist for emitted rule");
    w.line(&format!("fn {}(&mut self) -> Option<usize> {{", fn_name));
    w.indent();
    w.line("let sp = self.pos;");
    w.line("let sl = self.line;");
    w.line("let sc = self.col;");
    w.line(&format!("if self.lit(\"{}\") {{", escape_string(lit)));
    w.indent();
    w.line("Some(self.pos - sp)");
    w.dedent();
    w.line("} else {");
    w.indent();
    w.line("self.pos = sp; self.line = sl; self.col = sc;");
    w.line("None");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();
}

/// What a mode-dispatch candidate resolves to when it wins.
enum DispatchCand<'a> {
    /// An explicit lexer rule — winner arm applies its `->` commands.
    Rule(&'a Rule),
    /// An implicit literal token (default mode only).
    Lit(&'a str),
}

/// Emit `fn try_match_mode_<mode>` implementing ANTLR's lexer dispatch:
/// every non-fragment rule in the mode (plus implicit literals in the
/// default mode) is trial-matched from the same position; the LONGEST
/// match wins, ties break by rule order. The winner's `->` commands
/// (`skip`, `type(X)`, `mode(X)`, `pushMode(X)`, `popMode`) are applied
/// before returning the step.
fn gen_mode_dispatch(
    w: &mut crate::codegen::CodeWriter,
    name: &str,
    pg: &ProcessedGrammar,
    mode: &str,
) {
    let mode_opt = if mode == DEFAULT_MODE { None } else { Some(mode) };
    let fn_name = format!("try_match_mode_{}", mode.to_ascii_lowercase());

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

    w.line(&format!("fn {}(&mut self) -> {}LexStep {{", fn_name, name));
    w.indent();
    w.line("let sp = self.pos;");
    w.line("let sl = self.line;");
    w.line("let sc = self.col;");
    w.line("let mut best: Option<(usize, usize, usize, usize)> = None;");
    w.blank();

    for (idx, cand) in cands.iter().enumerate() {
        let matcher = match cand {
            DispatchCand::Rule(r) => lexer_matcher(pg, &r.name).expect("lexer matcher must exist for emitted rule"),
            DispatchCand::Lit(t) => lexer_matcher(pg, t).expect("lexer matcher must exist for emitted rule"),
        };
        w.line("self.pos = sp; self.line = sl; self.col = sc;");
        w.line(&format!("if let Some(_len) = self.{}() {{", matcher));
        w.indent();
        w.line("let e = self.pos;");
        w.line("if e > sp && best.map_or(true, |b| e > b.0) {");
        w.indent();
        w.line(&format!("best = Some((e, self.line, self.col, {}));", idx));
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
    }
    w.blank();

    w.line("match best {");
    w.indent();
    w.line(&format!(
        "None => {{ self.pos = sp; self.line = sl; self.col = sc; {}LexStep::NoMatch }}",
        name
    ));
    w.line("Some((p, l, c, i)) => {");
    w.indent();
    w.line("self.pos = p; self.line = l; self.col = c;");
    w.line("match i {");
    w.indent();
    for (idx, cand) in cands.iter().enumerate() {
        w.line(&format!("{} => {{", idx));
        w.indent();
        match cand {
            DispatchCand::Rule(rule) => {
                for cmd in &rule.commands {
                    match cmd.name.as_str() {
                        "pushMode" => {
                            if let Some(m) = &cmd.arg {
                                w.line(&format!(
                                    "self.mode_stack.push(self.mode); self.mode = {}LexerMode::{};",
                                    name, m
                                ));
                            }
                        }
                        "mode" => {
                            if let Some(m) = &cmd.arg {
                                w.line(&format!("self.mode = {}LexerMode::{};", name, m));
                            }
                        }
                        "popMode" => {
                            w.line(&format!(
                                "self.mode = self.mode_stack.pop().unwrap_or({}LexerMode::{});",
                                name, DEFAULT_MODE
                            ));
                        }
                        _ => {}
                    }
                }
                if rule.is_skip() {
                    w.line(&format!("{}LexStep::Skip", name));
                } else {
                    let kind = rule
                        .commands
                        .iter()
                        .find(|c| c.name == "type")
                        .and_then(|c| c.arg.as_deref())
                        .unwrap_or(&rule.name);
                    w.line("let text = self.input[sp..p].iter().collect::<String>();");
                    let ch = crate::codegen::channel_expr(pg, rule);
                    w.line(&format!(
                        "{}LexStep::Token(self.make_token({}TokenKind::{}, text, sl, sc, {}))",
                        name, name, kind, ch
                    ));
                }
            }
            DispatchCand::Lit(tok) => {
                w.line("let text = self.input[sp..p].iter().collect::<String>();");
                w.line(&format!(
                    "{}LexStep::Token(self.make_token({}TokenKind::{}, text, sl, sc, 0))",
                    name, name, tok
                ));
            }
        }
        w.dedent();
        w.line("}");
    }
    w.line("_ => unreachable!(),");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Build the Rust boolean expression that tests whether `c` (a local
/// `char` binding inside the generated lexer) is a member of `cs`.
/// Produces a self-contained expression — no `Self::char_in_ranges`
/// reference and no global `RANGES` constant — so it compiles as-is.
fn charset_match_expr(cs: &crate::grammar::ast::CharSetDef) -> String {
    use crate::grammar::ast::CharRange;
    use std::fmt::Write as _;

    let range_check = |r: &CharRange| -> String {
        // Same single-char range → match a single literal; this avoids
        // producing `('\a'..='\a').contains(&c)` for trivial ranges.
        if r.start == r.end {
            format!("c == {}", rust_char_lit_char(r.start))
        } else {
            format!("({}..={}).contains(&c)", rust_char_lit_char(r.start), rust_char_lit_char(r.end))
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
        // An empty charset matches nothing.
        buf.push_str("false");
    }
    if cs.negated {
        // Wrap in parens so the negation applies cleanly under `if`.
        let wrapped = format!("({})", buf);
        return format!("!{}", wrapped);
    }
    // Use a fresh String so we never mutate `buf` after the negation branch
    // above. (`_ = writeln!` pattern below avoids a redundant allocation.)
    let _ = write!(String::new(), "");
    buf
}
