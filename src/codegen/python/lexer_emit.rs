//! PYTHON lexer-side emitters: token types, the lexer,
//! altset/sequence block matchers, implicit-literal matchers, and mode
//! dispatch. Split from `python.rs` — regenerate both halves together.
use super::{DispatchCand};


use crate::analysis::ProcessedGrammar;
use crate::codegen::{channel_expr, collect_alt_blocks, escape_string, lexer_matcher, resolve_lexer_ref, };
use crate::grammar::ast::*;

pub(super) fn gen_token_enum(w: &mut crate::codegen::CodeWriter, name: &str, tokens: &[String], pg: &ProcessedGrammar) {
    w.line(&format!("class {}TokenKind(Enum):", name));
    w.indent();
    w.line("Eof = auto()");
    for tok in tokens {
        w.line(&format!("{} = auto()", tok));
    }
    for implicit in &pg.implicit_tokens {
        if !tokens.contains(implicit) {
            w.line(&format!("{} = auto()", implicit));
        }
    }
    w.dedent();
    w.blank();
}

pub(super) fn gen_token_class(w: &mut crate::codegen::CodeWriter, name: &str) {
    w.line("@dataclass");
    w.line(&format!("class {}Token:", name));
    w.indent();
    w.line(&format!("kind: {}TokenKind", name));
    w.line("text: str = \"\"");
    w.line("line: int = 0");
    w.line("col: int = 0");
    w.line("channel: int = 0  # 0 = default (parser-visible), nonzero = off-channel");
    w.dedent();
    w.blank();
}

pub(super) fn gen_lexer_class(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    // Collect every AltBlock reachable through quantifier/group elements
    // so each gets a `_match_blk_<id>` matcher fn.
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

    w.line("class _LExStep(Enum):");
    w.indent();
    w.line("NoMatch = auto()");
    w.line("Skip = auto()");
    w.line("Token = auto()");
    w.dedent();
    w.blank();

    w.line(&format!("class {}Lexer:", name));
    w.indent();

    w.line("def __init__(self, input: str):");
    w.indent();
    w.line("self.input = input");
    w.line("self.pos = 0");
    w.line("self.line = 1");
    w.line("self.col = 1");
    w.line(&format!("self.mode = '{}'", DEFAULT_MODE));
    w.line("self.mode_stack: list = []");
    w.dedent();
    w.blank();

    w.line(&format!("def tokenize(self) -> List[{}Token]:", name));
    w.indent();
    w.line(&format!("tokens: List[{}Token] = []", name));
    w.line("while self.pos < len(self.input):");
    w.indent();
    for (i, mode) in modes.iter().enumerate() {
        let kw = if i == 0 { "if" } else { "elif" };
        w.line(&format!(
            "{} self.mode == '{}': step, tok = self._try_match_mode_{}()",
            kw,
            mode,
            mode.to_ascii_lowercase()
        ));
    }
    w.line("if step == _LExStep.Token:");
    w.indent();
    w.line("tokens.append(tok)");
    w.dedent();
    w.line("elif step == _LExStep.NoMatch:");
    w.indent();
    w.line("raise ValueError(f'Unexpected character {self.input[self.pos]!r} at line {self.line} col {self.col}')");
    w.dedent();
    w.dedent();
    w.blank();

    w.line(&format!("tokens.append({}Token(kind={}TokenKind.Eof, line=self.line, col=self.col))", name, name));
    w.line("return tokens");
    w.dedent();
    w.blank();

    w.line("def _advance(self) -> None:");
    w.indent();
    w.line("if self.pos < len(self.input):");
    w.indent();
    w.line("if self.input[self.pos] == '\\n':");
    w.indent();
    w.line("self.line += 1");
    w.line("self.col = 1");
    w.dedent();
    w.line("else:");
    w.indent();
    w.line("self.col += 1");
    w.dedent();
    w.line("self.pos += 1");
    w.dedent();
    w.dedent();
    w.blank();

    w.line("def _peek(self, offset: int = 0) -> str | None:");
    w.indent();
    w.line("pos = self.pos + offset");
    w.line("if pos < len(self.input): return self.input[pos]");
    w.line("return None");
    w.dedent();
    w.blank();

    w.line("def _lit(self, s: str) -> bool:");
    w.indent();
    w.line("if self.pos + len(s) > len(self.input): return False");
    w.line("for i, c in enumerate(s):");
    w.indent();
    w.line("if self.input[self.pos + i] != c: return False");
    w.dedent();
    w.line("for _ in s: self._advance()");
    w.line("return True");
    w.dedent();
    w.blank();

    w.line("def _class1(self, f) -> bool:");
    w.indent();
    w.line("c = self._peek()");
    w.line("if c is not None and f(c):");
    w.indent();
    w.line("self._advance()");
    w.line("return True");
    w.dedent();
    w.line("return False");
    w.dedent();
    w.blank();

    for (i, block) in blocks.iter().enumerate() {
        gen_altset(w, pg, &format!("_match_blk_{}", i), &block.alternatives, block_ids);
    }

    for rule in pg.lexer_rules() {
        gen_altset(w, pg, &format!("_{}", lexer_matcher(pg, &rule.name).expect("lexer matcher must exist for emitted rule")), &rule.alternatives, block_ids);
    }

    for (tok_name, lit) in &pg.implicit_literals {
        gen_implicit_matcher(w, pg, tok_name, lit);
    }

    for mode in &modes {
        gen_mode_dispatch(w, name, pg, mode);
    }

    w.dedent();
    w.blank();
}

/// Emit a matcher pair for one alternative set (a lexer rule's
/// alternatives or a `( ... )` block's alternatives):
///
/// - `def _match_<set>(self) -> bool` — tries every alternative from
///   the same start position and keeps the LONGEST match (ANTLR lexer
///   semantics); ties go to the earliest alternative. Leaves
///   `pos`/`line`/`col` at the end of the match; on failure restores
///   all three and returns False.
/// - `def _match_<set>_alt<j>(self, idx) -> bool` — recursive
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
    w.line(&format!("def {}(self) -> bool:", set_name));
    w.indent();
    w.line("sp, sl, sc = self.pos, self.line, self.col");
    w.line("best = -1");
    w.line("bl = bc = 0");
    w.blank();
    for j in 0..alternatives.len() {
        w.line("self.pos, self.line, self.col = sp, sl, sc");
        w.line(&format!("if self.{}_alt{}(0):", set_name, j));
        w.indent();
        w.line("if self.pos > best:");
        w.indent();
        w.line("best = self.pos");
        w.line("bl = self.line");
        w.line("bc = self.col");
        w.dedent();
        w.dedent();
    }
    w.blank();
    w.line("if best < 0:");
    w.indent();
    w.line("self.pos, self.line, self.col = sp, sl, sc");
    w.line("return False");
    w.dedent();
    w.line("self.pos, self.line, self.col = best, bl, bc");
    w.line("return True");
    w.dedent();
    w.blank();

    for (j, alt) in alternatives.iter().enumerate() {
        gen_alt_seq_fn(w, pg, set_name, j, &alt.elements, block_ids);
    }
}

/// Emit `def _match_<set>_alt<j>(self, idx) -> bool` — an
/// `if idx == ...` dispatch over element positions. The final `idx`
/// case is the successful terminal (`True`).
fn gen_alt_seq_fn(
    w: &mut crate::codegen::CodeWriter,
    pg: &ProcessedGrammar,
    set_name: &str,
    alt_idx: usize,
    elements: &[Element],
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    let fn_name = format!("{}_alt{}", set_name, alt_idx);
    let cont = format!("self.{}_alt{}(idx + 1)", set_name, alt_idx);
    w.line(&format!("def {}(self, idx: int) -> bool:", fn_name));
    w.indent();
    for (i, elem) in elements.iter().enumerate() {
        w.line(&format!("if idx == {}:", i));
        w.indent();
        gen_seq_element(w, pg, elem, &cont, block_ids);
        w.dedent();
    }
    w.line(&format!("if idx == {}:", elements.len()));
    w.indent();
    w.line("return True");
    w.dedent();
    w.line("return False");
    w.dedent();
    w.blank();
}

/// Emit the body of one `if idx ==` branch: statements that either
/// `return False` on element failure or end with `return <cont>`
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
            w.line(&format!("if not ({}): return False", src));
            w.line(&ret_cont);
        }
        ElementKind::StringLiteral(s) => {
            w.line(&format!("if not self._lit(\"{}\"): return False", escape_string(s)));
            w.line(&ret_cont);
        }
        ElementKind::CharSet(cs) => {
            let pred = py_charset_expr(cs);
            w.line(&format!("if not self._class1(lambda c: {}): return False", pred));
            w.line(&ret_cont);
        }
        ElementKind::Range(a, b) => {
            w.line(&format!(
                "if not self._class1(lambda c: {} <= c <= {}): return False",
                py_char_lit(a),
                py_char_lit(b)
            ));
            w.line(&ret_cont);
        }
        ElementKind::Dot => {
            w.line("if not self._class1(lambda c: True): return False");
            w.line(&ret_cont);
        }
        ElementKind::Not(inner) => {
            let pred = py_char_set_pred(inner);
            w.line(&format!("if not self._class1(lambda c: not ({})): return False", pred));
            w.line(&ret_cont);
        }
        ElementKind::RuleRef(r) | ElementKind::TokenRef(r) => {
            match resolve_lexer_ref(pg, r) {
                Some(target) => {
                    let py_target = target.replacen("match_", "_match_", 1);
                    w.line(&format!("if not self.{}(): return False", py_target));
                    w.line(&ret_cont);
                }
                None => {
                    w.line("return False");
                }
            }
        }
        ElementKind::Group(block) => {
            let id = block_ids[&(block as *const AltBlock as usize)];
            w.line(&format!("if not self._match_blk_{}(): return False", id));
            w.line(&ret_cont);
        }
        ElementKind::Optional(block) => {
            let id = block_ids[&(block as *const AltBlock as usize)];
            w.line("s0 = (self.pos, self.line, self.col)");
            w.line(&format!("if self._match_blk_{}():", id));
            w.indent();
            w.line(&format!("if {}: return True", cont));
            w.line("self.pos, self.line, self.col = s0");
            w.dedent();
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
    w.line("s0 = (self.pos, self.line, self.col)");
    if required {
        w.line(&format!("if not (self._match_blk_{}() and self.pos > s0[0]):", block_id));
        w.indent();
        w.line("self.pos, self.line, self.col = s0");
        w.line("return False");
        w.dedent();
    }
    if required {
        w.line("cps = [(self.pos, self.line, self.col)]");
    } else {
        w.line("cps = [s0]");
    }
    w.line("while True:");
    w.indent();
    w.line("b = (self.pos, self.line, self.col)");
    w.line(&format!("if self._match_blk_{}() and self.pos > b[0]:", block_id));
    w.indent();
    w.line("cps.append((self.pos, self.line, self.col))");
    w.dedent();
    w.line("else:");
    w.indent();
    w.line("break");
    w.dedent();
    w.dedent();
    w.line("for cp in reversed(cps):");
    w.indent();
    w.line("self.pos, self.line, self.col = cp");
    w.line(&format!("if {}: return True", cont));
    w.dedent();
    w.line("self.pos, self.line, self.col = s0");
    w.line("return False");
}

/// Build the Python boolean expression that tests whether `c` (the
/// lambda parameter, a single-character string) is a member of `cs`.
fn py_charset_expr(cs: &CharSetDef) -> String {
    use crate::grammar::ast::CharRange;
    let range_check = |r: &CharRange| -> String {
        if r.start == r.end {
            format!("c == {}", py_char_lit_char(r.start))
        } else {
            format!("{} <= c <= {}", py_char_lit_char(r.start), py_char_lit_char(r.end))
        }
    };
    let mut buf = String::new();
    for (i, r) in cs.ranges.iter().enumerate() {
        if i > 0 {
            buf.push_str(" or ");
        }
        buf.push_str(&range_check(r));
    }
    if cs.ranges.is_empty() {
        buf.push_str("False");
    }
    if cs.negated {
        return format!("not ({})", buf);
    }
    buf
}

/// Build the single-char predicate expression (over binding `c`) for
/// the operand of a `~` complement.
fn py_char_set_pred(kind: &ElementKind) -> String {
    match kind {
        ElementKind::CharSet(cs) => py_charset_expr(cs),
        ElementKind::StringLiteral(s) => match s.chars().next() {
            Some(c) => format!("c == {}", py_char_lit_char(c)),
            None => "False".to_string(),
        },
        ElementKind::Range(a, b) => {
            format!("{} <= c <= {}", py_char_lit(a), py_char_lit(b))
        }
        ElementKind::Dot => "True".to_string(),
        ElementKind::Not(inner) => format!("not ({})", py_char_set_pred(inner)),
        ElementKind::Group(block) => {
            let parts: Vec<String> = block
                .alternatives
                .iter()
                .map(|alt| {
                    if alt.elements.len() == 1 {
                        py_char_set_pred(&alt.elements[0].kind)
                    } else {
                        "False".to_string()
                    }
                })
                .collect();
            format!("({})", parts.join(" or "))
        }
        _ => "False".to_string(),
    }
}

/// Render a `.g4` literal's cooked content as a Python `str` literal.
fn py_char_lit(content: &str) -> String {
    match content.chars().next() {
        Some(c) => py_char_lit_char(c),
        None => "'\\ufffd'".to_string(),
    }
}

/// Render a `char` as a Python single-character string literal.
fn py_char_lit_char(c: char) -> String {
    match c {
        '\\' => "'\\\\'".to_string(),
        '\'' => "'\\''".to_string(),
        '"' => "'\"'".to_string(),
        '\n' => "'\\n'".to_string(),
        '\r' => "'\\r'".to_string(),
        '\t' => "'\\t'".to_string(),
        '\0' => "'\\x00'".to_string(),
        c if (c as u32) < 0x20 || c as u32 == 0x7f => format!("'\\x{:02x}'", c as u32),
        c => format!("'{}'", c),
    }
}

/// Emit `def _match_implicit_<tok>(self) -> bool` for a literal that
/// appears in parser rules but has no lexer rule.
fn gen_implicit_matcher(w: &mut crate::codegen::CodeWriter, pg: &ProcessedGrammar, tok_name: &str, lit: &str) {
    let fn_name = format!("_{}", lexer_matcher(pg, tok_name).expect("lexer matcher must exist for emitted rule"));
    w.line(&format!("def {}(self) -> bool:", fn_name));
    w.indent();
    w.line("sp, sl, sc = self.pos, self.line, self.col");
    w.line(&format!("if self._lit(\"{}\"): return True", escape_string(lit)));
    w.line("self.pos, self.line, self.col = sp, sl, sc");
    w.line("return False");
    w.dedent();
    w.blank();
}

/// Emit `def _try_match_mode_<mode>(self)` implementing ANTLR's lexer
/// dispatch: every non-fragment rule in the mode (plus implicit
/// literals in the default mode) is trial-matched from the same
/// position; the LONGEST match wins, ties break by rule order. The
/// winner's `->` commands (`skip`, `type(X)`, `mode(X)`,
/// `pushMode(X)`, `popMode`) are applied before returning the step.
/// Returns `(step, token)` where `step` is a `_LExStep` member.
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
    let fn_name = format!("_try_match_mode_{}", mode.to_ascii_lowercase());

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

    w.line(&format!("def {}(self):", fn_name));
    w.indent();
    w.line("sp, sl, sc = self.pos, self.line, self.col");
    w.line("best_end = -1");
    w.line("best_idx = -1");
    w.line("bl = bc = 0");
    w.blank();

    for (idx, cand) in cands.iter().enumerate() {
        let matcher = match cand {
            DispatchCand::Rule(r) => format!("_{}", lexer_matcher(pg, &r.name).expect("lexer matcher must exist for emitted rule")),
            DispatchCand::Lit(t) => format!("_{}", lexer_matcher(pg, t).expect("lexer matcher must exist for emitted rule")),
        };
        w.line("self.pos, self.line, self.col = sp, sl, sc");
        w.line(&format!("if self.{}():", matcher));
        w.indent();
        w.line("if self.pos > sp and self.pos > best_end:");
        w.indent();
        w.line("best_end = self.pos");
        w.line(&format!("best_idx = {}", idx));
        w.line("bl = self.line");
        w.line("bc = self.col");
        w.dedent();
        w.dedent();
    }
    w.blank();

    w.line("if best_idx < 0:");
    w.indent();
    w.line("self.pos, self.line, self.col = sp, sl, sc");
    w.line("return _LExStep.NoMatch, None");
    w.dedent();
    w.line("self.pos, self.line, self.col = best_end, bl, bc");
    for (idx, cand) in cands.iter().enumerate() {
        w.line(&format!("if best_idx == {}:", idx));
        w.indent();
        match cand {
            DispatchCand::Rule(rule) => {
                for cmd in &rule.commands {
                    match cmd.name.as_str() {
                        "pushMode" => {
                            if let Some(m) = &cmd.arg {
                                w.line(&format!(
                                    "self.mode_stack.append(self.mode); self.mode = '{}'",
                                    m
                                ));
                            }
                        }
                        "mode" => {
                            if let Some(m) = &cmd.arg {
                                w.line(&format!("self.mode = '{}'", m));
                            }
                        }
                        "popMode" => {
                            w.line(&format!(
                                "self.mode = self.mode_stack.pop() if self.mode_stack else '{}'",
                                DEFAULT_MODE
                            ));
                        }
                        _ => {}
                    }
                }
                if rule.is_skip() {
                    w.line("return _LExStep.Skip, None");
                } else {
                    let kind = rule
                        .commands
                        .iter()
                        .find(|c| c.name == "type")
                        .and_then(|c| c.arg.as_deref())
                        .unwrap_or(&rule.name);
                    w.line("text = self.input[sp:best_end]");
                    let ch = channel_expr(pg, rule);
                    w.line(&format!(
                        "return _LExStep.Token, {}Token(kind={}TokenKind.{}, text=text, line=sl, col=sc, channel={})",
                        name, name, kind, ch
                    ));
                }
            }
            DispatchCand::Lit(tok) => {
                w.line("text = self.input[sp:best_end]");
                w.line(&format!(
                    "return _LExStep.Token, {}Token(kind={}TokenKind.{}, text=text, line=sl, col=sc, channel=0)",
                    name, name, tok
                ));
            }
        }
        w.dedent();
    }
    w.line("return _LExStep.NoMatch, None  # unreachable");
    w.dedent();
    w.blank();
}

