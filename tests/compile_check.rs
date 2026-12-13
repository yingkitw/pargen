//! Compile-check tests: generate a parser for a feature-rich grammar in
//! every target language and verify the emitted code compiles with the
//! real toolchain. Each test skips silently when the toolchain is not
//! installed.

use std::path::{Path, PathBuf};
use std::process::Command;

use pargen::{generate, parse_grammar_source};

/// Exercises lexer charsets/quantifiers/fragments/escapes, skip rules,
/// lexer modes, implicit literals, parser blocks, and common-first-token
/// alternatives (trial dispatch) — the paths most likely to emit
/// uncompilable code.
const GRAMMAR: &str = r#"grammar Ck;

prog: item* EOF;

item: expr ';' | ID '=' expr ';' | 'let' ID '=' expr ';';

expr: ID
    | NUMBER
    | STRING
    | '(' expr ')'
    | expr ',' expr
    | '-' expr
    | expr ('+'|'-'|'*'|'/') expr;

ID: [a-zA-Z_][a-zA-Z0-9_]*;
NUMBER: [0-9]+ ('.' [0-9]+)?;
fragment ESC: '\\' .;
STRING: '"' (ESC | ~["\\])* '"';
WS: [ \t\n\r]+ -> skip;
COMMENT: '//' ~[\n]* -> skip;

mode STR;
S: [a-z]+ -> mode(DEFAULT_MODE);
T: [0-9]+ -> type(NUMBER);
"#;

fn tool_on_path(tool: &str) -> bool {
    Command::new("which")
        .arg(tool)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Resolve `tool` to an absolute path, skipping PATH entries whose binary
/// doesn't respond to `--version` with output containing `marker`. Guards
/// against shadow binaries (e.g. a non-tsc `tsc` shim earlier on PATH).
fn resolve_tool(tool: &str, marker: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let cand = dir.join(tool);
        if !cand.is_file() {
            continue;
        }
        let ok = Command::new(&cand)
            .arg("--version")
            .output()
            .map(|o| {
                o.status.success()
                    && String::from_utf8_lossy(&o.stdout).contains(marker)
            })
            .unwrap_or(false);
        if ok {
            return Some(cand);
        }
    }
    None
}

/// Generate all targets into `dir`, returning (dir, generated file path).
fn generate_all(dir: &Path) -> Vec<(String, PathBuf)> {
    let grammar = parse_grammar_source(GRAMMAR).unwrap();
    let mut out = Vec::new();
    for lang in [
        "rust", "go", "typescript", "python", "java", "c", "cpp", "treesitter",
    ] {
        let sub = dir.join(lang);
        generate(grammar.clone(), lang, sub.to_str().unwrap()).unwrap();
        let file = std::fs::read_dir(&sub)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .find(|p| p.is_file())
            .expect("generated file");
        out.push((lang.to_string(), file));
    }
    out
}

fn run(cmd: &mut Command) -> bool {
    cmd.output().map(|o| o.status.success()).unwrap_or(false)
}

#[test]
fn compile_check_all_targets() {
    let dir = tempfile::tempdir().unwrap();
    let files = generate_all(dir.path());

    // Rust: standalone crate-type compile.
    if tool_on_path("rustc") {
        let (_, f) = files.iter().find(|(l, _)| l == "rust").unwrap();
        let out = dir.path().join("ck.rlib");
        assert!(
            run(Command::new("rustc")
                .args(["--edition", "2021", "--crate-type", "rlib"])
                .arg(f)
                .arg("-o")
                .arg(&out)),
            "rustc failed on generated Rust"
        );
    }

    // Go: needs a module context; `go build ./...` covers the generated package.
    if tool_on_path("go") {
        std::fs::write(dir.path().join("go.mod"), "module ckcheck\n\ngo 1.21\n").unwrap();
        assert!(run(Command::new("go").args(["build", "./..."]).current_dir(dir.path())));
    }

    // TypeScript: strict no-emit typecheck. `resolve_tool` skips shadow
    // binaries that fail `--version` (e.g. the cargo-bin `tsc` shim).
    if let Some(tsc) = resolve_tool("tsc", "Version") {
        let (_, f) = files.iter().find(|(l, _)| l == "typescript").unwrap();
        assert!(run(Command::new(tsc)
            .args(["--noEmit", "--strict", "--skipLibCheck", "--target", "es2020"])
            .arg(f)));
    }

    // Python: byte-compile.
    if tool_on_path("python3") {
        let (_, f) = files.iter().find(|(l, _)| l == "python").unwrap();
        assert!(run(Command::new("python3").args(["-m", "py_compile"]).arg(f)));
    }

    // Java: public class name must match the file name — rename.
    if tool_on_path("javac") {
        let (_, f) = files.iter().find(|(l, _)| l == "java").unwrap();
        let src = std::fs::read_to_string(f).unwrap();
        let class = src
            .split("public class ")
            .nth(1)
            .and_then(|s| s.split_whitespace().next())
            .expect("public class name");
        let renamed = f.with_file_name(format!("{class}.java"));
        std::fs::copy(f, &renamed).unwrap();
        let classes = dir.path().join("classes");
        std::fs::create_dir(&classes).unwrap();
        assert!(run(Command::new("javac")
            .args(["-d"])
            .arg(&classes)
            .arg(&renamed)));
    }

    // C: header-style output, force C mode.
    if tool_on_path("gcc") {
        let (_, f) = files.iter().find(|(l, _)| l == "c").unwrap();
        assert!(run(Command::new("gcc")
            .args(["-x", "c", "-std=c11", "-fsyntax-only", "-Wall"])
            .arg(f)));
    }

    // C++: header-style output, force C++ mode.
    if tool_on_path("g++") {
        let (_, f) = files.iter().find(|(l, _)| l == "cpp").unwrap();
        assert!(run(Command::new("g++")
            .args(["-x", "c++", "-std=c++17", "-fsyntax-only", "-Wall"])
            .arg(f)));
    }

    // Tree-sitter: grammar.js syntax check via node.
    if tool_on_path("node") {
        let (_, f) = files.iter().find(|(l, _)| l == "treesitter").unwrap();
        assert!(run(Command::new("node").args(["--check"]).arg(f)));
    }
}
