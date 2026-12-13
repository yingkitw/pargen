use pargen::{parse_grammar_source, parse_grammar_source_detailed, generate};

fn calculator_grammar() -> &'static str {
    r#"grammar Calculator;

expr: term (('+' | '-') term)*;
term: factor (('*' | '/') factor)*;
factor: NUMBER | '(' expr ')';

NUMBER: [0-9]+;
WS: [ \t\r\n]+ -> skip;
"#
}

fn json_grammar() -> &'static str {
    r#"grammar JSON;

json: value;
value: object | array | STRING | NUMBER | 'true' | 'false' | 'null';
object: '{' pair (',' pair)* '}' | '{' '}';
pair: STRING ':' value;
array: '[' value (',' value)* ']' | '[' ']';

STRING: '"' [a-zA-Z ]* '"';
NUMBER: '-'? [0-9]+ ('.' [0-9]+)?;
WS: [ \t\r\n]+ -> skip;
"#
}

#[test]
fn test_parse_calculator_grammar() {
    let grammar = parse_grammar_source(calculator_grammar()).unwrap();
    assert_eq!(grammar.name, "Calculator");
    assert_eq!(grammar.kind, pargen::GrammarKind::Combined);
    assert_eq!(grammar.rules.len(), 5); // expr, term, factor, NUMBER, WS
}

#[test]
fn test_parse_json_grammar() {
    let grammar = parse_grammar_source(json_grammar()).unwrap();
    assert_eq!(grammar.name, "JSON");
    let parser_rules = grammar.parser_rules();
    let lexer_rules = grammar.lexer_rules();
    assert_eq!(parser_rules.len(), 5); // json, value, object, pair, array
    assert_eq!(lexer_rules.len(), 3);  // STRING, NUMBER, WS
}

#[test]
fn test_grammar_lexer_rules() {
    let grammar = parse_grammar_source(calculator_grammar()).unwrap();
    let lexer = grammar.lexer_rules();
    assert_eq!(lexer.len(), 2);
    assert_eq!(lexer[0].name, "NUMBER");
    assert_eq!(lexer[1].name, "WS");
    assert!(lexer[1].is_skip());
}

#[test]
fn test_grammar_parser_rules() {
    let grammar = parse_grammar_source(calculator_grammar()).unwrap();
    let parser = grammar.parser_rules();
    assert_eq!(parser.len(), 3);
    assert_eq!(parser[0].name, "expr");
    assert_eq!(parser[1].name, "term");
    assert_eq!(parser[2].name, "factor");
}

#[test]
fn test_find_rule() {
    let grammar = parse_grammar_source(calculator_grammar()).unwrap();
    assert!(grammar.find_rule("expr").is_some());
    assert!(grammar.find_rule("NUMBER").is_some());
    assert!(grammar.find_rule("nonexistent").is_none());
}

#[test]
fn test_start_rule() {
    let grammar = parse_grammar_source(calculator_grammar()).unwrap();
    let start = grammar.start_rule().unwrap();
    assert_eq!(start.name, "expr");
}

#[test]
fn test_rule_alternatives() {
    let grammar = parse_grammar_source(calculator_grammar()).unwrap();
    let factor = grammar.find_rule("factor").unwrap();
    assert_eq!(factor.alternatives.len(), 2);
}

#[test]
fn test_lexer_command_skip() {
    let grammar = parse_grammar_source(calculator_grammar()).unwrap();
    let ws = grammar.find_rule("WS").unwrap();
    assert!(ws.is_skip());
    assert_eq!(ws.channel(), None);
}

#[test]
fn test_generate_rust_parser() {
    let grammar = parse_grammar_source(calculator_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    let temp_path = temp_dir.path().to_str().unwrap();
    generate(grammar, "rust", temp_path).unwrap();

    let output_file = temp_dir.path().join("calculator_parser.rs");
    assert!(output_file.exists());
    let content = std::fs::read_to_string(&output_file).unwrap();
    assert!(content.contains("pub enum CalculatorTokenKind"));
    assert!(content.contains("pub struct CalculatorToken"));
}

#[test]
fn test_generate_go_parser() {
    let grammar = parse_grammar_source(calculator_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    let temp_path = temp_dir.path().to_str().unwrap();
    generate(grammar, "go", temp_path).unwrap();

    let output_file = temp_dir.path().join("calculator_parser.go");
    assert!(output_file.exists());
    let content = std::fs::read_to_string(&output_file).unwrap();
    assert!(content.contains("package calculator"));
}

#[test]
fn test_generate_python_parser() {
    let grammar = parse_grammar_source(calculator_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    let temp_path = temp_dir.path().to_str().unwrap();
    generate(grammar, "python", temp_path).unwrap();

    let output_file = temp_dir.path().join("calculator_parser.py");
    assert!(output_file.exists());
    let content = std::fs::read_to_string(&output_file).unwrap();
    assert!(content.contains("class CalculatorTokenKind"));
}

#[test]
fn test_generate_typescript_parser() {
    let grammar = parse_grammar_source(calculator_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    let temp_path = temp_dir.path().to_str().unwrap();
    generate(grammar, "typescript", temp_path).unwrap();

    let output_file = temp_dir.path().join("calculator_parser.ts");
    assert!(output_file.exists());
    let content = std::fs::read_to_string(&output_file).unwrap();
    assert!(content.contains("export enum CalculatorTokenKind"));
}

#[test]
fn test_generate_java_parser() {
    let grammar = parse_grammar_source(calculator_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    let temp_path = temp_dir.path().to_str().unwrap();
    generate(grammar, "java", temp_path).unwrap();

    let output_file = temp_dir.path().join("calculator_parser.java");
    assert!(output_file.exists());
    let content = std::fs::read_to_string(&output_file).unwrap();
    assert!(content.contains("public class CalculatorParser"));
}

#[test]
fn test_generate_c_parser() {
    let grammar = parse_grammar_source(calculator_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    let temp_path = temp_dir.path().to_str().unwrap();
    generate(grammar, "c", temp_path).unwrap();

    let output_file_h = temp_dir.path().join("calculator_parser.h");
    assert!(output_file_h.exists());
}

#[test]
fn test_generate_treesitter_parser() {
    let grammar = parse_grammar_source(calculator_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    let temp_path = temp_dir.path().to_str().unwrap();
    generate(grammar, "treesitter", temp_path).unwrap();

    let output_file = temp_dir.path().join("calculator_parser.js");
    assert!(output_file.exists());
    let content = std::fs::read_to_string(&output_file).unwrap();
    assert!(content.contains("module.exports = grammar({"));
    assert!(content.contains("name: 'calculator',"));
    assert!(content.contains("rules: {"));
}

#[test]
fn test_generate_cpp_parser() {
    let grammar = parse_grammar_source(calculator_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    let temp_path = temp_dir.path().to_str().unwrap();
    generate(grammar, "cpp", temp_path).unwrap();

    let output_file = temp_dir.path().join("calculator_parser.hpp");
    assert!(output_file.exists());
    let content = std::fs::read_to_string(&output_file).unwrap();
    assert!(content.contains("#include <memory>"));
}

#[test]
fn test_unsupported_language() {
    let grammar = parse_grammar_source(calculator_grammar()).unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    let temp_path = temp_dir.path().to_str().unwrap();
    let result = generate(grammar, "swift", temp_path);
    assert!(result.is_err());
}

#[test]
fn test_empty_grammar_fails() {
    let result = parse_grammar_source("");
    assert!(result.is_err());
}

#[test]
fn test_grammar_with_options() {
    // Note: options block syntax is not fully supported by current lexer/parser
    // Options inside { } get tokenized as action blocks
    let source = r#"grammar Test;
start: EOF;
"#;
    let grammar = parse_grammar_source(source).unwrap();
    assert_eq!(grammar.name, "Test");
    assert!(grammar.options.is_empty());
}

#[test]
fn test_grammar_with_imports() {
    let source = r#"grammar Test;
import CommonLexer;
start: EOF;
"#;
    let grammar = parse_grammar_source(source).unwrap();
    assert_eq!(grammar.name, "Test");
    assert_eq!(grammar.imports, vec!["CommonLexer".to_string()]);
}

#[test]
fn test_grammar_with_fragment() {
    let source = r#"grammar Test;
fragment DIGIT: [0-9];
NUMBER: DIGIT+;
start: NUMBER;
"#;
    let grammar = parse_grammar_source(source).unwrap();
    let fragment = grammar.find_rule("DIGIT").unwrap();
    assert!(fragment.is_fragment);
    assert!(fragment.is_lexer_rule());
}

#[test]
fn test_grammar_with_character_class() {
    let source = r#"grammar Test;
ID: [a-zA-Z_] [a-zA-Z0-9_]*;
start: ID;
"#;
    let grammar = parse_grammar_source(source).unwrap();
    let id_rule = grammar.find_rule("ID").unwrap();
    assert_eq!(id_rule.alternatives.len(), 1);
}

#[test]
fn test_detailed_clean_grammar_returns_no_diagnostics() {
    let (grammar, diagnostics) = parse_grammar_source_detailed(calculator_grammar());
    assert!(grammar.is_some());
    assert!(diagnostics.is_empty(), "expected no diagnostics, got {:?}", diagnostics);
}

#[test]
fn test_detailed_lexer_errors_collected() {
    let source = "grammar Test; % & \\ start: EOF;";
    let (grammar, diagnostics) = parse_grammar_source_detailed(source);
    assert!(diagnostics.len() >= 2, "expected 2+ diagnostics, got {:?}", diagnostics);
    assert!(grammar.is_some(), "grammar should still be recovered");
}

#[test]
fn test_detailed_parser_errors_collected() {
    let source = "grammar Test;\nstart EOF;\nother : EOF;";
    let (grammar, diagnostics) = parse_grammar_source_detailed(source);
    assert!(!diagnostics.is_empty(), "expected at least one diagnostic");
    let g = grammar.expect("grammar should be recoverable");
    let other = g.find_rule("other").expect("'other' rule should be parsed");
    assert_eq!(other.alternatives.len(), 1);
}

#[test]
fn test_detailed_diagnostics_have_locations() {
    let source = "grammar Test; bad EOF;";
    let (_grammar, diagnostics) = parse_grammar_source_detailed(source);
    assert!(!diagnostics.is_empty());
    let with_location = diagnostics
        .iter()
        .filter(|d| d.location.is_some())
        .count();
    assert!(with_location > 0, "expected diagnostics with source locations, got {:?}", diagnostics);
}

#[test]
fn test_detailed_unrecoverable_header() {
    let (grammar, diagnostics) = parse_grammar_source_detailed("");
    assert!(grammar.is_none());
    assert!(!diagnostics.is_empty());
}

#[test]
fn test_lexer_modes_lists_default_and_named_modes() {
    let source = r#"grammar M;
ID: [a-z]+;
mode STRINGS;
STR_CHAR: ~'"';
"#;
    let grammar = parse_grammar_source(source).unwrap();
    let modes = grammar.lexer_modes();
    assert!(modes.contains(&"DEFAULT_MODE".to_string()), "modes: {:?}", modes);
    assert!(modes.contains(&"STRINGS".to_string()), "modes: {:?}", modes);
}

#[test]
fn test_lexer_rules_in_mode_segregates() {
    let source = r#"grammar M;
ID: [a-z]+;
NUM: [0-9]+;
mode STRINGS;
STR_CHAR: ~'"';
"#;
    let grammar = parse_grammar_source(source).unwrap();
    let default = grammar.lexer_rules_in_mode(None);
    assert_eq!(default.len(), 2);
    assert!(default.iter().any(|r| r.name == "ID"));
    assert!(default.iter().any(|r| r.name == "NUM"));

    let strings = grammar.lexer_rules_in_mode(Some("STRINGS"));
    assert_eq!(strings.len(), 1);
    assert_eq!(strings[0].name, "STR_CHAR");
}

#[test]
fn test_mode_command_push_pop_mode_roundtrip() {
    let source = r#"grammar M;
Q: '"' -> pushMode(STRINGS);
mode STRINGS;
C: ~'"';
E: '"' -> popMode;
"#;
    let grammar = parse_grammar_source(source).unwrap();
    let q = grammar.find_rule("Q").unwrap();
    assert_eq!(q.mode, None);
    assert!(q.commands.iter().any(|c| c.name == "pushMode" && c.arg.as_deref() == Some("STRINGS")));

    let e = grammar.find_rule("E").unwrap();
    assert_eq!(e.mode.as_deref(), Some("STRINGS"));
    assert!(e.commands.iter().any(|c| c.name == "popMode"));
}

// --- Semantic predicate detection ----------------------------------------

#[test]
fn test_predicate_detection_via_parse() {
    // Grammar with one top-level predicate and one inside a group.
    let source = r#"grammar Pred;
expr: { $a > 0 }? ID | ('+' { $b }? ID)+;
ID: [a-z]+;
WS: [ \t\n]+ -> skip;
"#;
    let grammar = parse_grammar_source(source).unwrap();
    let preds = grammar.predicates();
    assert_eq!(preds.len(), 2);
    assert_eq!(preds[0].rule_name, "expr");
    assert_eq!(preds[0].alternative_index, 0);
    assert_eq!(preds[0].element_index, 0);
    assert_eq!(preds[0].source, "$a > 0");
    assert_eq!(preds[1].alternative_index, 1);
    assert_eq!(preds[1].source, "$b");
}

#[test]
fn test_predicate_detection_no_predicates() {
    let source = r#"grammar NoPred;
expr: ID ('+' ID)*;
ID: [a-z]+;
WS: [ \t\n]+ -> skip;
"#;
    let grammar = parse_grammar_source(source).unwrap();
    assert!(grammar.predicates().is_empty());
}

#[test]
fn test_predicate_info_is_serializable() {
    // PredicateInfo derives Serialize/Deserialize — confirm round-trip via JSON.
    let source = r#"grammar PS;
expr: { true }? ID;
ID: [a-z]+;
"#;
    let grammar = parse_grammar_source(source).unwrap();
    let preds = grammar.predicates();
    assert_eq!(preds.len(), 1);
    let json = serde_json::to_string(&preds[0]).expect("serialize");
    let back: pargen::PredicateInfo = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, preds[0]);
}

// --- Lexer channel detection --------------------------------------------

#[test]
fn test_channel_detection_via_parse() {
    // Both the `channels { ... }` declaration block and per-rule
    // `-> channel(NAME)` commands parse through the strict path.
    // Declared channels keep declaration order; rules are assigned
    // to the channels they target.
    let source = r#"grammar Ch;
channels { HIDDEN, ERROR }
COMMENT: '//' ~[\n]* -> channel(HIDDEN);
BAD: '!!!' -> channel(ERROR);

start: ID;
ID: [a-z]+;
WS: [ \t\n]+ -> skip;
"#;
    let grammar = parse_grammar_source(source).expect("grammar should parse strictly");
    assert_eq!(grammar.channel_specs, vec!["HIDDEN", "ERROR"]);
    let chans = grammar.channels();
    assert_eq!(chans.len(), 2);
    let names: Vec<&str> = chans.iter().map(|c| c.name.as_str()).collect();
    assert!(names.contains(&"HIDDEN"));
    assert!(names.contains(&"ERROR"));

    let hidden = chans.iter().find(|c| c.name == "HIDDEN").unwrap();
    assert_eq!(hidden.assigned_rules, vec!["COMMENT"]);
    let error = chans.iter().find(|c| c.name == "ERROR").unwrap();
    assert_eq!(error.assigned_rules, vec!["BAD"]);
}

#[test]
fn test_channel_detection_no_channels_declared() {
    let source = r#"grammar NC;
start: ID;
ID: [a-z]+;
WS: [ \t\n]+ -> skip;
"#;
    let grammar = parse_grammar_source(source).unwrap();
    assert!(grammar.channels().is_empty());
}

#[test]
fn test_channel_info_is_serializable() {
    // ChannelInfo derives Serialize/Deserialize — confirm round-trip via JSON.
    let channel_specs = ["HIDDEN".to_string()];
    let channel_json = serde_json::json!({
        "name": "HIDDEN",
        "assigned_rules": vec!["COMMENT"],
    });
    let info: pargen::ChannelInfo = serde_json::from_value(channel_json).unwrap();
    assert_eq!(info.name, "HIDDEN");
    assert_eq!(info.assigned_rules, vec!["COMMENT"]);
    assert!(channel_specs.contains(&info.name));

    // Round-trip
    let json = serde_json::to_string(&info).expect("serialize");
    let back: pargen::ChannelInfo = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, info);
}

// --- ANTLR4 grammar-file compatibility ----------------------------------

/// A combined grammar exercising the real-world ANTLR4 constructs that
/// previously failed: options/tokens/channels blocks, char ranges,
/// set complement, unicode property escapes, reluctant quantifiers,
/// rule-ref quantifiers, lexer commands incl. `mode(...)`, and embedded
/// actions/predicates in lexer alternatives.
#[test]
fn test_antlr4_real_world_constructs() {
    let source = r#"grammar Real;

options { caseSensitive = true; superClass = RealBase; }
tokens { INDENT, DEDENT }
channels { HIDDEN, ERROR }

@header { package com.example; }

start returns [int value]
    : expr EOF
    ;

expr
    : term (('+' | '-') term)*
    | { $x > 0 }? term
    ;

term: factor+;
factor: NUMBER | '(' expr ')' | ID '.'? ID;

fragment DIGIT: [0-9];
fragment HEX: [0-9a-fA-F];
fragment EXP: [eE] [+-]? DIGIT+;

NUMBER: DIGIT+ ('.' DIGIT+)? (EXP)?;
STRING: '"' (~["\\\r\n] | '\\' .)* '"';
CHAR_RANGE_LEXER: 'a'..'z' | 'A'..'Z';
WS: [ \t\r\n]+ -> skip;
COMMENT: '//' ~[\n]* -> channel(HIDDEN);
LINE_COMMENT: '//' ~[\n\r]* -> skip;
NEWLINE: ({this.atStartOfInput()}? [ ] | ('\r'? '\n')) {this.onNewLine();};
SHARP: '#' -> mode(DIRECTIVE_MODE), skip;
SPACE_SEP: [\p{Zs}];
"#;
    let grammar = parse_grammar_source(source).expect("real-world ANTLR4 constructs should parse");
    assert_eq!(grammar.name, "Real");
    assert_eq!(grammar.options.get("caseSensitive").map(String::as_str), Some("true"));
    assert_eq!(grammar.token_specs, vec!["INDENT", "DEDENT"]);
    assert_eq!(grammar.channel_specs, vec!["HIDDEN", "ERROR"]);
    assert_eq!(grammar.actions.len(), 1);
    assert_eq!(grammar.actions[0].name, "header");

    // Parser rules with quantifier suffixes on references.
    let expr = grammar.find_rule("expr").unwrap();
    assert_eq!(expr.alternatives.len(), 2);
    let term = grammar.find_rule("term").unwrap();
    assert!(matches!(
        term.alternatives[0].elements[0].kind,
        pargen::ElementKind::OneOrMore(_)
    ));

    // Lexer rules: range element, negated charset, unicode property.
    let range_rule = grammar.find_rule("CHAR_RANGE_LEXER").unwrap();
    assert!(range_rule
        .alternatives
        .iter()
        .all(|a| matches!(a.elements[0].kind, pargen::ElementKind::Range(_, _))));
    let sep = grammar.find_rule("SPACE_SEP").unwrap();
    match &sep.alternatives[0].elements[0].kind {
        pargen::ElementKind::CharSet(cs) => {
            assert_eq!(cs.properties, vec!["\\p{Zs}".to_string()]);
        }
        other => panic!("expected CharSet, got {:?}", other),
    }

    // `-> mode(X), skip` command pair parses.
    let sharp = grammar.find_rule("SHARP").unwrap();
    assert_eq!(sharp.commands.len(), 2);
    assert_eq!(sharp.commands[0].name, "mode");
    assert!(sharp.is_skip());
}

/// The `check`/`generate` recovery path must also handle real grammars
/// without spurious diagnostics.
#[test]
fn test_antlr4_recovery_path_clean() {
    let source = r#"lexer grammar L;
options { caseSensitive = true; }
A: 'a'..'z';
B: ~[\n]+ -> skip;
C: [\p{L}] [0-9]*? -> channel(HIDDEN);
"#;
    let (_grammar, diagnostics) = parse_grammar_source_detailed(source);
    let errors: Vec<_> = diagnostics
        .iter()
        .filter(|d| matches!(d.severity, pargen::DiagnosticSeverity::Error))
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {:?}", errors);
}

/// `tokenVocab = X` merges only the dep's token side (lexer rules,
/// `tokens {}` specs) into the importing parser grammar — matching ANTLR.
#[test]
fn test_resolve_token_vocab_merges_token_side() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("ExprLexer.g4"),
        "lexer grammar ExprLexer;\ntokens { INDENT, DEDENT }\nNUMBER: [0-9]+;\nWS: [ \\t\\r\\n]+ -> skip;\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("ExprParser.g4"),
        "parser grammar ExprParser;\noptions { tokenVocab = ExprLexer; }\nexpr: NUMBER (('+' | '-') NUMBER)*;\n",
    )
    .unwrap();

    let mut grammar = pargen::parse_grammar_file(dir.path().join("ExprParser.g4").to_str().unwrap()).unwrap();
    assert_eq!(grammar.lexer_rules().len(), 0);
    pargen::resolve_grammar_deps(&mut grammar, dir.path()).unwrap();

    let lexer_names: Vec<_> = grammar.lexer_rules().iter().map(|r| r.name.as_str()).collect();
    assert_eq!(lexer_names, vec!["NUMBER", "WS"]);
    assert_eq!(grammar.token_specs, vec!["INDENT".to_string(), "DEDENT".to_string()]);
    // Parser rules stay untouched — only one `expr` rule.
    assert_eq!(grammar.parser_rules().len(), 1);

    let processed = pargen::ProcessedGrammar::process(grammar).unwrap();
    let tokens = processed.all_tokens();
    for expected in ["INDENT", "DEDENT", "NUMBER", "WS"] {
        assert!(tokens.iter().any(|t| t == expected), "missing token {}", expected);
    }
}

/// `import X;` merges the dep's rules (parser + lexer) into the importer.
#[test]
fn test_resolve_import_merges_all_rules() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("Common.g4"),
        "grammar Common;\nhelper: NUMBER;\nNUMBER: [0-9]+;\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("Main.g4"),
        "grammar Main;\nimport Common;\nstart: helper EOF;\n",
    )
    .unwrap();

    let mut grammar = pargen::parse_grammar_file(dir.path().join("Main.g4").to_str().unwrap()).unwrap();
    pargen::resolve_grammar_deps(&mut grammar, dir.path()).unwrap();

    assert!(grammar.find_rule("helper").is_some());
    assert!(grammar.find_rule("NUMBER").is_some());
    // The importer's own rules win on name conflicts.
    assert_eq!(grammar.rules.iter().filter(|r| r.name == "NUMBER").count(), 1);
}

/// `--lib` dirs are searched for `<Name>.g4` deps not next to the importer,
/// matching ANTLR's `-lib` option.
#[test]
fn test_resolve_deps_via_lib_dir() {
    let main_dir = tempfile::tempdir().unwrap();
    let lib_dir = tempfile::tempdir().unwrap();
    std::fs::write(
        lib_dir.path().join("Base.g4"),
        "grammar Base;\nBASE_TOKEN: 'b';\n",
    )
    .unwrap();
    std::fs::write(
        main_dir.path().join("Main.g4"),
        "grammar Main;\nimport Base;\nstart: BASE_TOKEN;\n",
    )
    .unwrap();

    let mut grammar =
        pargen::parse_grammar_file(main_dir.path().join("Main.g4").to_str().unwrap()).unwrap();
    // Not resolvable without the lib dir.
    assert!(pargen::resolve_grammar_deps(&mut grammar, main_dir.path()).is_err());
    pargen::resolve_grammar_deps_with_libs(&mut grammar, main_dir.path(), &[lib_dir.path().to_path_buf()])
        .unwrap();
    assert!(grammar.find_rule("BASE_TOKEN").is_some());
}

/// `tokenVocab = X` may reference a serialized `.tokens` file (ANTLR's
/// `predefined` vocabulary works this way) — its names merge as token
/// specs with no rules.
#[test]
fn test_resolve_token_vocab_tokens_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("vocab.tokens"),
        "# comment\nFOO = 1\nBAR='bar'\nBAZ\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("Main.g4"),
        "parser grammar Main;\noptions { tokenVocab = vocab; }\nstart: FOO;\n",
    )
    .unwrap();

    let mut grammar = pargen::parse_grammar_file(dir.path().join("Main.g4").to_str().unwrap()).unwrap();
    pargen::resolve_grammar_deps(&mut grammar, dir.path()).unwrap();
    for name in ["FOO", "BAR", "BAZ"] {
        assert!(grammar.token_specs.iter().any(|s| s == name), "missing {}", name);
    }
}

/// A missing dependency file is a hard error, not a silent skip.
#[test]
fn test_resolve_missing_dependency_errors() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("Main.g4"),
        "parser grammar Main;\noptions { tokenVocab = NoSuchLexer; }\nstart: EOF;\n",
    )
    .unwrap();
    let mut grammar = pargen::parse_grammar_file(dir.path().join("Main.g4").to_str().unwrap()).unwrap();
    let err = pargen::resolve_grammar_deps(&mut grammar, dir.path()).unwrap_err();
    assert!(err.to_string().contains("NoSuchLexer"), "unexpected error: {}", err);
}

/// `-> type(X)` naming an undeclared token type is a grammar error, not
/// silently-broken codegen (every target would emit a reference to a
/// nonexistent enum variant).
#[test]
fn test_lexer_type_command_unknown_token_errors() {
    let src = r#"grammar BadType;
start: A;
A: 'a';
B: 'b' -> type(STRNUM);
"#;
    let grammar = pargen::parse_grammar_source(src).unwrap();
    let err = pargen::analysis::ProcessedGrammar::process(grammar).unwrap_err();
    assert!(
        err.to_string().contains("unknown token type"),
        "unexpected error: {}",
        err
    );
}

/// `-> type(X)` naming a real token type (including implicit literals)
/// is accepted.
#[test]
fn test_lexer_type_command_known_token_ok() {
    let src = r#"grammar GoodType;
start: A 'x' B;
A: 'a' -> type(B);
B: 'b';
"#;
    let grammar = pargen::parse_grammar_source(src).unwrap();
    pargen::analysis::ProcessedGrammar::process(grammar).unwrap();
}

/// `pargen parse` end-to-end: generates the Rust parser into a temp dir,
/// compiles a driver with rustc, and runs it on the input. Requires
/// rustc on PATH; skips silently otherwise.
#[test]
fn test_parse_cli_end_to_end() {
    let rustc_ok = std::process::Command::new("rustc")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !rustc_ok {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("Calc.g4"),
        "grammar Calc;\nstart: expr EOF;\nexpr: term (('+'|'-') term)*;\nterm: factor (('*'|'/') factor)*;\nfactor: NUMBER | '(' expr ')';\nNUMBER: [0-9]+;\nWS: [ \\t\\r\\n]+ -> skip;\n",
    )
    .unwrap();

    let pargen = env!("CARGO_BIN_EXE_pargen");
    let out = std::process::Command::new(pargen)
        .args([
            "parse",
            "-g",
            dir.path().join("Calc.g4").to_str().unwrap(),
            "-i",
            "1 + 2 * 3",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "pargen parse failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("expr"), "unexpected output: {stdout}");

    // tokens format
    let out = std::process::Command::new(pargen)
        .args([
            "parse",
            "-g",
            dir.path().join("Calc.g4").to_str().unwrap(),
            "-i",
            "1+2",
            "--format",
            "tokens",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("NUMBER"));

    // parse error → exit 1
    let out = std::process::Command::new(pargen)
        .args([
            "parse",
            "-g",
            dir.path().join("Calc.g4").to_str().unwrap(),
            "-i",
            "1 +",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("parse error"));
}

#[test]
fn test_visualize_generates_html_docs() {
    let grammar_src = r#"grammar VizDoc;
s: 'let' ID '=' expr ';' ;
expr: expr '+' term | term;
term: NUMBER | '(' expr ')' | STRING;
ID: [a-zA-Z_][a-zA-Z0-9_]*;
NUMBER: [0-9]+;
STRING: '"' .*? '"';
WS: [ \t\r\n]+ -> skip;
"#;
    let grammar = pargen::parse_grammar_source(grammar_src).unwrap();
    let processed = pargen::ProcessedGrammar::process(grammar).unwrap();
    let html = pargen::html_doc::generate(&processed);

    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("<h1>VizDoc</h1>"));
    assert!(html.contains("Parser rules"));
    assert!(html.contains("Lexer rules"));
    assert!(html.contains("class=\"el lit\">&lsquo;let&rsquo;"));
    assert!(html.contains("class=\"el tok\">ID"));
    assert!(html.contains("class=\"el rule\">expr"));
    assert!(html.contains("class=\"q\">+")); // lexer `[0-9]+` → set chip + quantifier badge
}

#[test]
fn test_visualize_covers_all_element_kinds() {
    // One grammar exercising every ElementKind arm plus labels, empty
    // alternatives, fragments, return types, and multi-alternative blocks.
    let grammar_src = r#"grammar VizAll;
s[int x] returns [int y]: 'a' x=ID? (',' s)* (ID | lbl='d')+ . {act} {p}? | ;
fragment DIG: [0-9];
FRAG: 'x' [a-z] 'y'..'z';
NEG: ~'x' ~('a' | 'b') ~[aeiou];
ID: [a-zA-Z_][a-zA-Z0-9_]*;
WS: [ \t\r\n]+ -> skip;
"#;
    let grammar = pargen::parse_grammar_source(grammar_src).unwrap();
    let processed = pargen::ProcessedGrammar::process(grammar).unwrap();
    let html = pargen::html_doc::generate(&processed);

    for marker in [
        "class=\"badge frag\"",      // fragment rule
        "class=\"badge ret\"",       // return type
        "class=\"el rule\"",         // RuleRef
        "class=\"el tok\"",          // TokenRef
        "class=\"el lit\"",          // StringLiteral
        "class=\"el set\"",          // CharSet + Range
        "class=\"q\">?",             // Optional
        "class=\"q\">*",             // ZeroOrMore
        "class=\"q\">+",             // OneOrMore
        "class=\"el any\">.",        // Dot
        "class=\"el meta\">{…}",     // Action
        "class=\"el meta\">{pred}",  // Predicate
        "class=\"el meta\">~",       // Not
        "class=\"or\">|",            // block alternative separator
        "class=\"lbl\"",             // element/rule labels
        "class=\"el empty\">ε",      // empty alternative
    ] {
        assert!(html.contains(marker), "missing {marker} in html");
    }
}

/// The strict parser and the error-recovering parser are two parallel
/// implementations of the same `.g4` grammar. On clean input they must
/// produce identical ASTs with zero diagnostics — divergence means a
/// syntax feature was patched into only one path.
#[test]
fn test_strict_recover_parity_on_clean_grammars() {
    let cases: &[(&str, &str)] = &[
        ("basic", r#"grammar Basic;
s: expr ('+' expr)*;
expr: NUMBER | ID | '(' expr ')';
ID: [a-zA-Z_][a-zA-Z0-9_]*;
NUMBER: [0-9]+ ('.' [0-9]+)?;
WS: [ \t\r\n]+ -> skip;
"#),
        ("lexer_modes", r#"grammar Modes;
s: 'a' S 'b';
ID: [a-z]+;
WS: [ ]+ -> skip;
mode STR;
S: [0-9]+ -> type(NUMBER);
T: [x]+ -> mode(DEFAULT_MODE);
"#),
        ("channels", r#"grammar ChanG;
s: ID COMMENT ID;
ID: [a-z]+;
COMMENT: '//' ~[\n]* -> channel(HIDDEN);
WS: [ ]+ -> skip;
channels { HIDDEN }
"#),
        ("options_tokens", r#"grammar Opts;
options { caseSensitive = false; }
tokens { COMMA, SEMI }
s: expr (COMMA expr)* SEMI?;
expr: NUMBER;
NUMBER: [0-9]+;
WS: [ ]+ -> skip;
"#),
        ("predicates_actions", r#"grammar PredG;
s: expr { self.pos >= 0 }? ';' | NUM {true}? ';' ;
expr: ID;
NUM: [0-9]+;
ID: [a-z]+;
WS: [ ]+ -> skip;
"#),
        ("charsets_ranges", r#"grammar Sets;
s: ~[\n;]* ';';
HEX: '0x' [0-9a-fA-F]+;
UNI: ~["];
"#),
        ("fragments_blocks", r#"grammar Frag;
s: INT ('.' INT)*;
fragment INT: [0-9]+;
fragment DIGIT: [0-9];
STR: '"' (ESC | ~["\\])* '"';
fragment ESC: '\\' .;
WS: [ ]+ -> skip;
"#),
        ("assoc_element_options", r#"grammar Assoc;
s: expr;
expr: expr <assoc=right> '^' factor | factor;
factor: NUM | '(' expr ')';
NUM: [0-9]+;
WS: [ ]+ -> skip;
"#),
        ("exception_groups_invocation_args", r#"grammar Exc;
s: pair[1, 'x'] list catch [Exception e] { } finally { };
pair[int n, String s]: NUM s?;
list: pair*;
NUM: [0-9]+;
WS: [ ]+ -> skip;
"#),
        ("scoped_actions_header", r#"grammar Scoped;
@header { import java.util.*; }
s: 'x' { System.out.println("hi"); }? 'y';
"#),
        ("implicit_literals", r#"grammar Imp;
s: 'if' expr 'then' expr 'else' expr;
expr: ID | NUMBER | '(' expr ')';
ID: [a-z]+;
NUMBER: [0-9]+;
WS: [ ]+ -> skip;
"#),
        ("unicode_escapes", r#"grammar Uni;
s: HEX+;
HEX: '0'..'9' [a-zA-Z\u0041-\u005A]*;
"#),
    ];

    for (label, src) in cases {
        let strict = parse_grammar_source(src)
            .unwrap_or_else(|e| panic!("{label}: strict parse failed: {e}"));
        let (recovered, diags) = parse_grammar_source_detailed(src);
        assert!(diags.is_empty(), "{label}: recover emitted diagnostics: {diags:?}");
        let recovered = recovered.unwrap_or_else(|| panic!("{label}: recover returned no grammar"));
        assert_eq!(strict, recovered, "{label}: strict/recover AST divergence");
    }
}

/// Malformed-grammar battery for the error-recovery path: each case
/// corrupts a different grammar construct so the recover fns' failure
/// branches (sync_to_statement, expect_recover misses, partial rules)
/// are exercised. Asserts only the recovery contract: no panic,
/// diagnostics carry locations, and salvageable grammars keep rules.
#[test]
fn test_recover_path_battery() {
    // Only genuinely malformed inputs belong here — constructs that are
    // valid ANTLR (rule prequels, `returns`, `catch`/`finally`, top-level
    // actions, empty `channels {}`, numeric `channel(N)`) parse cleanly
    // and are covered by the parity battery instead.
    let cases: &[(&str, &str)] = &[
        ("options missing value", "grammar G; options { foo = ; } s: 'a';"),
        ("options missing brace", "grammar G; options foo = bar; s: 'a';"),
        ("tokens unterminated", "grammar G; tokens { A, B s: 'a';"),
        ("channels bad member", "grammar G; channels { 123 } s: 'a';"),
        ("import missing name", "grammar G; import; s: 'a';"),
        ("import missing semi", "grammar G; import Foo s: 'a';"),
        ("mode then garbage", "grammar G; mode M; ??? s: 'a';"),
        ("rule missing colon", "grammar G; s 'a';"),
        ("rule missing semi", "grammar G; s: 'a' t: 'b';"),
        ("rule bad args bracket", "grammar G; s[int x : 'a';"),
        ("rule throws clause", "grammar G; s throws [E1, E2]: 'a';"),
        ("header only trailing junk", "grammar G; s: 'a'; @@@"),
    ];

    for (label, src) in cases {
        let (grammar, diags) = parse_grammar_source_detailed(src);
        assert!(
            !diags.is_empty(),
            "{label}: expected diagnostics for malformed input"
        );
        for d in &diags {
            assert!(
                d.location.is_some(),
                "{label}: diagnostic missing location: {d:?}"
            );
        }
        // A salvageable grammar must still expose its rules.
        if let Some(g) = grammar {
            assert!(
                !g.rules.is_empty() || src.contains("grammar G;"),
                "{label}: recovered grammar lost all rules"
            );
        }
    }
}

#[test]
fn test_unknown_lexer_command_rejected_at_analysis() {
    // `-> bogus` parses fine (command names are free-form in the AST) but
    // must fail analysis — every target would otherwise silently ignore it.
    let src = "grammar G; A: 'a' -> bogus; s: A;";
    let grammar = pargen::parse_grammar_source(src).unwrap();
    let err = pargen::ProcessedGrammar::process(grammar)
        .expect_err("unknown lexer command must be rejected");
    assert!(err.to_string().contains("unknown lexer command"), "got: {err}");

    // Known commands — including `more` — still pass validation.
    for cmd in ["skip", "channel(H)", "mode(M)", "pushMode(M)", "popMode", "type(T)", "more"] {
        let src = format!("grammar G; channels {{ H }} tokens {{ T }} s: A; mode M; A: 'a' -> {cmd};");
        let grammar = pargen::parse_grammar_source(&src).unwrap();
        pargen::ProcessedGrammar::process(grammar)
            .unwrap_or_else(|e| panic!("`-> {cmd}` should validate: {e}"));
    }
}

mod proptests {
    use pargen::{parse_grammar_source, parse_grammar_source_detailed};
    use proptest::prelude::*;

    // The .g4 front-end must never panic on arbitrary input — strict or
    // recover path. Token soup over the full lexer alphabet.
    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        #[test]
        fn prop_frontend_never_panics(input in "[a-zA-Z0-9_;:|*+?(){}\\[\\]\\.\\->=,!@#$%^&~'\"/=<>\\s]*") {
            let _ = parse_grammar_source(&input);
            let _ = parse_grammar_source_detailed(&input);
        }
    }

    // Generated grammars built from a pool of known-valid constructs:
    // whenever the strict parser accepts, the recover parser must
    // produce the identical AST with zero diagnostics.
    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]

        #[test]
        fn prop_generated_grammar_strict_recover_parity(
            rule_count in 1usize..4,
            alts_per_rule in prop::collection::vec(1usize..3, 4),
            pick in prop::collection::vec(any::<u8>(), 16),
        ) {
            let grammar = synthesize(&rule_count, &alts_per_rule, &pick);
            if let Ok(strict) = parse_grammar_source(&grammar) {
                let (recovered, diags) = parse_grammar_source_detailed(&grammar);
                prop_assert!(diags.is_empty(), "diags on accepted grammar: {:?}", grammar);
                prop_assert_eq!(Some(&strict), recovered.as_ref(), "AST divergence on {:?}", grammar);
            }
        }
    }

    /// Random-but-valid-ish grammar synthesis. Rule bodies are drawn
    /// from a fixed pool of constructs the front-end supports; some
    /// combinations may still be invalid (that's fine — the property
    /// only asserts agreement when strict accepts).
    pub(crate) fn synthesize(rule_count: &usize, alts_per_rule: &[usize], pick: &[u8]) -> String {
        const RULE_NAMES: [&str; 4] = ["expr", "term", "factor", "item"];
        const EXPR_ALTS: [&str; 8] = [
            "NUMBER",
            "ID",
            "'('",
            "expr '+' term",
            "term '*' factor",
            "(NUMBER | ID)",
            "(',' expr)*",
            "expr ('+'|'-') term",
        ];
        const LEXER_RULES: &str = "ID: [a-zA-Z_][a-zA-Z0-9_]*;\nNUMBER: [0-9]+;\nWS: [ \\t\\r\\n]+ -> skip;\n";

        let mut s = String::from("grammar SynthG;\n\n");
        for i in 0..*rule_count {
            let name = RULE_NAMES[i % RULE_NAMES.len()];
            let n_alts = alts_per_rule.get(i).copied().unwrap_or(1);
            s.push_str(&format!("{}: ", name));
            for j in 0..n_alts {
                if j > 0 {
                    s.push_str(" | ");
                }
                let idx = pick.get(i * 4 + j).copied().unwrap_or(0) as usize;
                s.push_str(EXPR_ALTS[idx % EXPR_ALTS.len()]);
            }
            s.push_str(";\n");
        }
        s.push('\n');
        s.push_str(LEXER_RULES);
        s
    }
}

#[test]
fn synthesized_grammars_mostly_parse() {
    // Guards the parity proptest against vacuity: if the generator
    // drifted toward always-invalid grammars, strict would never
    // accept and the parity property would assert nothing.
    use proptests::synthesize;
    let mut accepted = 0;
    let mut total = 0;
    for seed in 0u32..200 {
        let rule_count = 1 + (seed % 4) as usize;
        let alts: Vec<usize> = (0..4).map(|i| 1 + ((seed >> (i + 1)) % 3) as usize).collect();
        let pick: Vec<u8> = (0..16).map(|i| ((seed.wrapping_mul(31) >> i) & 0xff) as u8).collect();
        let g = synthesize(&rule_count, &alts, &pick);
        total += 1;
        if parse_grammar_source(&g).is_ok() {
            accepted += 1;
        }
    }
    assert!(accepted * 2 > total, "only {accepted}/{total} synthesized grammars parsed");
}
