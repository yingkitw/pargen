//! Rust parser-side emitters: CST node + `to_json`, the parser struct
//! and rule/alt/block fns, depth guard, visitor/listener/walker, the
//! `parse_input` entry point, and the error enum. Split from `rust.rs`.

use crate::analysis::ProcessedGrammar;
use crate::codegen::{collect_alt_blocks, eof_aware_token, snake_case};
use crate::grammar::ast::*;

pub(super) fn gen_cst_node(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    w.line("#[derive(Debug, Clone)]");
    w.line(&format!("pub enum {}Node {{", name));
    w.indent();

    for rule in &pg.transformed_rules {
        w.line(&format!("{} {{ children: Vec<{}Node> }},", rule.name, name));
    }
    for rule in pg.grammar.parser_rules() {
        if !pg.transformed_rules.iter().any(|r| r.name == rule.name) {
            w.line(&format!("{} {{ children: Vec<{}Node> }},", rule.name, name));
        }
    }
    w.line(&format!("Token {{ kind: {}TokenKind, text: String }},", name));
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit `impl <Name>Node { pub fn to_json(&self) -> String }` plus a
/// private JSON string escaper. Rule nodes serialize as
/// `{"rule":"<name>","children":[...]}`; tokens as
/// `{"token":"<KIND>","text":"..."}` (kind via `Debug`).
pub(super) fn gen_node_to_json(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    w.line(&format!("impl {}Node {{", name));
    w.indent();
    w.line("pub fn to_json(&self) -> String {");
    w.indent();
    w.line("match self {");
    w.indent();

    let emit_rule_arm = |w: &mut crate::codegen::CodeWriter, rule_name: &str| {
        w.line(&format!("{}Node::{} {{ children }} => {{", name, rule_name));
        w.indent();
        w.line(&format!("let mut s = String::from(\"{{\\\"rule\\\":\\\"{}\\\",\\\"children\\\":[\");", rule_name));
        w.line("for (i, c) in children.iter().enumerate() {");
        w.indent();
        w.line("if i > 0 { s.push(','); }");
        w.line("s.push_str(&c.to_json());");
        w.dedent();
        w.line("}");
        w.line("s.push_str(\"]}\");");
        w.line("s");
        w.dedent();
        w.line("}");
    };

    for rule in &pg.transformed_rules {
        emit_rule_arm(w, &rule.name);
    }
    for rule in pg.grammar.parser_rules() {
        if !pg.transformed_rules.iter().any(|r| r.name == rule.name) {
            emit_rule_arm(w, &rule.name);
        }
    }

    w.line(&format!("{}Node::Token {{ kind, text }} => {{", name));
    w.indent();
    w.line(&format!(
        "format!(\"{{{{\\\"token\\\":\\\"{{:?}}\\\",\\\"text\\\":{{}}}}}}\", kind, {}_json_escape(text))",
        name.to_lowercase()
    ));
    w.dedent();
    w.line("}");

    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    // Private JSON string escaper (quotes, backslash, control chars).
    w.line(&format!("fn {}_json_escape(s: &str) -> String {{", name.to_lowercase()));
    w.indent();
    w.line("let mut out = String::with_capacity(s.len() + 2);");
    w.line("out.push('\"');");
    w.line("for c in s.chars() {");
    w.indent();
    w.line("match c {");
    w.indent();
    w.line("'\"' => out.push_str(\"\\\\\\\"\"),");
    w.line("'\\\\' => out.push_str(\"\\\\\\\\\"),");
    w.line("'\\n' => out.push_str(\"\\\\n\"),");
    w.line("'\\r' => out.push_str(\"\\\\r\"),");
    w.line("'\\t' => out.push_str(\"\\\\t\"),");
    w.line("c if (c as u32) < 0x20 => out.push_str(&format!(\"\\\\u{:04x}\", c as u32)),");
    w.line("c => out.push(c),");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.line("out.push('\"');");
    w.line("out");
    w.dedent();
    w.line("}");
    w.blank();
}

pub(super) fn gen_parser(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    w.line(&format!("pub struct {}Parser {{", name));
    w.indent();
    w.line(&format!("tokens: Vec<{}Token>,", name));
    w.line("pos: usize,");
    w.line("depth: usize,");
    w.line("depth_limit: usize,");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("impl {}Parser {{", name));
    w.indent();

    w.line("pub const DEFAULT_MAX_DEPTH: usize = 512;");
    w.blank();

    w.line(&format!("pub fn new(tokens: Vec<{}Token>) -> Self {{", name));
    w.indent();
    w.line("Self { tokens, pos: 0, depth: 0, depth_limit: Self::DEFAULT_MAX_DEPTH }");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("/// Override the maximum rule-nesting depth (default 512). Deeply");
    w.line("/// nested input fails with `ParseError::DepthLimit` instead of");
    w.line("/// overflowing the call stack.");
    w.line("pub fn set_depth_limit(&mut self, limit: usize) {");
    w.indent();
    w.line("self.depth_limit = limit;");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("pub fn parse(&mut self) -> Result<{}Node, {}ParseError> {{", name, name));
    w.indent();

    let all_parser_rules: Vec<&Rule> = pg.transformed_rules.iter().chain(
        pg.grammar.parser_rules().into_iter().filter(|r| !pg.transformed_rules.iter().any(|tr| tr.name == r.name))
    ).collect();

    if let Some(first_rule) = all_parser_rules.first() {
        w.line(&format!("self.parse_{}()", snake_case(&first_rule.name)));
    } else {
        w.line(&format!("Err({}ParseError::NoRules)", name));
    }
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("fn current(&mut self) -> &{}Token {{", name));
    w.indent();
    // Off-channel tokens (channel != 0) are invisible to the parser:
    // skip them so dispatch, matching, and lookahead only see the
    // default channel — ANTLR's LT(1) semantics.
    w.line("while self.pos + 1 < self.tokens.len() && self.tokens[self.pos].channel != 0 {");
    w.indent();
    w.line("self.pos += 1;");
    w.dedent();
    w.line("}");
    w.line("if self.pos < self.tokens.len() { &self.tokens[self.pos] } else { self.tokens.last().unwrap() }");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("fn match_token(&mut self, kind: {}TokenKind) -> Option<&{}Token> {{", name, name));
    w.indent();
    w.line("if self.current().kind == kind {");
    w.indent();
    w.line("let tok = &self.tokens[self.pos];");
    w.line("self.pos += 1;");
    w.line("Some(tok)");
    w.dedent();
    w.line("} else {");
    w.indent();
    w.line("None");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("fn expect(&mut self, kind: {}TokenKind) -> Result<&{}Token, {}ParseError> {{", name, name, name));
    w.indent();
    w.line("if let Some(_tok) = self.match_token(kind) {");
    w.indent();
    w.line("Ok(&self.tokens[self.pos - 1])");
    w.dedent();
    w.line("} else {");
    w.indent();
    w.line("let cur = self.current();");
    w.line(&format!("Err({}ParseError::UnexpectedToken(cur.kind, cur.text.clone(), cur.line, cur.col))", name));
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    // Collect every AltBlock reachable through quantifier/group elements in
    // parser rules so each gets `__blk_<id>` matcher fns — the parser-side
    // equivalent of the lexer's `match_blk_<id>` sets.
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
        gen_first_predicate(w, name, rule, pg);
    }
    w.blank();

    for rule in &all_parser_rules {
        gen_parser_rule_fn(w, name, rule, pg, pblock_ids);
    }

    gen_parser_block_fns(w, name, &pblocks, pblock_ids);

    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit `fn is_{rule}_first(&self) -> bool` predicates used to dispatch
/// alternatives whose first element is a rule reference. The token set
/// comes from the computed FIRST sets.
fn gen_first_predicate(w: &mut crate::codegen::CodeWriter, name: &str, rule: &Rule, pg: &ProcessedGrammar) {
    let fn_name = format!("is_{}_first", snake_case(&rule.name));
    w.line(&format!("fn {}(&mut self) -> bool {{", fn_name));
    w.indent();
    let empty = std::collections::HashSet::new();
    let first = pg.first_sets.get(&rule.name).unwrap_or(&empty);
    // A nullable rule can start with any token via its epsilon path — the
    // predicate must stay viable or backtracking trials would skip it.
    if first.contains("__EPSILON__") {
        w.line("true");
        w.dedent();
        w.line("}");
        return;
    }
    // "__*__" strings are FIRST-set sentinels for nullable prefixes and
    // lexer-only element kinds (e.g. "__EPSILON__", "__DOT__", "__NOT__"),
    // not real tokens — they must never appear as TokenKind patterns.
    let pats: Vec<String> = first
        .iter()
        .filter(|t| !t.starts_with("__"))
        .map(|t| format!("{}TokenKind::{}", name, eof_aware_token(t, "Eof")))
        .collect();
    if pats.is_empty() {
        w.line("false");
    } else {
        w.line(&format!("matches!(self.current().kind, {})", pats.join(" | ")));
    }
    w.dedent();
    w.line("}");
}

/// Emit `fn parse_{rule}_alt{j}` — a single-alternative attempt used by the
/// backtracking dispatcher. Each attempt builds its own `children` vec so a
/// failed attempt leaves no partial AST behind.
fn gen_parse_alt_fn(
    w: &mut crate::codegen::CodeWriter,
    name: &str,
    rule: &Rule,
    idx: usize,
    alt: &Alternative,
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    let fn_name = format!("parse_{}_alt{}", snake_case(&rule.name), idx);
    w.line(&format!("fn {}(&mut self) -> Result<{}Node, {}ParseError> {{", fn_name, name, name));
    w.indent();
    w.line(&format!("let mut children: Vec<{}Node> = Vec::new();", name));
    gen_parse_elements(w, name, &alt.elements, block_ids);
    w.line(&format!("Ok({}Node::{} {{ children }})", name, rule.name));
    w.dedent();
    w.line("}");
    w.blank();
}

/// Viability guard for one alternative in trial mode: `Some(cond)` when the
/// first element lets us cheaply reject the alternative (token kind check or
/// an `is_*_first` predicate for rule refs with known FIRST sets), `None`
/// when it must always be attempted.
fn alt_viability(w_name: &str, alt: &Alternative, pg: &ProcessedGrammar) -> Option<String> {
    let elem = alt.elements.first()?;
    match &elem.kind {
        ElementKind::TokenRef(tok) => Some(format!(
            "self.current().kind == {}TokenKind::{}",
            w_name,
            eof_aware_token(tok, "Eof")
        )),
        ElementKind::StringLiteral(lit) => {
            let tok_name = crate::analysis::first_follow::string_literal_to_token_name(lit);
            Some(format!("self.current().kind == {}TokenKind::{}", w_name, tok_name))
        }
        ElementKind::RuleRef(r) => {
            // Only gate on the FIRST-set predicate when the set exists —
            // transformed (e.g. `*Suffix`) rules have none, and a missing
            // set must mean "always viable", not "never".
            if pg.first_sets.contains_key(r) {
                Some(format!("self.is_{}_first()", snake_case(r)))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Ordered-backtracking dispatcher for rules whose alternatives can't be
/// decided by first token alone (shared first tokens or opaque starts).
/// Alternatives are tried in declaration order — ANTLR's alternative-order
/// semantics — each behind a save/restore of the token position. The error
/// from the attempt that reached the furthest position is reported, which
/// preserves deep syntax errors (e.g. `{"a":}` still reports the missing `}`).
pub(super) fn gen_parser_trial_fn(w: &mut crate::codegen::CodeWriter, name: &str, rule: &Rule, pg: &ProcessedGrammar) {
    let fn_name = format!("parse_{}__inner", snake_case(&rule.name));
    w.line(&format!("fn {}(&mut self) -> Result<{}Node, {}ParseError> {{", fn_name, name, name));
    w.indent();
    w.line("let saved = self.pos;");
    w.line(&format!("let mut best_err: Option<{}ParseError> = None;", name));
    w.line("let mut best_pos = 0usize;");
    for (j, alt) in rule.alternatives.iter().enumerate() {
        let attempt = format!("self.parse_{}_alt{}()", snake_case(&rule.name), j);
        let trial = |w: &mut crate::codegen::CodeWriter| {
            w.line(&format!("match {} {{", attempt));
            w.indent();
            w.line("Ok(n) => return Ok(n),");
            w.line("Err(e) => {");
            w.indent();
            w.line("if best_err.is_none() || self.pos > best_pos {");
            w.indent();
            w.line("best_pos = self.pos;");
            w.line("best_err = Some(e);");
            w.dedent();
            w.line("}");
            w.line("self.pos = saved;");
            w.dedent();
            w.line("}");
            w.dedent();
            w.line("}");
        };
        match alt_viability(name, alt, pg) {
            Some(cond) => {
                w.line(&format!("if {} {{", cond));
                w.indent();
                trial(w);
                w.dedent();
                w.line("}");
            }
            None => trial(w),
        }
    }
    w.line("Err(best_err.unwrap_or_else(|| {");
    w.indent();
    w.line("let cur = self.current();");
    w.line(&format!("{}ParseError::UnexpectedToken(cur.kind, cur.text.clone(), cur.line, cur.col)", name));
    w.dedent();
    w.line("}))");
    w.dedent();
    w.line("}");
    w.blank();
    gen_depth_wrapper(w, name, rule);
}

/// Emit the depth-guarding `parse_<rule>` wrapper around the
/// `parse_<rule>__inner` implementation. Every rule invocation — direct,
/// via trial dispatch, or inside a block — passes through here, so `depth`
/// tracks active rule frames and caps stack usage on nested input.
fn gen_depth_wrapper(w: &mut crate::codegen::CodeWriter, name: &str, rule: &Rule) {
    let outer = format!("parse_{}", snake_case(&rule.name));
    let inner = format!("parse_{}__inner", snake_case(&rule.name));
    w.line(&format!("fn {}(&mut self) -> Result<{}Node, {}ParseError> {{", outer, name, name));
    w.indent();
    w.line("self.depth += 1;");
    w.line("if self.depth > self.depth_limit {");
    w.indent();
    w.line("self.depth -= 1;");
    w.line(&format!("return Err({}ParseError::DepthLimit(self.depth_limit));", name));
    w.dedent();
    w.line("}");
    w.line(&format!("let r = self.{}();", inner));
    w.line("self.depth -= 1;");
    w.line("r");
    w.dedent();
    w.line("}");
    w.blank();
}

pub(super) fn gen_parser_rule_fn(
    w: &mut crate::codegen::CodeWriter,
    name: &str,
    rule: &Rule,
    pg: &ProcessedGrammar,
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    if rule.alternatives.len() > 1 && crate::codegen::needs_alt_trials(rule) {
        for (j, alt) in rule.alternatives.iter().enumerate() {
            gen_parse_alt_fn(w, name, rule, j, alt, block_ids);
        }
        gen_parser_trial_fn(w, name, rule, pg);
        return;
    }

    let fn_name = format!("parse_{}__inner", snake_case(&rule.name));
    w.line(&format!("fn {}(&mut self) -> Result<{}Node, {}ParseError> {{", fn_name, name, name));
    w.indent();
    w.line(&format!("let mut children: Vec<{}Node> = Vec::new();", name));

    if rule.alternatives.len() == 1 {
        gen_parse_elements(w, name, &rule.alternatives[0].elements, block_ids);
        w.line(&format!("Ok({}Node::{} {{ children }})", name, rule.name));
    } else {
        w.line("match self.current().kind {");
        w.indent();
        let mut has_catchall = false;
        for (i, alt) in rule.alternatives.iter().enumerate() {
            let first_elem = alt.elements.first();
            let match_kind = if let Some(elem) = first_elem {
                match &elem.kind {
                    ElementKind::TokenRef(tok) => format!("{}TokenKind::{}", name, eof_aware_token(tok, "Eof")),
                    ElementKind::StringLiteral(lit) => {
                        let tok_name = crate::analysis::first_follow::string_literal_to_token_name(lit);
                        format!("{}TokenKind::{}", name, tok_name)
                    }
                    ElementKind::RuleRef(r) => {
                        format!("_ if self.is_{}_first()", snake_case(r))
                    }
                    _ => "_".to_string(),
                }
            } else {
                "_".to_string()
            };
            // An unconditional `_ =>` arm is emitted when the alternative's
            // first element is unclassifiable (`_`) or when it is the last
            // alternative (which always becomes the catch-all, unless it is
            // a `_ if` guard).
            let is_last = i == rule.alternatives.len() - 1;
            if match_kind == "_" || (is_last && !match_kind.starts_with("_ if")) {
                has_catchall = true;
            }

            if match_kind.starts_with("_ if") {
                w.line(&format!("{} => {{", match_kind));
            } else if is_last {
                w.line("_ => {");
            } else {
                w.line(&format!("{} => {{", match_kind));
            }
            w.indent();
            gen_parse_elements(w, name, &alt.elements, block_ids);
            w.line(&format!("return Ok({}Node::{} {{ children }});", name, rule.name));
            w.dedent();
            w.line("}");
        }
        if !has_catchall {
            // Every arm was a specific kind or a guarded `_ if` — the match
            // would be non-exhaustive. Add an error arm for unmatched kinds.
            w.line("_ => {");
            w.indent();
            w.line("let cur = self.current();");
            w.line(&format!("return Err({}ParseError::UnexpectedToken(cur.kind, cur.text.clone(), cur.line, cur.col));", name));
            w.dedent();
            w.line("}");
        }
        w.dedent();
        w.line("}");
        let cur = "self.current()";
        w.line(&format!("Err({}ParseError::UnexpectedToken({}.kind, {}.text.clone(), {}.line, {}.col))", name, cur, cur, cur, cur));
    }

    w.dedent();
    w.line("}");
    w.blank();
    gen_depth_wrapper(w, name, rule);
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
                w.line(&format!("children.push({}Node::Token {{ kind: {}TokenKind::{}, text: self.expect({}TokenKind::{})?.text.clone() }});", name, name, tok, name, tok));
            }
            ElementKind::StringLiteral(lit) => {
                let tok_name = crate::analysis::first_follow::string_literal_to_token_name(lit);
                w.line(&format!("children.push({}Node::Token {{ kind: {}TokenKind::{}, text: self.expect({}TokenKind::{})?.text.clone() }});", name, name, tok_name, name, tok_name));
            }
            ElementKind::RuleRef(r) => {
                w.line(&format!("children.push(self.parse_{}()?);", snake_case(r)));
            }
            ElementKind::Optional(block) => {
                // `( ... )?` — the block matcher tries its alternatives in
                // order and restores pos on failure; result is discarded.
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line(&format!("self.__blk_{}(&mut children);", id));
            }
            ElementKind::ZeroOrMore(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line("loop {");
                w.indent();
                w.line("let s = self.pos;");
                w.line(&format!("if !self.__blk_{}(&mut children) {{ break; }}", id));
                w.line("if self.pos == s { break; }");
                w.dedent();
                w.line("}");
            }
            ElementKind::OneOrMore(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line(&format!("if !self.__blk_{}(&mut children) {{", id));
                w.indent();
                w.line("let cur = self.current();");
                w.line(&format!("return Err({}ParseError::UnexpectedToken(cur.kind, cur.text.clone(), cur.line, cur.col));", name));
                w.dedent();
                w.line("}");
                w.line("loop {");
                w.indent();
                w.line("let s = self.pos;");
                w.line(&format!("if !self.__blk_{}(&mut children) {{ break; }}", id));
                w.line("if self.pos == s { break; }");
                w.dedent();
                w.line("}");
            }
            ElementKind::Group(block) => {
                if block.alternatives.len() == 1 {
                    // Single-alternative group is just a sequence.
                    gen_parse_elements(w, name, &block.alternatives[0].elements, block_ids);
                } else {
                    // `( a | b )` — a required choice between alternatives.
                    let id = block_ids[&(block as *const AltBlock as usize)];
                    w.line(&format!("if !self.__blk_{}(&mut children) {{", id));
                    w.indent();
                    w.line("let cur = self.current();");
                    w.line(&format!("return Err({}ParseError::UnexpectedToken(cur.kind, cur.text.clone(), cur.line, cur.col));", name));
                    w.dedent();
                    w.line("}");
                }
            }
            ElementKind::Dot => {
                w.line("// wildcard - match any token");
                w.line(&format!("if self.current().kind != {}TokenKind::Eof {{", name));
                w.indent();
                w.line("let tok = self.current().clone();");
                w.line(&format!("children.push({}Node::Token {{ kind: tok.kind, text: tok.text.clone() }});", name));
                w.line("self.pos += 1;");
                w.dedent();
                w.line("}");
            }
            ElementKind::Action(_) => {}
            ElementKind::Predicate(src) => {
                w.line(&format!("if !({}) {{", src));
                w.indent();
                w.line(&format!("return Err({}ParseError::PredicateFailed({:?}.to_string()));", name, src));
                w.dedent();
                w.line("}");
            }
            ElementKind::Range(_, _) | ElementKind::CharSet(_) | ElementKind::Not(_) => {}
        }
    }
}

/// Emit `__blk_<id>` matcher fns for parser-side `( ... )` blocks. Each
/// block gets a dispatcher `fn __blk_<id>(&mut self, children) -> bool`
/// that tries its alternatives in declaration order — restoring `pos` and
/// discarding the attempt's children on failure — plus one
/// `__blk_<id>_alt<j>` fn per alternative that builds its own `children`
/// vec (same shape as rule-level `parse_*_alt*` fns, so nested blocks work
/// uniformly).
pub(super) fn gen_parser_block_fns(
    w: &mut crate::codegen::CodeWriter,
    name: &str,
    blocks: &[&AltBlock],
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    if blocks.is_empty() {
        return;
    }
    w.blank();
    // `blocks` is in pointer-collection order, which is exactly how
    // `block_ids` assigned ids — so index == id.
    for (id, block) in blocks.iter().enumerate() {
        w.line(&format!("fn __blk_{}(&mut self, children: &mut Vec<{}Node>) -> bool {{", id, name));
        w.indent();
        w.line("let saved = self.pos;");
        for (j, _) in block.alternatives.iter().enumerate() {
            w.line(&format!("if let Ok(cs) = self.__blk_{}_alt{}() {{", id, j));
            w.indent();
            w.line("children.extend(cs);");
            w.line("return true;");
            w.dedent();
            w.line("}");
            w.line("self.pos = saved;");
        }
        if block.alternatives.is_empty() {
            w.line("let _ = children;");
        }
        w.line("false");
        w.dedent();
        w.line("}");
        w.blank();

        for (j, alt) in block.alternatives.iter().enumerate() {
            w.line(&format!(
                "fn __blk_{}_alt{}(&mut self) -> Result<Vec<{}Node>, {}ParseError> {{",
                id, j, name, name
            ));
            w.indent();
            w.line(&format!("let mut children: Vec<{}Node> = Vec::new();", name));
            gen_parse_elements(w, name, &alt.elements, block_ids);
            w.line("Ok(children)");
            w.dedent();
            w.line("}");
            w.blank();
        }
    }
}

pub(super) fn gen_visitor(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    let rules: Vec<&Rule> = pg.parser_rules();
    w.line("/// AST visitor — override one method per rule you care about.");
    w.line(&format!("pub trait {}Visitor {{", name));
    w.indent();
    for rule in &rules {
        w.line(&format!(
            "fn visit_{}(&mut self, _node: &{}Node) {{}}",
            snake_case(&rule.name),
            name
        ));
    }
    w.line(&format!(
        "fn visit_token(&mut self, _node: &{}Node) {{}}",
        name
    ));
    w.dedent();
    w.line("}");
    w.blank();
}

pub(super) fn gen_listener(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    let rules: Vec<&Rule> = pg.parser_rules();
    w.line("/// AST listener — `enter_<rule>` fires before children, `exit_<rule>` after.");
    w.line(&format!("pub trait {}Listener {{", name));
    w.indent();
    for rule in &rules {
        w.line(&format!(
            "fn enter_{}(&mut self, _node: &{}Node) {{}}",
            snake_case(&rule.name),
            name
        ));
        w.line(&format!(
            "fn exit_{}(&mut self, _node: &{}Node) {{}}",
            snake_case(&rule.name),
            name
        ));
    }
    w.line(&format!(
        "fn visit_token(&mut self, _node: &{}Node) {{}}",
        name
    ));
    w.dedent();
    w.line("}");
    w.blank();
}

pub(super) fn gen_walker(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    let rules: Vec<&Rule> = pg.parser_rules();

    // Visitor walker
    w.line("/// Depth-first walk over the CST for visitors.");
    w.line(&format!(
        "pub fn walk_{}<V: {}Visitor + ?Sized>(visitor: &mut V, node: &{}Node) {{",
        snake_case(name),
        name,
        name
    ));
    w.indent();
    w.line("match node {");
    w.indent();
    for rule in &rules {
        w.line(&format!(
            "{}Node::{}{{ children, .. }} => {{",
            name,
            rule.name
        ));
        w.indent();
        w.line(&format!("visitor.visit_{}(node);", snake_case(&rule.name)));
        w.line(&format!(
            "for child in children {{ walk_{}(visitor, child); }}",
            snake_case(name)
        ));
        w.dedent();
        w.line("}");
    }
    w.line(&format!(
        "{}Node::Token {{ .. }} => {{ visitor.visit_token(node); }}",
        name
    ));
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    // Listener walker
    w.line("/// Depth-first walk over the CST for listeners (enter/exit bracket children).");
    w.line(&format!(
        "pub fn walk_{}_listen<L: {}Listener + ?Sized>(listener: &mut L, node: &{}Node) {{",
        snake_case(name),
        name,
        name
    ));
    w.indent();
    w.line("match node {");
    w.indent();
    for rule in &rules {
        w.line(&format!(
            "{}Node::{}{{ children, .. }} => {{",
            name,
            rule.name
        ));
        w.indent();
        w.line(&format!("listener.enter_{}(node);", snake_case(&rule.name)));
        w.line(&format!(
            "for child in children {{ walk_{}_listen(listener, child); }}",
            snake_case(name)
        ));
        w.line(&format!("listener.exit_{}(node);", snake_case(&rule.name)));
        w.dedent();
        w.line("}");
    }
    w.line(&format!(
        "{}Node::Token {{ .. }} => {{ listener.visit_token(node); }}",
        name
    ));
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit the one-call convenience entry point: lex `input`, then parse
/// the resulting token stream.
pub(super) fn gen_parse_input(w: &mut crate::codegen::CodeWriter, name: &str) {
    w.line("/// Parse `input` end-to-end: run the lexer, then the parser.");
    w.line(&format!("pub fn parse_input(input: &str) -> Result<{}Node, {}ParseError> {{", name, name));
    w.indent();
    w.line(&format!("let mut lexer = {}Lexer::new(input);", name));
    w.line(&format!("let tokens = lexer.tokenize().map_err({}ParseError::LexError)?;", name));
    w.line(&format!("{}Parser::new(tokens).parse()", name));
    w.dedent();
    w.line("}");
    w.blank();
}

pub(super) fn gen_error(w: &mut crate::codegen::CodeWriter, name: &str) {
    w.line("#[derive(Debug)]");
    w.line(&format!("pub enum {}LexError {{", name));
    w.indent();
    w.line("UnexpectedChar(char, usize, usize),");
    w.line("UnterminatedString(usize),");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("impl fmt::Display for {}LexError {{", name));
    w.indent();
    w.line("fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {");
    w.indent();
    w.line("match self {");
    w.indent();
    w.line(&format!("{}LexError::UnexpectedChar(c, line, col) => write!(f, \"Unexpected character '{{}}' at line {{}} col {{}}\", c, line, col),", name));
    w.line(&format!("{}LexError::UnterminatedString(line) => write!(f, \"Unterminated string at line {{}}\", line),", name));
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("impl std::error::Error for {}LexError {{}}", name));
    w.blank();

    w.line("#[derive(Debug)]");
    w.line(&format!("pub enum {}ParseError {{", name));
    w.indent();
    w.line(&format!("UnexpectedToken({}TokenKind, String, usize, usize),", name));
    w.line("NoRules,");
    w.line("DepthLimit(usize),");
    w.line("PredicateFailed(String),");
    w.line(&format!("LexError({}LexError),", name));
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("impl fmt::Display for {}ParseError {{", name));
    w.indent();
    w.line("fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {");
    w.indent();
    w.line("match self {");
    w.indent();
    w.line(&format!("{}ParseError::UnexpectedToken(kind, text, line, col) => write!(f, \"Unexpected token '{{}}' ('{{}}') at line {{}} col {{}}\", kind, text, line, col),", name));
    w.line(&format!("{}ParseError::NoRules => write!(f, \"No parser rules defined\"),", name));
    w.line(&format!("{}ParseError::DepthLimit(limit) => write!(f, \"Maximum parse depth {{}} exceeded\", limit),", name));
    w.line(&format!("{}ParseError::PredicateFailed(src) => write!(f, \"Predicate failed: {{}}\", src),", name));
    w.line(&format!("{}ParseError::LexError(e) => write!(f, \"lexer error: {{}}\", e),", name));
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("impl std::error::Error for {}ParseError {{}}", name));
    w.blank();
}
