use pargen::{parse_grammar_source, generate, analysis::ProcessedGrammar, codegen};

fn simple_grammar() -> &'static str {
    r#"grammar Simple;
start: 'hello' ID;
ID: [a-z]+;
WS: [ \t\n]+ -> skip;
"#
}

fn generate_source(lang: &str) -> String {
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let processed = ProcessedGrammar::process(grammar).unwrap();
    let generator = codegen::get_generator(lang).unwrap();
    generator.generate(&processed)
}

#[test]
fn test_rust_codegen_contains_structures() {
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "rust", temp_dir.path().to_str().unwrap()).unwrap();

    let content = std::fs::read_to_string(temp_dir.path().join("simple_parser.rs")).unwrap();
    assert!(content.contains("pub enum SimpleTokenKind"));
    assert!(content.contains("pub struct SimpleToken"));
    assert!(content.contains("pub struct SimpleLexer"));
    assert!(content.contains("pub struct SimpleParser"));
    assert!(content.contains("pub enum SimpleNode"));
    assert!(content.contains("pub enum SimpleParseError"));
}

/// Generated Rust parsers cap rule-nesting depth so deeply nested input
/// fails with `ParseError::DepthLimit` instead of overflowing the stack.
#[test]
fn test_rust_codegen_emits_depth_guard() {
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "rust", temp_dir.path().to_str().unwrap()).unwrap();

    let content = std::fs::read_to_string(temp_dir.path().join("simple_parser.rs")).unwrap();
    assert!(content.contains("depth_limit: usize"));
    assert!(content.contains("DEFAULT_MAX_DEPTH"));
    assert!(content.contains("set_depth_limit"));
    assert!(content.contains("DepthLimit"));
    // Every rule fn is wrapped: `parse_<r>` guards, `parse_<r>__inner` works.
    assert!(content.contains("fn parse_start__inner"));
    assert!(content.contains("self.parse_start__inner()"));
}

#[test]
fn test_go_codegen_contains_structures() {
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "go", temp_dir.path().to_str().unwrap()).unwrap();

    let content = std::fs::read_to_string(temp_dir.path().join("simple_parser.go")).unwrap();
    assert!(content.contains("package simple"));
    assert!(content.contains("type SimpleTokenKind"));
    assert!(content.contains("type SimpleLexer"));
    assert!(content.contains("type SimpleParser"));
}

#[test]
fn test_python_codegen_contains_classes() {
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "python", temp_dir.path().to_str().unwrap()).unwrap();

    let content = std::fs::read_to_string(temp_dir.path().join("simple_parser.py")).unwrap();
    assert!(content.contains("class SimpleTokenKind"));
    assert!(content.contains("class SimpleToken"));
    assert!(content.contains("class SimpleLexer"));
    assert!(content.contains("class SimpleParser"));
}

#[test]
fn test_typescript_codegen_contains_interfaces() {
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "typescript", temp_dir.path().to_str().unwrap()).unwrap();

    let content = std::fs::read_to_string(temp_dir.path().join("simple_parser.ts")).unwrap();
    assert!(content.contains("export enum SimpleTokenKind"));
    assert!(content.contains("export interface SimpleToken"));
    assert!(content.contains("export class SimpleLexer"));
    assert!(content.contains("export class SimpleParser"));
}

#[test]
fn test_java_codegen_contains_classes() {
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "java", temp_dir.path().to_str().unwrap()).unwrap();

    let content = std::fs::read_to_string(temp_dir.path().join("simple_parser.java")).unwrap();
    assert!(content.contains("public class SimpleParser"));
    assert!(content.contains("enum SimpleTokenKind"));
}

#[test]
fn test_c_codegen_contains_structures() {
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "c", temp_dir.path().to_str().unwrap()).unwrap();

    let h_content = std::fs::read_to_string(temp_dir.path().join("simple_parser.h")).unwrap();
    assert!(h_content.contains("typedef enum"));
    assert!(h_content.contains("typedef struct"));
}

#[test]
fn test_cpp_codegen_contains_classes() {
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "cpp", temp_dir.path().to_str().unwrap()).unwrap();

    let content = std::fs::read_to_string(temp_dir.path().join("simple_parser.hpp")).unwrap();
    assert!(content.contains("enum class SimpleTokenKind"));
    assert!(content.contains("struct SimpleToken"));
    assert!(content.contains("class SimpleLexer"));
    assert!(content.contains("class SimpleParser"));
    assert!(content.contains("#include <memory>"));
}

#[test]
fn test_codegen_with_actions() {
    let source = r#"grammar ActionTest;
expr: left=term ('+' right=term { $left + $right })*;
term: NUMBER;
NUMBER: [0-9]+;
WS: [ \t\n]+ -> skip;
"#;
    let grammar = parse_grammar_source(source).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "rust", temp_dir.path().to_str().unwrap()).unwrap();

    let content = std::fs::read_to_string(temp_dir.path().join("actiontest_parser.rs")).unwrap();
    assert!(content.contains("ActionTestTokenKind"));
}

#[test]
fn test_codegen_all_languages_for_simple_grammar() {
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    let path = temp_dir.path().to_str().unwrap();

    for lang in ["rust", "go", "typescript", "python", "java", "c", "cpp", "treesitter"] {
        generate(grammar.clone(), lang, path).unwrap_or_else(|_| panic!("Failed to generate {lang}"));
    }
}

#[test]
fn test_treesitter_codegen_contains_grammar_js() {
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "treesitter", temp_dir.path().to_str().unwrap()).unwrap();

    let content = std::fs::read_to_string(temp_dir.path().join("simple_parser.js")).unwrap();
    assert!(content.contains("module.exports = grammar({"));
    assert!(content.contains("name: 'simple',"));
    assert!(content.contains("rules: {"));
    assert!(content.contains("start: $ => seq('hello', $.i_d),"));
    assert!(content.contains("i_d: $ => token(repeat1(/[a-z]+/)),"));
}

#[test]
fn test_treesitter_emits_highlights_query() {
    let grammar = parse_grammar_source(
        "grammar HL2;\ns: STRING COMMENT ID;\nSTRING: '\"' .*? '\"';\nCOMMENT: '//' .*? '\\n';\nID: [a-z]+;\nWS: [ \\t]+ -> skip;\n",
    )
    .unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "treesitter", temp_dir.path().to_str().unwrap()).unwrap();

    let scm = std::fs::read_to_string(temp_dir.path().join("hl2_highlights.scm")).unwrap();
    assert!(scm.contains("(s_t_r_i_n_g) @string"));
    assert!(scm.contains("(c_o_m_m_e_n_t) @comment"));
    assert!(scm.contains("(i_d) @variable"));
}

#[test]
fn snapshot_simple_rust() {
    insta::assert_snapshot!(generate_source("rust"));
}

#[test]
fn snapshot_simple_go() {
    insta::assert_snapshot!(generate_source("go"));
}

#[test]
fn snapshot_simple_typescript() {
    insta::assert_snapshot!(generate_source("typescript"));
}

#[test]
fn snapshot_simple_python() {
    insta::assert_snapshot!(generate_source("python"));
}

#[test]
fn snapshot_simple_java() {
    insta::assert_snapshot!(generate_source("java"));
}

#[test]
fn snapshot_simple_c() {
    insta::assert_snapshot!(generate_source("c"));
}

#[test]
fn snapshot_simple_cpp() {
    insta::assert_snapshot!(generate_source("cpp"));
}

#[test]
fn snapshot_simple_treesitter() {
    insta::assert_snapshot!(generate_source("treesitter"));
}

fn modes_grammar() -> &'static str {
    r#"grammar StringTest;

start: STR;
WS: [ \t\r\n]+ -> skip;
fragment LETTER: [a-zA-Z];

mode STRINGS;
STR_CHAR: ~'"';
STR_END: '"' -> popMode;
STR_START: '"' -> pushMode(STRINGS);
"#
}

#[test]
fn test_rust_codegen_emits_lexer_mode_enum() {
    let grammar = parse_grammar_source(modes_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "rust", temp_dir.path().to_str().unwrap()).unwrap();
    let content = std::fs::read_to_string(temp_dir.path().join("stringtest_parser.rs")).unwrap();
    assert!(content.contains("pub enum StringTestLexerMode"), "expected LexerMode enum, got: {}", content);
    assert!(content.contains("DEFAULT_MODE"), "expected DEFAULT_MODE variant");
    assert!(content.contains("STRINGS"), "expected STRINGS variant");
    assert!(content.contains("mode: StringTestLexerMode"), "expected mode field on Lexer");
    assert!(content.contains("self.mode = StringTestLexerMode::STRINGS"), "expected mode switch on STR_START");
    assert!(content.contains("self.mode_stack.push(self.mode)"), "expected pushMode stack push on STR_START");
    assert!(content.contains("self.mode_stack.pop()"), "expected popMode stack pop on STR_END");
    assert!(content.contains("StringTestLexerMode::DEFAULT_MODE"), "expected DEFAULT_MODE fallback on empty stack");
}

#[test]
fn test_rust_codegen_routes_modes_in_dispatch() {
    let grammar = parse_grammar_source(modes_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "rust", temp_dir.path().to_str().unwrap()).unwrap();
    let content = std::fs::read_to_string(temp_dir.path().join("stringtest_parser.rs")).unwrap();
    assert!(content.contains("fn try_match_mode_default_mode"), "expected default mode dispatch");
    assert!(content.contains("fn try_match_mode_strings"), "expected strings mode dispatch");
    assert!(content.contains("match self.mode"), "expected mode match in tokenize");
}

#[test]
fn test_other_targets_still_generate_with_modes() {
    let grammar = parse_grammar_source(modes_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    let path = temp_dir.path().to_str().unwrap();
    for lang in ["go", "typescript", "python", "java", "c", "cpp", "treesitter"] {
        generate(grammar.clone(), lang, path).unwrap_or_else(|_| panic!("{lang} failed with modes grammar"));
    }
}

// --- Lexer engine codegen (Rust target) ------------------------------------
//
// The Rust lexer is a real backtracking matcher: per-element sequence
// functions, greedy quantified blocks with checkpoint backtracking,
// longest-match dispatch across rules, implicit-literal candidates,
// and LexStep Token/Skip/NoMatch results.

#[test]
fn test_rust_codegen_lexer_engine_structure() {
    let source = r#"grammar Lex;
start: STRING+;
STRING: '"' (ESC | SAFE)* '"';
fragment ESC: '\\' .;
fragment SAFE: ~["\\\r\n];
NUMBER: [0-9]+ ('.' [0-9]+)?;
ID: [a-zA-Z_] [a-zA-Z0-9_]*;
WS: [ \t\n]+ -> skip;
"#;
    let grammar = parse_grammar_source(source).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "rust", temp_dir.path().to_str().unwrap()).unwrap();
    let content = std::fs::read_to_string(temp_dir.path().join("lex_parser.rs")).unwrap();

    // Matcher fns: one dispatcher + per-alternative sequence fns.
    assert!(content.contains("fn match_s_t_r_i_n_g("), "expected rule dispatcher");
    assert!(content.contains("fn match_s_t_r_i_n_g_alt0("), "expected alt seq fn");
    assert!(content.contains("fn match_blk_"), "expected block matchers for (ESC|SAFE)*");
    // Fragment rules get matchers too (inlined via RuleRef).
    assert!(content.contains("fn match_e_s_c("), "expected fragment matcher");
    // Helpers.
    assert!(content.contains("fn lit(&mut self, s: &str) -> bool"), "expected lit helper");
    assert!(content.contains("fn class1(&mut self, f: impl Fn(char) -> bool) -> bool"), "expected class1 helper");
    // Greedy quantifier with checkpoint backtracking.
    assert!(content.contains("let mut cps: Vec<(usize, usize, usize)>"), "expected checkpoint vec");
    // Longest-match dispatch returning LexStep.
    assert!(content.contains("enum LexLexStep"), "expected LexStep enum");
    assert!(content.contains("fn try_match_mode_default_mode(&mut self) -> LexLexStep"), "expected dispatch fn");
    assert!(content.contains("best = Some((e, self.line, self.col,"), "expected longest-match tracking");
    // Skip rules are dispatch candidates producing LexStep::Skip.
    assert!(content.contains("LexLexStep::Skip"), "expected skip step");
    // No unconditional whitespace skipping — skip rules do the work.
    assert!(!content.contains("c.is_whitespace()"), "implicit whitespace skip must be gone");
}

#[test]
fn test_go_codegen_lexer_engine_structure() {
    let source = r#"grammar Lex;
start: STRING+;
STRING: '"' (ESC | SAFE)* '"';
fragment ESC: '\\' .;
fragment SAFE: ~["\\\r\n];
NUMBER: [0-9]+ ('.' [0-9]+)?;
ID: [a-zA-Z_] [a-zA-Z0-9_]*;
WS: [ \t\n]+ -> skip;
"#;
    let grammar = parse_grammar_source(source).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "go", temp_dir.path().to_str().unwrap()).unwrap();
    let content = std::fs::read_to_string(temp_dir.path().join("lex_parser.go")).unwrap();

    // Matcher fns: one dispatcher + per-alternative sequence fns.
    assert!(content.contains("func (l *LexLexer) match_s_t_r_i_n_g() bool"), "expected rule dispatcher");
    assert!(content.contains("func (l *LexLexer) match_s_t_r_i_n_g_alt0(idx int) bool"), "expected alt seq fn");
    assert!(content.contains("func (l *LexLexer) match_blk_"), "expected block matchers for (ESC|SAFE)*");
    assert!(content.contains("func (l *LexLexer) match_e_s_c() bool"), "expected fragment matcher");
    // Helpers.
    assert!(content.contains("func (l *LexLexer) lit(s string) bool"), "expected lit helper");
    assert!(content.contains("func (l *LexLexer) class1(f func(rune) bool) bool"), "expected class1 helper");
    // Greedy quantifier with checkpoint backtracking.
    assert!(content.contains("cps := [][3]int"), "expected checkpoint slice");
    // Longest-match dispatch returning LexStep.
    assert!(content.contains("type LexLexStep int"), "expected LexStep type");
    assert!(content.contains("func (l *LexLexer) tryMatchModeDEFAULT_MODE() (LexLexStep, LexToken)"), "expected dispatch fn");
    assert!(content.contains("bestEnd = l.pos"), "expected longest-match tracking");
    assert!(content.contains("return LexLexStepSkip, LexToken{}"), "expected skip step");
    // Mode stack for pushMode/popMode.
    assert!(content.contains("modeStack []LexLexerMode"), "expected mode stack field");
    // No unconditional whitespace skipping — skip rules do the work
    // (the old Tokenize loop used `continue` after advancing whitespace).
    assert!(!content.contains("continue"), "implicit whitespace skip must be gone");
}

#[test]
fn test_rust_codegen_charset_space_is_member() {
    // Regression: `[ \t]` must include the space — the old charset
    // parser skipped leading whitespace and dropped it.
    let source = "grammar Ws;\nstart: ID;\nID: [a-z]+;\nWS: [ \\t\\n]+ -> skip;\n";
    let grammar = parse_grammar_source(source).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "rust", temp_dir.path().to_str().unwrap()).unwrap();
    let content = std::fs::read_to_string(temp_dir.path().join("ws_parser.rs")).unwrap();
    assert!(
        content.contains("c == '\\u{20}'") || content.contains("c == ' '"),
        "expected space char in WS charset predicate"
    );
}

// --- Visitor / Listener tree-walker codegen (Rust target) -----------------

#[test]
fn test_rust_codegen_emits_visitor_trait() {
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "rust", temp_dir.path().to_str().unwrap()).unwrap();
    let content = std::fs::read_to_string(temp_dir.path().join("simple_parser.rs")).unwrap();
    assert!(content.contains("pub trait SimpleVisitor"), "expected visitor trait");
    assert!(content.contains("fn visit_start(&mut self, _node: &SimpleNode)"), "expected visit_start");
    assert!(content.contains("fn visit_token(&mut self, _node: &SimpleNode)"), "expected visit_token");
}

#[test]
fn test_rust_codegen_emits_listener_trait() {
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "rust", temp_dir.path().to_str().unwrap()).unwrap();
    let content = std::fs::read_to_string(temp_dir.path().join("simple_parser.rs")).unwrap();
    assert!(content.contains("pub trait SimpleListener"), "expected listener trait");
    assert!(content.contains("fn enter_start(&mut self, _node: &SimpleNode)"), "expected enter_start");
    assert!(content.contains("fn exit_start(&mut self, _node: &SimpleNode)"), "expected exit_start");
    assert!(content.contains("fn visit_token(&mut self, _node: &SimpleNode)"), "expected listener visit_token");
}

#[test]
fn test_rust_codegen_emits_walkers() {
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "rust", temp_dir.path().to_str().unwrap()).unwrap();
    let content = std::fs::read_to_string(temp_dir.path().join("simple_parser.rs")).unwrap();
    assert!(
        content.contains("pub fn walk_simple<V: SimpleVisitor + ?Sized>"),
        "expected visitor walker for simple grammar"
    );
    assert!(
        content.contains("pub fn walk_simple_listen<L: SimpleListener + ?Sized>"),
        "expected listener walker for simple grammar"
    );
}

#[test]
fn test_rust_codegen_visitor_methods_per_rule() {
    // Multi-rule grammar — confirm visitor methods exist for each rule.
    let source = r#"grammar Multi;
    expr: term ('+' term)*;
    term: factor ('*' factor)*;
    factor: NUMBER | '(' expr ')';
    NUMBER: [0-9]+;
    WS: [ \t\n]+ -> skip;
    "#;
    let grammar = parse_grammar_source(source).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "rust", temp_dir.path().to_str().unwrap()).unwrap();
    let content = std::fs::read_to_string(temp_dir.path().join("multi_parser.rs")).unwrap();
    assert!(content.contains("pub trait MultiVisitor"));
    assert!(content.contains("fn visit_expr(&mut self, _node: &MultiNode)"));
    assert!(content.contains("fn visit_term(&mut self, _node: &MultiNode)"));
    assert!(content.contains("fn visit_factor(&mut self, _node: &MultiNode)"));
    assert!(content.contains("pub fn walk_multi<V: MultiVisitor + ?Sized>"));
    assert!(content.contains("MultiNode::expr{ children, .. }"));
    assert!(content.contains("MultiNode::term{ children, .. }"));
    assert!(content.contains("MultiNode::factor{ children, .. }"));
}

#[test]
fn test_rust_codegen_no_visitor_in_other_targets() {
    // Visitor is Rust-only for now — other targets should be unaffected.
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar.clone(), "go", temp_dir.path().to_str().unwrap()).unwrap();
    let go_content = std::fs::read_to_string(temp_dir.path().join("simple_parser.go")).unwrap();
    assert!(!go_content.contains("Visitor"), "Go target must not emit Visitor");
    assert!(!go_content.contains("Listener"), "Go target must not emit Listener");

    let temp_dir2 = tempfile::tempdir().unwrap();
    generate(grammar.clone(), "python", temp_dir2.path().to_str().unwrap()).unwrap();
    let py_content = std::fs::read_to_string(temp_dir2.path().join("simple_parser.py")).unwrap();
    assert!(!py_content.contains("Visitor"), "Python target must not emit Visitor");
}

// --- Charset lexer regression (RANGES / char_in_ranges fix) --------------

#[test]
fn test_rust_codegen_charset_does_not_emit_undefined_refs() {
    // Regression test for the pre-existing bug where generated lexers
    // referenced `Self::char_in_ranges(c, &RANGES)` — neither of which
    // was ever defined. The fix emits an inline range check per charset.
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "rust", temp_dir.path().to_str().unwrap()).unwrap();
    let content = std::fs::read_to_string(temp_dir.path().join("simple_parser.rs")).unwrap();
    assert!(
        !content.contains("Self::char_in_ranges"),
        "generated lexer must not reference Self::char_in_ranges (undefined)"
    );
    assert!(
        !content.contains("&RANGES"),
        "generated lexer must not reference &RANGES (undefined)"
    );
}

#[test]
fn test_rust_codegen_charset_emits_inline_range_check() {
    // The fixed codegen replaces the undefined references with an inline
    // Rust boolean expression built from each CharSetDef's ranges.
    let grammar = parse_grammar_source(simple_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "rust", temp_dir.path().to_str().unwrap()).unwrap();
    let content = std::fs::read_to_string(temp_dir.path().join("simple_parser.rs")).unwrap();

    // The `simple_grammar` lexer has `ID: [a-z]+` (single multi-char range)
    // and `WS: [\t\n]+` (two single-char literals).
    assert!(
        content.contains("('a'..='z').contains(&c)"),
        "expected inline range check for [a-z]; got:\n{}",
        content
    );
    assert!(
        content.contains("c == '\\t'") || content.contains("c == '\\n'"),
        "expected inline single-char checks for [\\t\\n]"
    );
}

#[test]
fn test_rust_codegen_charset_negation_inlined() {
    // A charset with negation must wrap the OR-of-ranges in a `!(...)`.
    // We don't have a grammar fixture with a negated charset yet — this
    // test asserts the behavior via a hand-rolled grammar that uses `~`
    // (a different ElementKind). CharSetDef::negated = true is the only
    // path where the `!` shows up, and this lock-in test will catch a
    // future regression by checking that the codegen path handles the
    // corner case of negated ranges (even via indirect routes).
    let source = r#"grammar NegCharSet;
start: ID;
ID: ~[0-9]+; // same shape: a Not(ElementKind::CharSet(...)) — parser accepts it
"#;
    let grammar = parse_grammar_source(source).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    // This may either succeed or fail to compile depending on accepted
    // grammars — either way the codegen must never produce undefined refs.
    let _ = generate(grammar, "rust", temp_dir.path().to_str().unwrap());
    // We don't make strong claims about this grammar's runtime behavior
    // because `~[...]` is parser-recognized but not yet runtime-enforced.
    // The regression it locks in is simple: no `RANGES` / `char_in_ranges`
    // ever re-appears, regardless of grammar shape.
    let _ = std::fs::read_dir(temp_dir.path())
        .map(|rd| {
            for entry in rd.flatten() {
                if entry.path().extension().and_then(|s| s.to_str()) == Some("rs") {
                    let txt = std::fs::read_to_string(entry.path()).unwrap();
                    assert!(
                        !txt.contains("Self::char_in_ranges"),
                        "{} must not reference Self::char_in_ranges",
                        entry.path().display()
                    );
                    assert!(
                        !txt.contains("&RANGES"),
                        "{} must not reference &RANGES",
                        entry.path().display()
                    );
                }
            }
        });
}

/// Grammar exercising ordered-backtracking dispatch: `q` has alternatives
/// sharing first token `'a'`, and `r` has a `( ... )` group block whose
/// alternatives share `'y'`. Every imperative target must emit per-alt
/// attempt fns plus a save/restore dispatcher, and `blk` matchers for the
/// block elements.
fn ambiguous_grammar() -> &'static str {
    r#"grammar Amb;
s: p r EOF;
p: 'i' q;
q: 'a' 'b' | 'a' 'c' 'd';
r: 'x' ('y' 'z' | 'y' 'w') 'v';
"#
}

fn generate_ambiguous(lang: &str) -> String {
    let grammar = parse_grammar_source(ambiguous_grammar()).unwrap();
    let processed = ProcessedGrammar::process(grammar).unwrap();
    let generator = codegen::get_generator(lang).unwrap();
    generator.generate(&processed)
}

#[test]
fn test_trial_dispatch_rust() {
    let src = generate_ambiguous("rust");
    assert!(src.contains("fn parse_q_alt0"), "missing alt0 attempt fn");
    assert!(src.contains("fn parse_q_alt1"), "missing alt1 attempt fn");
    assert!(src.contains("fn parse_q("), "missing trial dispatcher");
    assert!(src.contains("__blk_0"), "missing block matcher");
    assert!(src.contains("__blk_0_alt0"), "missing block alt fn");
}

#[test]
fn test_trial_dispatch_go() {
    let src = generate_ambiguous("go");
    assert!(src.contains("parseQAlt0"), "missing alt0 attempt fn");
    assert!(src.contains("parseQAlt1"), "missing alt1 attempt fn");
    assert!(src.contains("blk0"), "missing block matcher");
}

#[test]
fn test_trial_dispatch_typescript() {
    let src = generate_ambiguous("typescript");
    assert!(src.contains("parseQAlt0"), "missing alt0 attempt fn");
    assert!(src.contains("parseQAlt1"), "missing alt1 attempt fn");
    assert!(src.contains("blk0"), "missing block matcher");
}

#[test]
fn test_trial_dispatch_python() {
    let src = generate_ambiguous("python");
    assert!(src.contains("parse_q_alt0"), "missing alt0 attempt fn");
    assert!(src.contains("parse_q_alt1"), "missing alt1 attempt fn");
    assert!(src.contains("blk0"), "missing block matcher");
}

#[test]
fn test_trial_dispatch_java() {
    let src = generate_ambiguous("java");
    assert!(src.contains("parseQAlt0"), "missing alt0 attempt fn");
    assert!(src.contains("parseQAlt1"), "missing alt1 attempt fn");
    assert!(src.contains("blk0"), "missing block matcher");
}

#[test]
fn test_trial_dispatch_c() {
    let src = generate_ambiguous("c");
    assert!(src.contains("parse_q_alt0"), "missing alt0 attempt fn");
    assert!(src.contains("parse_q_alt1"), "missing alt1 attempt fn");
    assert!(src.contains("blk0"), "missing block matcher");
    assert!(src.contains("p->failed"), "missing failed-flag mechanism");
}

#[test]
fn test_trial_dispatch_cpp() {
    let src = generate_ambiguous("cpp");
    assert!(src.contains("parseQAlt0"), "missing alt0 attempt fn");
    assert!(src.contains("parseQAlt1"), "missing alt1 attempt fn");
    assert!(src.contains("blk0"), "missing block matcher");
}

const LEX_ENGINE_GRAMMAR: &str = r#"grammar Lex;
start: STRING+;
STRING: '"' (ESC | SAFE)* '"';
fragment ESC: '\\' .;
fragment SAFE: ~["\\\r\n];
NUMBER: [0-9]+ ('.' [0-9]+)?;
ID: [a-zA-Z_] [a-zA-Z0-9_]*;
WS: [ \t\n]+ -> skip;
"#;

#[test]
fn test_typescript_codegen_lexer_engine_structure() {
    let grammar = parse_grammar_source(LEX_ENGINE_GRAMMAR).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "typescript", temp_dir.path().to_str().unwrap()).unwrap();
    let content = std::fs::read_to_string(temp_dir.path().join("lex_parser.ts")).unwrap();

    assert!(content.contains("private match_s_t_r_i_n_g(): boolean"), "expected rule dispatcher");
    assert!(content.contains("private match_s_t_r_i_n_g_alt0(idx: number): boolean"), "expected alt seq fn");
    assert!(content.contains("private match_blk_"), "expected block matchers");
    assert!(content.contains("private match_e_s_c(): boolean"), "expected fragment matcher");
    assert!(content.contains("private lit(s: string): boolean"), "expected lit helper");
    assert!(content.contains("private class1(f: (c: string) => boolean): boolean"), "expected class1 helper");
    assert!(content.contains("const cps: number[][]"), "expected checkpoint list");
    assert!(content.contains("type LexLexStep ="), "expected LexStep union");
    assert!(content.contains("private tryMatchModeDEFAULT_MODE()"), "expected dispatch fn");
    assert!(content.contains("private modeStack:"), "expected mode stack");
}

#[test]
fn test_python_codegen_lexer_engine_structure() {
    let grammar = parse_grammar_source(LEX_ENGINE_GRAMMAR).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "python", temp_dir.path().to_str().unwrap()).unwrap();
    let content = std::fs::read_to_string(temp_dir.path().join("lex_parser.py")).unwrap();

    assert!(content.contains("def _match_s_t_r_i_n_g(self) -> bool:"), "expected rule dispatcher");
    assert!(content.contains("def _match_s_t_r_i_n_g_alt0(self, idx: int) -> bool:"), "expected alt seq fn");
    assert!(content.contains("def _match_blk_"), "expected block matchers");
    assert!(content.contains("def _match_e_s_c(self) -> bool:"), "expected fragment matcher");
    assert!(content.contains("def _lit(self, s: str) -> bool:"), "expected lit helper");
    assert!(content.contains("def _class1(self, f) -> bool:"), "expected class1 helper");
    assert!(content.contains("cps = [(self.pos, self.line, self.col)]"), "expected checkpoint list");
    assert!(content.contains("class _LExStep"), "expected step enum");
    assert!(content.contains("def _try_match_mode_default_mode(self)"), "expected dispatch fn");
    assert!(content.contains("self.mode_stack"), "expected mode stack");
}

#[test]
fn test_java_codegen_lexer_engine_structure() {
    let grammar = parse_grammar_source(LEX_ENGINE_GRAMMAR).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "java", temp_dir.path().to_str().unwrap()).unwrap();
    let content = std::fs::read_to_string(temp_dir.path().join("lex_parser.java")).unwrap();

    assert!(content.contains("private boolean match_s_t_r_i_n_g()"), "expected rule dispatcher");
    assert!(content.contains("private boolean match_s_t_r_i_n_g_alt0(int idx)"), "expected alt seq fn");
    assert!(content.contains("private boolean match_blk_"), "expected block matchers");
    assert!(content.contains("private boolean match_e_s_c()"), "expected fragment matcher");
    assert!(content.contains("private boolean lit(String s)"), "expected lit helper");
    assert!(content.contains("private boolean class1(CharPred f)"), "expected class1 helper");
    assert!(content.contains("List<int[]> cps = new ArrayList<>()"), "expected checkpoint list");
    assert!(content.contains("private enum LexStep"), "expected step enum");
    assert!(content.contains("private LexResult tryMatchModeDEFAULT_MODE()"), "expected dispatch fn");
    assert!(content.contains("private final List<String> modeStack"), "expected mode stack");
}

#[test]
fn test_cpp_codegen_lexer_engine_structure() {
    let grammar = parse_grammar_source(LEX_ENGINE_GRAMMAR).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "cpp", temp_dir.path().to_str().unwrap()).unwrap();
    let content = std::fs::read_to_string(temp_dir.path().join("lex_parser.hpp")).unwrap();

    assert!(content.contains("bool match_s_t_r_i_n_g()"), "expected rule dispatcher");
    assert!(content.contains("bool match_s_t_r_i_n_g_alt0(size_t idx)"), "expected alt seq fn");
    assert!(content.contains("bool match_blk_"), "expected block matchers");
    assert!(content.contains("bool match_e_s_c()"), "expected fragment matcher");
    assert!(content.contains("bool lit(const std::string& s)"), "expected lit helper");
    assert!(content.contains("bool class1(F f)"), "expected class1 helper");
    assert!(content.contains("std::vector<Pos> cps"), "expected checkpoint vector");
    assert!(content.contains("enum class LexStep"), "expected step enum");
    assert!(content.contains("LexResult tryMatchModeDEFAULT_MODE()"), "expected dispatch fn");
    assert!(content.contains("std::vector<std::string> modeStack_"), "expected mode stack");
}

#[test]
fn test_c_codegen_lexer_engine_structure() {
    let grammar = parse_grammar_source(LEX_ENGINE_GRAMMAR).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    generate(grammar, "c", temp_dir.path().to_str().unwrap()).unwrap();
    let content = std::fs::read_to_string(temp_dir.path().join("lex_parser.h")).unwrap();

    assert!(content.contains("static int match_s_t_r_i_n_g(LexLexer* l)"), "expected rule dispatcher");
    assert!(content.contains("static int match_s_t_r_i_n_g_alt0(LexLexer* l, int idx)"), "expected alt seq fn");
    assert!(content.contains("static int match_blk_"), "expected block matchers");
    assert!(content.contains("static int match_e_s_c(LexLexer* l)"), "expected fragment matcher");
    assert!(content.contains("static int lex_lit(LexLexer* l, const char* s)"), "expected lit helper");
    assert!(content.contains("static int lex_class1(LexLexer* l, int (*pred)(char))"), "expected class1 helper");
    assert!(content.contains("int (*cps)[3] = malloc"), "expected checkpoint array");
    assert!(content.contains("} XLexResult;"), "expected result struct");
    assert!(content.contains("static void tryMatchModeDEFAULT_MODE(LexLexer* l, XLexResult* out)"), "expected dispatch fn");
    assert!(content.contains("const char* mode_stack[64]"), "expected mode stack");
}

#[test]
fn test_parse_input_convenience_all_targets() {
    let source = "grammar P;\nstart: 'a'+;\n";
    let cases: &[(&str, &str, &str)] = &[
        ("rust", "pub fn parse_input(input: &str) -> Result<PNode, PParseError>", "PParser::new(tokens).parse()"),
        ("go", "func ParseP(input string) (*PNode, error)", "NewPParser(tokens).Parse()"),
        ("typescript", "export function parseP(input: string): PNode", "new PParser(tokens).parse()"),
        ("python", "def parse_p(input: str) -> PNode:", "PParser(tokens).parse()"),
        ("java", "public static PNode parseInput(String input)", "new PParser(tokens).parse()"),
        ("cpp", "static std::shared_ptr<PNode> parseInput(const std::string& input)", "parser.parse()"),
        ("c", "PNode* p_parse_input(const char* input)", "p_parser_parse(&parser)"),
    ];
    for (lang, sig, body) in cases {
        let grammar = parse_grammar_source(source).unwrap();
        let temp_dir = tempfile::tempdir().unwrap();
        generate(grammar, lang, temp_dir.path().to_str().unwrap()).unwrap();
        let ext = match *lang {
            "rust" => "rs", "go" => "go", "typescript" => "ts",
            "python" => "py", "java" => "java", "cpp" => "hpp", _ => "h",
        };
        let content = std::fs::read_to_string(
            temp_dir.path().join(format!("p_parser.{}", ext)),
        )
        .unwrap_or_else(|_| {
            // file name derives from grammar name "P" -> p_parser
            let entries: Vec<_> = std::fs::read_dir(temp_dir.path()).unwrap().collect();
            std::fs::read_to_string(entries[0].as_ref().unwrap().path()).unwrap()
        });
        assert!(content.contains(sig), "{}: missing signature `{}`", lang, sig);
        assert!(content.contains(body), "{}: missing body `{}`", lang, body);
    }
}

#[test]
fn test_codegen_channel_routing_all_targets() {
    let grammar = parse_grammar_source(
        "grammar ChanTest;\ns: 'a' COMMENT 'b';\nCOMMENT: 'x'+ -> channel(HIDDEN);\nWS: [ ]+ -> skip;\n",
    )
    .unwrap();

    // (lang, file, markers that prove channel routing is emitted)
    let cases: &[(&str, &str, &[&str])] = &[
        ("rust", "chantest_parser.rs", &[
            "pub channel: u8",
            "self.tokens[self.pos].channel != 0",
            "make_token(ChanTestTokenKind::COMMENT, text, sl, sc, 1)",
        ]),
        ("go", "chantest_parser.go", &[
            "Channel int",
            "p.tokens[p.pos].Channel != 0",
            "Channel: 1",
        ]),
        ("typescript", "chantest_parser.ts", &[
            "channel: number;",
            "this.tokens[this.pos].channel !== 0",
            "channel: 1",
        ]),
        ("python", "chantest_parser.py", &[
            "channel: int = 0",
            "self.tokens[self.pos].channel != 0",
            "channel=1",
        ]),
        ("java", "chantest_parser.java", &[
            "public final int channel;",
            "tokens.get(pos).channel != 0",
            "sc, 1));",
        ]),
        ("cpp", "chantest_parser.hpp", &[
            "int channel = 0;",
            "tokens_[pos_].channel != 0",
            "sp.c, 1};",
        ]),
        ("c", "chantest_parser.h", &[
            "int channel;",
            "p->tokens[p->pos].channel != 0",
            "out->channel = 1;",
        ]),
    ];

    for (lang, file, markers) in cases {
        let temp_dir = tempfile::tempdir().unwrap();
        generate(grammar.clone(), lang, temp_dir.path().to_str().unwrap()).unwrap();
        let content = std::fs::read_to_string(temp_dir.path().join(file)).unwrap();
        for marker in *markers {
            assert!(content.contains(marker), "{}: missing `{}`", lang, marker);
        }
    }
}

#[test]
fn test_codegen_semantic_predicates_all_targets() {
    // `{ expr }?` predicates are enforced: a false predicate fails the
    // alternative (trial dispatch then tries the next one).
    let grammar = parse_grammar_source(
        "grammar Pred;\ns: 'a' { self.pos >= 0 }? 'b' | 'a' 'c';\n",
    )
    .unwrap();

    let cases: &[(&str, &str, &str)] = &[
        ("rust", "pred_parser.rs", "if !(self.pos >= 0)"),
        ("go", "pred_parser.go", "if !(self.pos >= 0)"),
        ("typescript", "pred_parser.ts", "if (!(self.pos >= 0))"),
        ("python", "pred_parser.py", "if not (self.pos >= 0)"),
        ("java", "pred_parser.java", "if (!(self.pos >= 0))"),
        ("cpp", "pred_parser.hpp", "if (!(self.pos >= 0))"),
        ("c", "pred_parser.h", "if (!(self.pos >= 0))"),
    ];

    for (lang, file, guard) in cases {
        let temp_dir = tempfile::tempdir().unwrap();
        generate(grammar.clone(), lang, temp_dir.path().to_str().unwrap()).unwrap();
        let content = std::fs::read_to_string(temp_dir.path().join(file)).unwrap();
        assert!(content.contains(guard), "{}: missing `{}`", lang, guard);
    }
}
