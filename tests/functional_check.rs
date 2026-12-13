//! Functional check: compile AND run a generated parser in each target
//! language, asserting it accepts valid input and rejects invalid input.
//! `compile_check.rs` proves the output compiles; this proves it works.
//! Each target skips silently when its toolchain is absent.

use std::path::{Path, PathBuf};
use std::process::Command;

use pargen::{generate, parse_grammar_source};

const GRAMMAR: &str = r#"grammar Calc;

start: expr EOF;
expr: term (('+'|'-') term)*;
term: factor (('*'|'/') factor)*;
factor: NUMBER | '(' expr ')';
NUMBER: [0-9]+;
WS: [ \t\r\n]+ -> skip;
"#;

const VALID: &str = "1 + 2 * (3 - 4)";
const INVALID: &str = "1 +";

fn tool_on_path(tool: &str) -> bool {
    Command::new("which")
        .arg(tool)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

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

fn run(cmd: &mut Command) -> std::process::Output {
    cmd.output().expect("spawn")
}

/// Assert a built binary/driver accepts VALID and rejects INVALID.
fn assert_parses(bin: &Path, args_prefix: &[&str]) {
    let good = run(Command::new(bin).args(args_prefix).arg(VALID));
    assert!(
        good.status.success()
            && String::from_utf8_lossy(&good.stdout).contains("PARSE_OK"),
        "valid input rejected: {}",
        String::from_utf8_lossy(&good.stderr)
    );
    let bad = run(Command::new(bin).args(args_prefix).arg(INVALID));
    assert!(
        !bad.status.success()
            && String::from_utf8_lossy(&bad.stderr).contains("PARSE_ERR"),
        "invalid input accepted"
    );
}

fn gen_dir(dir: &Path, lang: &str) {
    let grammar = parse_grammar_source(GRAMMAR).unwrap();
    generate(grammar, lang, dir.to_str().unwrap()).unwrap();
}

#[test]
fn functional_python() {
    if !tool_on_path("python3") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    gen_dir(dir.path(), "python");
    std::fs::write(
        dir.path().join("drv.py"),
        r#"import sys
sys.path.insert(0, ".")
import calc_parser
try:
    calc_parser.parse_calc(sys.argv[1])
    print("PARSE_OK")
except Exception as e:
    print("PARSE_ERR", e, file=sys.stderr)
    sys.exit(1)
"#,
    )
    .unwrap();
    let drv = dir.path().join("drv.py");
    assert_parses(Path::new("python3"), &[drv.to_str().unwrap()]);
}

#[test]
fn functional_go() {
    if !tool_on_path("go") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let gendir = dir.path().join("gen");
    std::fs::create_dir(&gendir).unwrap();
    gen_dir(&gendir, "go");
    let drv = dir.path().join("drv");
    std::fs::create_dir(&drv).unwrap();
    std::fs::write(dir.path().join("go.mod"), "module fchk\n\ngo 1.21\n").unwrap();
    std::fs::write(
        drv.join("main.go"),
        r#"package main

import (
	"fmt"
	"os"

	calc "fchk/gen"
)

func main() {
	n, err := calc.ParseCalc(os.Args[1])
	if err != nil {
		fmt.Fprintln(os.Stderr, "PARSE_ERR", err)
		os.Exit(1)
	}
	_ = n
	fmt.Println("PARSE_OK")
}
"#,
    )
    .unwrap();
    let build = run(Command::new("go").args(["build", "-o", "fchk-bin", "./drv"]).current_dir(dir.path()));
    assert!(build.status.success(), "go build: {}", String::from_utf8_lossy(&build.stderr));
    assert_parses(&dir.path().join("fchk-bin"), &[]);
}

#[test]
fn functional_typescript() {
    let Some(tsc) = resolve_tool("tsc", "Version") else { return };
    if !tool_on_path("node") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    gen_dir(dir.path(), "typescript");
    std::fs::write(
        dir.path().join("drv.ts"),
        r#"declare const process: { argv: string[]; exit(code?: number): never };
import { parseCalc } from "./calc_parser";
try {
    parseCalc(process.argv[2]);
    console.log("PARSE_OK");
} catch (e) {
    console.error("PARSE_ERR", e);
    process.exit(1);
}
"#,
    )
    .unwrap();
    let out = dir.path().join("out");
    let c = run(Command::new(tsc)
        .args(["--outDir"])
        .arg(&out)
        .args(["--module", "commonjs", "--target", "es2020", "--skipLibCheck", "--esModuleInterop"])
        .arg(dir.path().join("calc_parser.ts"))
        .arg(dir.path().join("drv.ts")));
    assert!(c.status.success(), "tsc: {}", String::from_utf8_lossy(&c.stderr));
    // node out/drv.js <input> — argv[2] because argv[0]=node argv[1]=script
    let good = run(Command::new("node").arg(out.join("drv.js")).arg(VALID));
    assert!(good.status.success() && String::from_utf8_lossy(&good.stdout).contains("PARSE_OK"),
        "ts valid: {}", String::from_utf8_lossy(&good.stderr));
    let bad = run(Command::new("node").arg(out.join("drv.js")).arg(INVALID));
    assert!(!bad.status.success() && String::from_utf8_lossy(&bad.stderr).contains("PARSE_ERR"),
        "ts invalid accepted");
}

#[test]
fn functional_java() {
    if !tool_on_path("javac") || !tool_on_path("java") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    gen_dir(dir.path(), "java");
    // public class CalcParser must live in CalcParser.java
    std::fs::rename(
        dir.path().join("calc_parser.java"),
        dir.path().join("CalcParser.java"),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("Drv.java"),
        r#"public class Drv {
    public static void main(String[] args) {
        try {
            CalcParser.parseInput(args[0]);
            System.out.println("PARSE_OK");
        } catch (Exception e) {
            System.err.println("PARSE_ERR " + e);
            System.exit(1);
        }
    }
}
"#,
    )
    .unwrap();
    let classes = dir.path().join("classes");
    std::fs::create_dir(&classes).unwrap();
    let c = run(Command::new("javac")
        .args(["-d"])
        .arg(&classes)
        .arg(dir.path().join("CalcParser.java"))
        .arg(dir.path().join("Drv.java")));
    assert!(c.status.success(), "javac: {}", String::from_utf8_lossy(&c.stderr));
    let java = run(Command::new("java").args(["-cp"]).arg(&classes).arg("Drv").arg(VALID));
    assert!(java.status.success() && String::from_utf8_lossy(&java.stdout).contains("PARSE_OK"),
        "java valid: {}", String::from_utf8_lossy(&java.stderr));
    let bad = run(Command::new("java").args(["-cp"]).arg(&classes).arg("Drv").arg(INVALID));
    assert!(!bad.status.success() && String::from_utf8_lossy(&bad.stderr).contains("PARSE_ERR"),
        "java invalid accepted");
}

#[test]
fn functional_cpp() {
    if !tool_on_path("g++") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    gen_dir(dir.path(), "cpp");
    std::fs::write(
        dir.path().join("drv.cpp"),
        r#"#include "calc_parser.hpp"
#include <iostream>
int main(int argc, char** argv) {
    try {
        auto node = CalcParser::parseInput(argv[1]);
        (void)node;
        std::cout << "PARSE_OK\n";
        return 0;
    } catch (const std::exception& e) {
        std::cerr << "PARSE_ERR " << e.what() << "\n";
        return 1;
    }
}
"#,
    )
    .unwrap();
    let bin = dir.path().join("fchk-bin");
    let c = run(Command::new("g++")
        .args(["-std=c++17", "-I"])
        .arg(dir.path())
        .arg(dir.path().join("drv.cpp"))
        .arg("-o")
        .arg(&bin));
    assert!(c.status.success(), "g++: {}", String::from_utf8_lossy(&c.stderr));
    assert_parses(&bin, &[]);
}

#[test]
fn functional_c() {
    if !tool_on_path("gcc") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    gen_dir(dir.path(), "c");
    std::fs::write(
        dir.path().join("drv.c"),
        r#"#include "calc_parser.h"
#include <stdio.h>
int main(int argc, char** argv) {
    CalcNode* n = calc_parse_input(argv[1]);
    if (!n) {
        fprintf(stderr, "PARSE_ERR\n");
        return 1;
    }
    printf("PARSE_OK\n");
    return 0;
}
"#,
    )
    .unwrap();
    let bin = dir.path().join("fchk-bin");
    let c = run(Command::new("gcc")
        .args(["-std=c11", "-I"])
        .arg(dir.path())
        .arg(dir.path().join("drv.c"))
        .arg("-o")
        .arg(&bin));
    assert!(c.status.success(), "gcc: {}", String::from_utf8_lossy(&c.stderr));
    assert_parses(&bin, &[]);
}
