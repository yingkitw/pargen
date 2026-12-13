//! PYTHON parser-side emitters: CST node, parser struct,
//! rule/alt/block fns, entry point, and errors. Split from `python.rs`.
use super::{DEFAULT_MAX_DEPTH};


use crate::analysis::ProcessedGrammar;
use crate::analysis::first_follow::string_literal_to_token_name;
use crate::codegen::{collect_alt_blocks, eof_aware_token, escape_string, snake_case, };
use crate::grammar::ast::*;

pub(super) fn gen_node_class(w: &mut crate::codegen::CodeWriter, name: &str, _pg: &ProcessedGrammar) {
    w.line("@dataclass");
    w.line(&format!("class {}Node:", name));
    w.indent();
    w.line("kind: str = \"\"");
    w.line(&format!("children: List[{}Node] = field(default_factory=list)", name));
    w.line("text: Optional[str] = None");
    w.line(&format!("token_kind: Optional[{}TokenKind] = None", name));
    w.dedent();
    w.blank();
}

/// Emit the one-call convenience entry point: lex `input`, then parse
/// the resulting token stream.
pub(super) fn gen_parse_input(w: &mut crate::codegen::CodeWriter, name: &str) {
    w.line("\"\"\"Parse `input` end-to-end: run the lexer, then the parser.\"\"\"");
    w.line(&format!("def parse_{}(input: str) -> {}Node:", snake_case(name), name));
    w.indent();
    w.line(&format!("tokens = {}Lexer(input).tokenize()", name));
    w.line(&format!("return {}Parser(tokens).parse()", name));
    w.dedent();
    w.blank();
}

pub(super) fn gen_parser_class(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    w.line(&format!("class {}Parser:", name));
    w.indent();

    w.line(&format!("def __init__(self, tokens: List[{}Token]):", name));
    w.indent();
    w.line("self.tokens = tokens");
    w.line("self.pos = 0");
    w.line("self.depth = 0");
    w.line(&format!("self.depth_limit = {}", DEFAULT_MAX_DEPTH));
    w.dedent();
    w.blank();

    w.line("def set_depth_limit(self, limit: int) -> None:");
    w.indent();
    w.line("self.depth_limit = limit");
    w.dedent();
    w.blank();

    w.line(&format!("def parse(self) -> {}Node:", name));
    w.indent();
    let all_parser_rules: Vec<&Rule> = pg.transformed_rules.iter().chain(
        pg.grammar.parser_rules().into_iter().filter(|r| !pg.transformed_rules.iter().any(|tr| tr.name == r.name))
    ).collect();
    if let Some(first) = all_parser_rules.first() {
        w.line("import sys");
        w.line("need = self.depth_limit * 4 + 100");
        w.line("if sys.getrecursionlimit() < need: sys.setrecursionlimit(need)");
        w.line(&format!("return self._parse_{}()", snake_case(&first.name)));
    } else {
        w.line("raise ValueError('No parser rules defined')");
    }
    w.dedent();
    w.blank();

    w.line(&format!("def _current(self) -> {}Token:", name));
    w.indent();
    w.line("while self.pos + 1 < len(self.tokens) and self.tokens[self.pos].channel != 0:");
    w.indent();
    w.line("self.pos += 1");
    w.dedent();
    w.line("if self.pos < len(self.tokens): return self.tokens[self.pos]");
    w.line("return self.tokens[-1]");
    w.dedent();
    w.blank();

    w.line(&format!("def _match(self, kind: {}TokenKind) -> Optional[{}Token]:", name, name));
    w.indent();
    w.line("if self._current().kind == kind:");
    w.indent();
    w.line("tok = self.tokens[self.pos]");
    w.line("self.pos += 1");
    w.line("return tok");
    w.dedent();
    w.line("return None");
    w.dedent();
    w.blank();

    w.line(&format!("def _expect(self, kind: {}TokenKind) -> {}Token:", name, name));
    w.indent();
    w.line("tok = self._match(kind)");
    w.line("if tok is not None: return tok");
    w.line("cur = self._current()");
    w.line("raise ValueError(f'Unexpected token {cur.kind} (\"{cur.text}\") at line {cur.line} col {cur.col}')");
    w.dedent();
    w.blank();

    // Collect every AltBlock reachable through quantifier/group elements in
    // parser rules so each gets a `_blk<N>` matcher — the parser-side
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
    // `_parse_<r>` so nesting depth is counted once per rule call.
    for rule in &all_parser_rules {
        let snake = snake_case(&rule.name);
        w.line(&format!("def _parse_{}(self) -> {}Node:", snake, name));
        w.indent();
        w.line("self.depth += 1");
        w.line("if self.depth > self.depth_limit:");
        w.indent();
        w.line("self.depth -= 1");
        w.line("raise ValueError(f'Maximum parse depth {self.depth_limit} exceeded')");
        w.dedent();
        w.line("try:");
        w.indent();
        w.line(&format!("return self._parse_{}_inner()", snake));
        w.dedent();
        w.line("finally:");
        w.indent();
        w.line("self.depth -= 1");
        w.dedent();
        w.dedent();
        w.blank();
    }

    w.dedent();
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

    let fn_name = format!("_parse_{}_inner", snake_case(&rule.name));
    w.line(&format!("def {}(self) -> {}Node:", fn_name, name));
    w.indent();
    w.line(&format!("node = {}Node(kind=\"{}\")", name, rule.name));

    if rule.alternatives.len() == 1 {
        gen_parse_elements(w, name, &rule.alternatives[0].elements, block_ids);
        w.line("return node");
    } else {
        w.line("cur = self._current()");
        w.line("if False: pass");
        for alt in &rule.alternatives {
            let first_elem = alt.elements.first();
            let condition = if let Some(elem) = first_elem {
                match &elem.kind {
                    ElementKind::TokenRef(tok) => {
                        format!("elif cur.kind == {}TokenKind.{}:", name, eof_aware_token(tok, "Eof"))
                    }
                    ElementKind::StringLiteral(lit) => {
                        let tok_name = string_literal_to_token_name(lit);
                        format!("elif cur.kind == {}TokenKind.{}:", name, tok_name)
                    }
                    _ => "else:".to_string(),
                }
            } else {
                "else:".to_string()
            };
            w.line(&condition);
            w.indent();
            gen_parse_elements(w, name, &alt.elements, block_ids);
            w.line("return node");
            w.dedent();
        }
        w.line("else:");
        w.indent();
        w.line("raise ValueError(f'Unexpected token {cur.kind} at line {cur.line}')");
        w.dedent();
    }

    w.dedent();
    w.blank();
}

/// Emit `_parse_<rule>_alt<j>` — a single-alternative attempt for the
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
    let fn_name = format!("_parse_{}_alt{}", snake_case(&rule.name), idx);
    w.line(&format!("def {}(self) -> {}Node:", fn_name, name));
    w.indent();
    w.line(&format!("node = {}Node(kind=\"{}\")", name, rule.name));
    gen_parse_elements(w, name, &alt.elements, block_ids);
    w.line("return node");
    w.dedent();
    w.blank();
}

/// Viability guard for one alternative: `Some(cond)` when the first element
/// lets us cheaply reject it (current token kind), `None` when it must
/// always be attempted.
fn alt_viability_py(name: &str, alt: &Alternative) -> Option<String> {
    let elem = alt.elements.first()?;
    match &elem.kind {
        ElementKind::TokenRef(tok) => Some(format!(
            "self._current().kind == {}TokenKind.{}",
            name,
            eof_aware_token(tok, "Eof")
        )),
        ElementKind::StringLiteral(lit) => {
            let tok_name = string_literal_to_token_name(lit);
            Some(format!("self._current().kind == {}TokenKind.{}", name, tok_name))
        }
        _ => None,
    }
}

/// Ordered-backtracking dispatcher: alternatives are tried in declaration
/// order, each behind a save/restore of `self.pos`. The error from the
/// attempt that reached the furthest position is re-raised.
fn gen_parser_trial_fn(w: &mut crate::codegen::CodeWriter, name: &str, rule: &Rule) {
    let fn_name = format!("_parse_{}_inner", snake_case(&rule.name));
    w.line(&format!("def {}(self) -> {}Node:", fn_name, name));
    w.indent();
    w.line("saved = self.pos");
    w.line("best_err = None");
    w.line("best_pos = -1");
    for (j, alt) in rule.alternatives.iter().enumerate() {
        let attempt = format!("self._parse_{}_alt{}()", snake_case(&rule.name), j);
        let emit_trial = |w: &mut crate::codegen::CodeWriter| {
            w.line("try:");
            w.indent();
            w.line(&format!("return {}", attempt));
            w.dedent();
            w.line("except ValueError as e:");
            w.indent();
            w.line("if self.pos > best_pos:");
            w.indent();
            w.line("best_pos = self.pos");
            w.line("best_err = e");
            w.dedent();
            w.line("self.pos = saved");
            w.dedent();
        };
        match alt_viability_py(name, alt) {
            Some(cond) => {
                w.line(&format!("if {}:", cond));
                w.indent();
                emit_trial(w);
                w.dedent();
            }
            None => emit_trial(w),
        }
    }
    w.line("if best_err is not None:");
    w.indent();
    w.line("raise best_err");
    w.dedent();
    w.line("cur = self._current()");
    w.line("raise ValueError(f'Unexpected token {cur.kind} at line {cur.line}')");
    w.dedent();
    w.blank();
}

/// Emit `_blk<N>` matchers for parser-side `( ... )` blocks: a dispatcher
/// `def _blk<N>(self, node) -> bool` that tries alternatives in order
/// (restoring pos on failure, splicing the winner's children into `node`),
/// plus one `_blk<N>_alt<j>` fn per alternative returning a children list.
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
        w.line(&format!("def _blk{}(self, node: {}Node) -> bool:", id, name));
        w.indent();
        w.line("saved = self.pos");
        for (j, _) in block.alternatives.iter().enumerate() {
            w.line("try:");
            w.indent();
            w.line(&format!("cs = self._blk{}_alt{}()", id, j));
            w.line("node.children.extend(cs)");
            w.line("return True");
            w.dedent();
            w.line("except ValueError:");
            w.indent();
            w.line("self.pos = saved");
            w.dedent();
        }
        if block.alternatives.is_empty() {
            w.line("_ = node");
        }
        w.line("return False");
        w.dedent();
        w.blank();

        for (j, alt) in block.alternatives.iter().enumerate() {
            w.line(&format!("def _blk{}_alt{}(self) -> List[{}Node]:", id, j, name));
            w.indent();
            w.line(&format!("node = {}Node(kind=\"blk\")", name));
            gen_parse_elements(w, name, &alt.elements, block_ids);
            w.line("return node.children");
            w.dedent();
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
                w.line(&format!("tok = self._expect({}TokenKind.{})", name, tok));
                w.line(&format!("node.children.append({}Node(kind='Token', text=tok.text, token_kind=tok.kind))", name));
            }
            ElementKind::StringLiteral(lit) => {
                let tok_name = string_literal_to_token_name(lit);
                w.line(&format!("tok = self._expect({}TokenKind.{})", name, tok_name));
                w.line(&format!("node.children.append({}Node(kind='Token', text=tok.text, token_kind=tok.kind))", name));
            }
            ElementKind::RuleRef(r) => {
                w.line(&format!("node.children.append(self._parse_{}())", snake_case(r)));
            }
            ElementKind::Optional(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line(&format!("self._blk{}(node)", id));
            }
            ElementKind::ZeroOrMore(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line("while True:");
                w.indent();
                w.line("s = self.pos");
                w.line(&format!("if not self._blk{}(node): break", id));
                w.line("if self.pos == s: break");
                w.dedent();
            }
            ElementKind::OneOrMore(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line(&format!("if not self._blk{}(node):", id));
                w.indent();
                w.line("cur = self._current()");
                w.line("raise ValueError(f'Unexpected token {cur.kind} at line {cur.line}')");
                w.dedent();
                w.line("while True:");
                w.indent();
                w.line("s = self.pos");
                w.line(&format!("if not self._blk{}(node): break", id));
                w.line("if self.pos == s: break");
                w.dedent();
            }
            ElementKind::Group(block) => {
                if block.alternatives.len() == 1 {
                    gen_parse_elements(w, name, &block.alternatives[0].elements, block_ids);
                } else {
                    let id = block_ids[&(block as *const AltBlock as usize)];
                    w.line(&format!("if not self._blk{}(node):", id));
                    w.indent();
                    w.line("cur = self._current()");
                    w.line("raise ValueError(f'Unexpected token {cur.kind} at line {cur.line}')");
                    w.dedent();
                }
            }
            ElementKind::Predicate(src) => {
                w.line(&format!(
                    "if not ({}): raise ValueError(\"Predicate failed: {}\")",
                    src,
                    escape_string(src)
                ));
            }
            _ => {}
        }
    }
}

