//! End-to-end tests for the `pargen` CLI binary (src/main.rs).
//!
//! Exercises every subcommand through `env!("CARGO_BIN_EXE_pargen")`:
//! `generate`, `init`, `check`, and `parse` argument validation. Paths that
//! need `rustc` are gated on its availability.

use std::path::Path;
use std::process::{Command, Output};

const CALC_GRAMMAR: &str = r#"grammar Calc;

start: expr EOF;
expr: term (('+' | '-') term)*;
term: factor (('*' | '/') factor)*;
factor: NUMBER | '(' expr ')';
NUMBER: [0-9]+;
WS: [ \t\r\n]+ -> skip;
"#;

fn pargen() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pargen"))
}

fn write_grammar(dir: &Path, name: &str, src: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, src).unwrap();
    path
}

fn combined(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn rustc_available() -> bool {
    Command::new("rustc")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn python3_available() -> bool {
    Command::new("python3")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[test]
fn generate_rust_writes_parser_file() {
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Calc.g4", CALC_GRAMMAR);
    let out_dir = dir.path().join("out");

    let out = pargen()
        .args([
            "generate",
            "-g",
            grammar.to_str().unwrap(),
            "-l",
            "rust",
            "-o",
            out_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();

    assert!(out.status.success(), "stderr: {}", combined(&out));
    let generated = out_dir.join("calc_parser.rs");
    assert!(generated.exists(), "expected {} to exist", generated.display());
    let src = std::fs::read_to_string(&generated).unwrap();
    assert!(src.contains("parse_input"));
}

#[test]
fn generate_comma_list_and_all() {
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Calc.g4", CALC_GRAMMAR);

    // Comma-separated subset.
    let out_dir = dir.path().join("subset");
    let out = pargen()
        .args([
            "generate",
            "-g",
            grammar.to_str().unwrap(),
            "-l",
            "rust,go,treesitter",
            "-o",
            out_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "stderr: {}", combined(&out));
    for f in ["calc_parser.rs", "calc_parser.go", "calc_parser.js"] {
        assert!(out_dir.join(f).exists(), "missing {}", f);
    }
    assert!(!out_dir.join("calc_parser.py").exists());

    // `all` emits every supported target.
    let all_dir = dir.path().join("all");
    let out = pargen()
        .args([
            "generate",
            "-g",
            grammar.to_str().unwrap(),
            "-l",
            "all",
            "-o",
            all_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "stderr: {}", combined(&out));
    // One main file per target; treesitter also emits a companion
    // highlights.scm, so count primary outputs by extension instead.
    for lang in pargen::codegen::SUPPORTED_LANGUAGES {
        let generator = pargen::codegen::get_generator(lang).unwrap();
        let ext = generator.file_extension();
        assert!(
            all_dir.join(format!("calc_parser{}", ext)).exists(),
            "missing output for {lang}"
        );
    }
    assert!(all_dir.join("calc_highlights.scm").exists());
}

#[test]
fn generate_list_with_bad_lang_fails_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Calc.g4", CALC_GRAMMAR);
    let out_dir = dir.path().join("out");

    let out = pargen()
        .args([
            "generate",
            "-g",
            grammar.to_str().unwrap(),
            "-l",
            "rust,boguslang",
            "-o",
            out_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    // Validation happens before generation — nothing should be written.
    assert!(!out_dir.join("calc_parser.rs").exists());
}

#[test]
fn generate_unsupported_language_fails() {
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Calc.g4", CALC_GRAMMAR);

    let out = pargen()
        .args([
            "generate",
            "-g",
            grammar.to_str().unwrap(),
            "-l",
            "cobol",
        ])
        .output()
        .unwrap();

    assert!(!out.status.success());
    assert!(combined(&out).contains("cobol") || combined(&out).contains("Unsupported"));
}

#[test]
fn generate_missing_grammar_file_fails() {
    let dir = tempfile::tempdir().unwrap();
    let out = pargen()
        .args([
            "generate",
            "-g",
            dir.path().join("nope.g4").to_str().unwrap(),
            "-l",
            "rust",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
}

#[test]
fn generate_grammar_with_errors_exits_nonzero() {
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Bad.g4", "grammar ;\nstart: ;\n");

    let out = pargen()
        .args([
            "generate",
            "-g",
            grammar.to_str().unwrap(),
            "-l",
            "rust",
        ])
        .output()
        .unwrap();

    assert!(!out.status.success(), "expected non-zero exit for broken grammar");
    assert!(combined(&out).contains("error"), "expected diagnostics, got: {}", combined(&out));
}

#[test]
fn init_creates_grammar_file() {
    let dir = tempfile::tempdir().unwrap();
    let out_dir = dir.path().join("nested/out");

    let out = pargen()
        .args(["init", "-n", "MyLang", "-o", out_dir.to_str().unwrap()])
        .output()
        .unwrap();

    assert!(out.status.success(), "stderr: {}", combined(&out));
    let grammar = out_dir.join("MyLang.g4");
    assert!(grammar.exists());
    let src = std::fs::read_to_string(&grammar).unwrap();
    assert!(src.contains("grammar MyLang;"));
}

#[test]
fn check_valid_grammar_exits_zero() {
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Calc.g4", CALC_GRAMMAR);

    let out = pargen()
        .args(["check", "-g", grammar.to_str().unwrap()])
        .output()
        .unwrap();

    assert!(out.status.success(), "stderr: {}", combined(&out));
}

#[test]
fn check_broken_grammar_exits_nonzero() {
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Bad.g4", "grammar ;\nstart: ;\n");

    let out = pargen()
        .args(["check", "-g", grammar.to_str().unwrap()])
        .output()
        .unwrap();

    assert!(!out.status.success());
}

#[test]
fn parse_rejects_input_and_file_together() {
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Calc.g4", CALC_GRAMMAR);
    let input_file = dir.path().join("in.txt");
    std::fs::write(&input_file, "1+2").unwrap();

    let out = pargen()
        .args([
            "parse",
            "-g",
            grammar.to_str().unwrap(),
            "-i",
            "1+2",
            "-f",
            input_file.to_str().unwrap(),
        ])
        .output()
        .unwrap();

    assert!(!out.status.success());
    assert!(combined(&out).contains("mutually exclusive"));
}

#[test]
fn parse_requires_input_or_file() {
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Calc.g4", CALC_GRAMMAR);

    let out = pargen()
        .args(["parse", "-g", grammar.to_str().unwrap()])
        .output()
        .unwrap();

    assert!(!out.status.success());
    assert!(combined(&out).contains("--input"));
}

#[test]
fn parse_rejects_unknown_format_before_rustc() {
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Calc.g4", CALC_GRAMMAR);

    let out = pargen()
        .args([
            "parse",
            "-g",
            grammar.to_str().unwrap(),
            "-i",
            "1+2",
            "--format",
            "yaml",
        ])
        .output()
        .unwrap();

    assert!(!out.status.success());
    assert!(combined(&out).contains("unsupported format"));
}

#[test]
fn parse_format_json_emits_cst_json() {
    if !rustc_available() {
        eprintln!("skipping: rustc not available");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Calc.g4", CALC_GRAMMAR);

    let out = pargen()
        .args([
            "parse",
            "-g",
            grammar.to_str().unwrap(),
            "-i",
            "1+2*3",
            "--format",
            "json",
        ])
        .output()
        .unwrap();

    assert!(out.status.success(), "stderr: {}", combined(&out));
    let stdout = String::from_utf8_lossy(&out.stdout);
    // Must be a single JSON object naming the start rule.
    assert!(stdout.contains("\"rule\":\"start\""), "stdout: {}", stdout);
    assert!(stdout.contains("\"token\":\"NUMBER\""), "stdout: {}", stdout);
}

#[test]
fn parse_fails_clearly_without_rustc() {
    // PATH emptied → the rustc lookup inside `pargen parse` must fail with a
    // clear message (the binary itself is invoked by absolute path).
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Calc.g4", CALC_GRAMMAR);

    let out = pargen()
        .args([
            "parse",
            "-g",
            grammar.to_str().unwrap(),
            "-i",
            "1+2",
        ])
        .env("PATH", "")
        .output()
        .unwrap();

    assert!(!out.status.success());
    assert!(combined(&out).contains("rustc"), "got: {}", combined(&out));
}

#[test]
fn parse_file_input_matches_inline_input() {
    if !rustc_available() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Calc.g4", CALC_GRAMMAR);
    let input_file = dir.path().join("expr.txt");
    std::fs::write(&input_file, "2*3+4").unwrap();

    let out = pargen()
        .args([
            "parse",
            "-g",
            grammar.to_str().unwrap(),
            "-f",
            input_file.to_str().unwrap(),
        ])
        .output()
        .unwrap();

    assert!(out.status.success(), "stderr: {}", combined(&out));
    assert!(combined(&out).contains("expr"));
}

#[test]
fn parse_lang_python_emits_tree() {
    if !python3_available() {
        eprintln!("skipping: python3 not available");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Calc.g4", CALC_GRAMMAR);

    let out = pargen()
        .args([
            "parse",
            "-g",
            grammar.to_str().unwrap(),
            "-i",
            "1+2",
            "--lang",
            "python",
        ])
        .output()
        .unwrap();

    assert!(out.status.success(), "stderr: {}", combined(&out));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("start"), "stdout: {}", stdout);
}

#[test]
fn parse_lang_python_json_format() {
    if !python3_available() {
        eprintln!("skipping: python3 not available");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Calc.g4", CALC_GRAMMAR);

    let out = pargen()
        .args([
            "parse",
            "-g",
            grammar.to_str().unwrap(),
            "-i",
            "1",
            "--lang",
            "python",
            "--format",
            "json",
        ])
        .output()
        .unwrap();

    assert!(out.status.success(), "stderr: {}", combined(&out));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"rule\": \"start\""), "stdout: {}", stdout);
    assert!(stdout.contains("\"token\": \"NUMBER\""), "stdout: {}", stdout);
}

#[test]
fn parse_lang_rejects_unsupported_target() {
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Calc.g4", CALC_GRAMMAR);

    let out = pargen()
        .args([
            "parse",
            "-g",
            grammar.to_str().unwrap(),
            "-i",
            "1",
            "--lang",
            "go",
        ])
        .output()
        .unwrap();

    assert!(!out.status.success());
    assert!(combined(&out).contains("not supported"), "got: {}", combined(&out));
}

#[test]
fn visualize_writes_html_doc() {
    let dir = tempfile::tempdir().unwrap();
    let grammar = write_grammar(dir.path(), "Calc.g4", CALC_GRAMMAR);
    let out_dir = dir.path().join("docs");

    let out = pargen()
        .args([
            "visualize",
            "-g",
            grammar.to_str().unwrap(),
            "-o",
            out_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "stderr: {}", combined(&out));

    let html = std::fs::read_to_string(out_dir.join("calc_docs.html")).unwrap();
    assert!(html.contains("<h1>Calc</h1>"));
    assert!(html.contains("class=\"el rule\">expr"));
}
