//! GO parser-side emitters: CST node, parser struct,
//! rule/alt/block fns, entry point, and errors. Split from `go.rs`.
use super::{DEFAULT_MAX_DEPTH};


use crate::analysis::ProcessedGrammar;
use crate::analysis::first_follow::string_literal_to_token_name;
use crate::codegen::{collect_alt_blocks, escape_string, pascal_case, };
use crate::codegen::needs_alt_trials;
use crate::grammar::ast::*;

pub(super) fn gen_node(w: &mut crate::codegen::CodeWriter, name: &str, _pg: &ProcessedGrammar) {
    w.line(&format!("type {}Node struct {{", name));
    w.indent();
    w.line("Kind     string");
    w.line(&format!("Children []*{}Node", name));
    w.line(&format!("Token    *{}Token", name));
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("func New{}Node(kind string) *{}Node {{", name, name));
    w.indent();
    w.line(&format!("return &{}Node{{Kind: kind, Children: []*{}Node{{}}}}", name, name));
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("func NewTokenNode(tok {}Token) *{}Node {{", name, name));
    w.indent();
    w.line(&format!("return &{}Node{{Kind: \"Token\", Token: &tok, Children: []*{}Node{{}}}}", name, name));
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("func (n *{}Node) AddChild(child *{}Node) {{", name, name));
    w.indent();
    w.line("n.Children = append(n.Children, child)");
    w.dedent();
    w.line("}");
    w.blank();
}

pub(super) fn gen_parser(w: &mut crate::codegen::CodeWriter, name: &str, pg: &ProcessedGrammar) {
    w.line(&format!("type {}Parser struct {{", name));
    w.indent();
    w.line(&format!("tokens []{}Token", name));
    w.line("pos    int");
    w.line("depth  int");
    w.line("depthLimit int");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("func New{}Parser(tokens []{}Token) *{}Parser {{", name, name, name));
    w.indent();
    w.line(&format!("return &{}Parser{{tokens: tokens, pos: 0, depthLimit: {}}}", name, DEFAULT_MAX_DEPTH));
    w.dedent();
    w.line("}");
    w.blank();

    w.line("// SetDepthLimit caps rule-nesting depth; deeply nested input returns an error instead of overflowing the stack.");
    w.line(&format!("func (p *{}Parser) SetDepthLimit(limit int) {{", name));
    w.indent();
    w.line("p.depthLimit = limit");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("func (p *{}Parser) Parse() (*{}Node, error) {{", name, name));
    w.indent();
    let all_parser_rules: Vec<&Rule> = pg.transformed_rules.iter().chain(
        pg.grammar.parser_rules().into_iter().filter(|r| !pg.transformed_rules.iter().any(|tr| tr.name == r.name))
    ).collect();
    if let Some(first) = all_parser_rules.first() {
        w.line(&format!("return p.parse{}()", pascal_case(&first.name)));
    } else {
        w.line("return nil, fmt.Errorf(\"no parser rules defined\")");
    }
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("func (p *{}Parser) current() {}Token {{", name, name));
    w.indent();
    // Off-channel tokens (Channel != 0) are invisible to the parser.
    w.line("for p.pos+1 < len(p.tokens) && p.tokens[p.pos].Channel != 0 {");
    w.indent();
    w.line("p.pos++");
    w.dedent();
    w.line("}");
    w.line("if p.pos < len(p.tokens) { return p.tokens[p.pos] }");
    w.line("return p.tokens[len(p.tokens)-1]");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("func (p *{}Parser) matchToken(kind {}TokenKind) ({}Token, bool) {{", name, name, name));
    w.indent();
    w.line("if p.current().Kind == kind {");
    w.indent();
    w.line("tok := p.tokens[p.pos]");
    w.line("p.pos++");
    w.line("return tok, true");
    w.dedent();
    w.line("}");
    w.line(&format!("return {}Token{{}}, false", name));
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("func (p *{}Parser) expect(kind {}TokenKind) ({}Token, error) {{", name, name, name));
    w.indent();
    w.line("if tok, ok := p.matchToken(kind); ok {");
    w.indent();
    w.line("return tok, nil");
    w.dedent();
    w.line("}");
    w.line("cur := p.current()");
    w.line(&format!("return {}Token{{}}, fmt.Errorf(\"unexpected token %v ('%s') at line %d col %d\", cur.Kind, cur.Text, cur.Line, cur.Col)", name));
    w.dedent();
    w.line("}");
    w.blank();

    // Collect every AltBlock reachable through quantifier/group elements in
    // parser rules so each gets a `blk<N>` matcher — the parser-side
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
    // `parse<R>` so nesting depth is counted once per rule call.
    for rule in &all_parser_rules {
        let pascal = pascal_case(&rule.name);
        w.line(&format!("func (p *{}Parser) parse{}() (*{}Node, error) {{", name, pascal, name));
        w.indent();
        w.line("p.depth++");
        w.line("if p.depth > p.depthLimit { p.depth--; return nil, fmt.Errorf(\"maximum parse depth %d exceeded\", p.depthLimit) }");
        w.line("defer func() { p.depth-- }()");
        w.line(&format!("return p.parse{}Inner()", pascal));
        w.dedent();
        w.line("}");
        w.blank();
    }
}

fn gen_parser_rule_fn(
    w: &mut crate::codegen::CodeWriter,
    name: &str,
    rule: &Rule,
    block_ids: &std::collections::HashMap<usize, usize>,
) {
    if rule.alternatives.len() > 1 && needs_alt_trials(rule) {
        for (j, alt) in rule.alternatives.iter().enumerate() {
            gen_parse_alt_fn(w, name, rule, j, alt, block_ids);
        }
        gen_parser_trial_fn(w, name, rule);
        return;
    }

    let fn_name = format!("parse{}Inner", pascal_case(&rule.name));
    w.line(&format!("func (p *{}Parser) {}() (*{}Node, error) {{", name, fn_name, name));
    w.indent();
    w.line(&format!("node := New{}Node(\"{}\")", name, rule.name));

    if rule.alternatives.len() == 1 {
        gen_parse_elements(w, name, &rule.alternatives[0].elements, block_ids);
        w.line("return node, nil");
    } else {
        w.line("switch p.current().Kind {");
        w.indent();
        for alt in &rule.alternatives {
            let first_elem = alt.elements.first();
            let match_arm = if let Some(elem) = first_elem {
                match &elem.kind {
                    ElementKind::TokenRef(tok) => {
                        if tok == "EOF" { format!("case {}TokenEOF:", name) } else { format!("case Token{}:", tok) }
                    }
                    ElementKind::StringLiteral(lit) => {
                        let tok_name = string_literal_to_token_name(lit);
                        format!("case Token{}:", tok_name)
                    }
                    _ => "default:".to_string(),
                }
            } else {
                "default:".to_string()
            };

            w.line(&match_arm);
            w.indent();
            gen_parse_elements(w, name, &alt.elements, block_ids);
            w.line("return node, nil");
            w.dedent();
        }
        if !rule.alternatives.iter().any(|a| a.elements.is_empty()) {
            w.line("default:");
            w.indent();
            w.line("cur := p.current()");
            w.line("return nil, fmt.Errorf(\"unexpected token %v at line %d\", cur.Kind, cur.Line)");
            w.dedent();
        }
        w.dedent();
        w.line("}");
    }

    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit `parse<Rulename>Alt<j>` — a single-alternative attempt for the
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
    let fn_name = format!("parse{}Alt{}", pascal_case(&rule.name), idx);
    w.line(&format!("func (p *{}Parser) {}() (*{}Node, error) {{", name, fn_name, name));
    w.indent();
    w.line(&format!("node := New{}Node(\"{}\")", name, rule.name));
    gen_parse_elements(w, name, &alt.elements, block_ids);
    w.line("return node, nil");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Viability guard for one alternative: `Some(cond)` when the first element
/// lets us cheaply reject it (current token kind), `None` when it must
/// always be attempted (rule refs, blocks, empty alternatives).
fn alt_viability_go(name: &str, alt: &Alternative) -> Option<String> {
    let elem = alt.elements.first()?;
    match &elem.kind {
        ElementKind::TokenRef(tok) => {
            let kind = if tok == "EOF" {
                format!("{}TokenEOF", name)
            } else {
                format!("Token{}", tok)
            };
            Some(format!("p.current().Kind == {}", kind))
        }
        ElementKind::StringLiteral(lit) => {
            let tok_name = string_literal_to_token_name(lit);
            Some(format!("p.current().Kind == Token{}", tok_name))
        }
        _ => None,
    }
}

/// Ordered-backtracking dispatcher: alternatives are tried in declaration
/// order, each behind a save/restore of `p.pos`. The error from the attempt
/// that reached the furthest position is reported.
fn gen_parser_trial_fn(w: &mut crate::codegen::CodeWriter, name: &str, rule: &Rule) {
    let fn_name = format!("parse{}Inner", pascal_case(&rule.name));
    w.line(&format!("func (p *{}Parser) {}() (*{}Node, error) {{", name, fn_name, name));
    w.indent();
    w.line("saved := p.pos");
    w.line("var bestErr error");
    w.line("bestPos := -1");
    for (j, alt) in rule.alternatives.iter().enumerate() {
        let attempt = format!("p.parse{}Alt{}()", pascal_case(&rule.name), j);
        let emit_trial = |w: &mut crate::codegen::CodeWriter| {
            w.line(&format!("if n, err := {}; err == nil {{", attempt));
            w.indent();
            w.line("return n, nil");
            w.dedent();
            w.line("} else {");
            w.indent();
            w.line("if p.pos > bestPos { bestPos = p.pos; bestErr = err }");
            w.line("p.pos = saved");
            w.dedent();
            w.line("}");
        };
        match alt_viability_go(name, alt) {
            Some(cond) => {
                w.line(&format!("if {} {{", cond));
                w.indent();
                emit_trial(w);
                w.dedent();
                w.line("}");
            }
            None => emit_trial(w),
        }
    }
    w.line("if bestErr != nil { return nil, bestErr }");
    w.line("cur := p.current()");
    w.line("return nil, fmt.Errorf(\"unexpected token %v at line %d\", cur.Kind, cur.Line)");
    w.dedent();
    w.line("}");
    w.blank();
}

/// Emit `blk<N>` matchers for parser-side `( ... )` blocks: a dispatcher
/// `func (p *P) blk<N>(node *XNode) bool` that tries alternatives in order
/// (restoring pos on failure, splicing the winner's children into `node`),
/// plus one `blk<N>Alt<j>` fn per alternative that builds a fragment node.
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
        w.line(&format!("func (p *{}Parser) blk{}(node *{}Node) bool {{", name, id, name));
        w.indent();
        w.line("saved := p.pos");
        for (j, _) in block.alternatives.iter().enumerate() {
            w.line(&format!("if frag, err := p.blk{}Alt{}(); err == nil {{", id, j));
            w.indent();
            w.line("node.Children = append(node.Children, frag.Children...)");
            w.line("return true");
            w.dedent();
            w.line("}");
            w.line("p.pos = saved");
        }
        if block.alternatives.is_empty() {
            w.line("_ = node");
        }
        w.line("return false");
        w.dedent();
        w.line("}");
        w.blank();

        for (j, alt) in block.alternatives.iter().enumerate() {
            w.line(&format!("func (p *{}Parser) blk{}Alt{}() (*{}Node, error) {{", name, id, j, name));
            w.indent();
            w.line(&format!("node := New{}Node(\"blk\")", name));
            gen_parse_elements(w, name, &alt.elements, block_ids);
            w.line("return node, nil");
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
    for elem in elements {
        match &elem.kind {
            ElementKind::TokenRef(tok) => {
                let kind = if tok == "EOF" { format!("{}TokenEOF", name) } else { format!("Token{}", tok) };
                w.line(&format!("if tok, err := p.expect({}); err != nil {{ return nil, err }} else {{ node.AddChild(NewTokenNode(tok)) }}", kind));
            }
            ElementKind::StringLiteral(lit) => {
                let tok_name = string_literal_to_token_name(lit);
                w.line(&format!("if tok, err := p.expect(Token{}); err != nil {{ return nil, err }} else {{ node.AddChild(NewTokenNode(tok)) }}", tok_name));
            }
            ElementKind::RuleRef(r) => {
                w.line(&format!("if child, err := p.parse{}(); err != nil {{ return nil, err }} else {{ node.AddChild(child) }}", pascal_case(r)));
            }
            ElementKind::Optional(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line(&format!("p.blk{}(node)", id));
            }
            ElementKind::ZeroOrMore(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line("for {");
                w.indent();
                w.line("s := p.pos");
                w.line(&format!("if !p.blk{}(node) {{ break }}", id));
                w.line("if p.pos == s { break }");
                w.dedent();
                w.line("}");
            }
            ElementKind::OneOrMore(block) => {
                let id = block_ids[&(block as *const AltBlock as usize)];
                w.line(&format!("if !p.blk{}(node) {{", id));
                w.indent();
                w.line("cur := p.current()");
                w.line("return nil, fmt.Errorf(\"unexpected token %v at line %d\", cur.Kind, cur.Line)");
                w.dedent();
                w.line("}");
                w.line("for {");
                w.indent();
                w.line("s := p.pos");
                w.line(&format!("if !p.blk{}(node) {{ break }}", id));
                w.line("if p.pos == s { break }");
                w.dedent();
                w.line("}");
            }
            ElementKind::Group(block) => {
                if block.alternatives.len() == 1 {
                    gen_parse_elements(w, name, &block.alternatives[0].elements, block_ids);
                } else {
                    let id = block_ids[&(block as *const AltBlock as usize)];
                    w.line(&format!("if !p.blk{}(node) {{", id));
                    w.indent();
                    w.line("cur := p.current()");
                    w.line("return nil, fmt.Errorf(\"unexpected token %v at line %d\", cur.Kind, cur.Line)");
                    w.dedent();
                    w.line("}");
                }
            }
            ElementKind::Predicate(src) => {
                w.line(&format!(
                    "if !({}) {{ return nil, fmt.Errorf(\"predicate failed: {}\") }}",
                    src,
                    escape_string(src)
                ));
            }
            _ => {}
        }
    }
}

/// Emit the one-call convenience entry point: lex `input`, then parse
/// the resulting token stream.
pub(super) fn gen_parse_input(w: &mut crate::codegen::CodeWriter, name: &str) {
    w.line(&format!("// Parse{} lexes and parses input in one call.", name));
    w.line(&format!("func Parse{}(input string) (*{}Node, error) {{", name, name));
    w.indent();
    w.line(&format!("lexer := New{}Lexer(input)", name));
    w.line("tokens, err := lexer.Tokenize()");
    w.line("if err != nil {");
    w.indent();
    w.line("return nil, err");
    w.dedent();
    w.line("}");
    w.line(&format!("return New{}Parser(tokens).Parse()", name));
    w.dedent();
    w.line("}");
    w.blank();
}

pub(super) fn gen_errors(w: &mut crate::codegen::CodeWriter, name: &str) {
    w.line(&format!("type {}LexError struct {{", name));
    w.indent();
    w.line("Msg  string");
    w.line("Line int");
    w.line("Col  int");
    w.dedent();
    w.line("}");
    w.blank();
    w.line(&format!("func (e {}LexError) Error() string {{", name));
    w.indent();
    w.line("return fmt.Sprintf(\"%s at line %d col %d\", e.Msg, e.Line, e.Col)");
    w.dedent();
    w.line("}");
    w.blank();

    w.line(&format!("type {}ParseError struct {{", name));
    w.indent();
    w.line("Msg  string");
    w.line("Line int");
    w.line("Col  int");
    w.dedent();
    w.line("}");
    w.blank();
    w.line(&format!("func (e {}ParseError) Error() string {{", name));
    w.indent();
    w.line("return fmt.Sprintf(\"%s at line %d col %d\", e.Msg, e.Line, e.Col)");
    w.dedent();
    w.line("}");
    w.blank();

    w.line("func charInRanges(c rune) bool {");
    w.indent();
    w.line("// Implement based on grammar charset ranges");
    w.line("return false");
    w.dedent();
    w.line("}");
    w.blank();
}

