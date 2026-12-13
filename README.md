# pargen

[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](https://github.com/yingkitw/pargen/blob/main/Cargo.toml)
[![Rust](https://img.shields.io/badge/rust-1.85%2B-orange.svg)](https://www.rust-lang.org)
[![Edition](https://img.shields.io/badge/edition-2024-orange.svg)](https://doc.rust-lang.org/edition-guide/editions/overview.html)
[![GitHub](https://img.shields.io/badge/github-yingkitw%2Fpargen-181717.svg?logo=github)](https://github.com/yingkitw/pargen)

A parser generator that speaks ANTLR4 `.g4` grammar syntax and emits **standalone, runtime-free parsers** for Rust, Go, TypeScript, Python, Java, C, C++, and Tree-sitter — from a single Rust binary.

## Why pargen

You already have `.g4` grammars. The usual options are painful: ANTLR4 drags a Java toolchain and a per-language runtime into every build; Tree-sitter needs its own `grammar.js` DSL and C runtime; LALRPOP and Pest lock you into Rust.

**pargen lets you keep your `.g4` files and ship parsers anywhere — no Java, no ANTLR runtime, no generated-code dependencies.**

- **One grammar, eight targets** — write once, generate Rust *and* Go *and* TypeScript *and* Python *and* Java *and* C *and* C++ *and* a Tree-sitter `grammar.js` for editor tooling
- **Self-contained output** — generated files have zero dependencies on pargen or ANTLR; drop them into any project and they compile
- **Real lexer engine** — backtracking matchers, longest-match dispatch, lexer modes, fragments, `~` complements, implicit literals
- **Real parser engine** — ordered-alternative backtracking, left-recursion elimination, FIRST/FOLLOW analysis
- **Single binary** — `cargo install pargen`, no JVM, no plugin ecosystem
- **MCP server** — `pargen-mcp` exposes grammar parsing/validation/generation to AI assistants over stdio

## How pargen compares

| | **pargen** | ANTLR4 | Tree-sitter | LALRPOP | Pest |
|---|---|---|---|---|---|
| Grammar format | `.g4` (ANTLR4) | `.g4` | `grammar.js` DSL | `.lalrpop` | `.pest` |
| Toolchain | Single Rust binary | Java + ANTLR jar | Node + tree-sitter CLI | Rust (`build.rs`) | Rust (proc macro) |
| Generated runtime | **None** | ANTLR runtime per target | tree-sitter C runtime | None | None |
| Targets from one grammar | **8** (incl. tree-sitter export) | Many (each needs runtime) | 1 grammar → many bindings | Rust only | Rust only |
| Reuses existing `.g4` files | **Yes** | Yes (it is the source) | No — rewrite required | No | No |
| Incremental / error-tolerant parsing | No (batch) | No (batch) | **Yes** (GLR, designed for editors) | No | No |
| Semantic predicates | Detected, reported (no-op at runtime) | Enforced via target-language code | N/A | Yes | Yes |
| Best for | Shipping `.g4`-compatible parsers to any language | Full ANTLR4 feature parity | IDE/editor syntax highlighting | Rust-only parser development | Rust-only parser development |

**Choose pargen when** you have `.g4` grammars and need parsers in languages ANTLR can't easily reach — or want to avoid the ANTLR runtime entirely. **Choose ANTLR4** when you need its full feature set (semantic predicates, channels) and don't mind the JVM. **Choose Tree-sitter** when the parser's job is live, incremental editor highlighting rather than batch compilation. **Choose LALRPOP/Pest** for greenfield Rust-only projects.

## Quickstart

```bash
# 1. Install
cargo install --path .   # from a checkout (or `cargo install pargen` once published)

# 2. Write (or reuse) a grammar
cat > calc.g4 <<'EOF'
grammar Calc;

expr: term (('+' | '-') term)*;
term: factor (('*' | '/') factor)*;
factor: NUMBER | '(' expr ')';

NUMBER: [0-9]+;
WS: [ \t\r\n]+ -> skip;
EOF

# 3. Generate — one command per target
pargen generate -g calc.g4 -l rust -o src/
pargen generate -g calc.g4 -l typescript -o src/
pargen generate -g calc.g4 -l treesitter -o src/

# 4. Use it — Rust
```

```rust
// src/calc_parser.rs (generated)
let tree = calc_parser::parse_input("1 + 2 * (3 - 4)")?;
```

Every imperative target exposes the same one-call entry point:

| Rust | Go | TypeScript | Python | Java | C++ | C |
|------|----|-----------|--------|------|-----|---|
| `parse_input(input)` | `ParseCalc(input)` | `parseCalc(input)` | `parse_calc(input)` | `CalcParser.parseInput(input)` | `CalcParser::parseInput(input)` | `calc_parse_input(input)` |

Or drive the two-step API yourself (lexer → parser) when you need the token
stream — see [Using Generated Parsers](#using-generated-parsers) below.

```bash
# Validate a grammar without generating
pargen check -g calc.g4

# Scaffold a new grammar project
pargen init -n MyGrammar -o ./myproject
```

## Features

- **ANTLR4-compatible grammar syntax** — Use existing `.g4` grammar files
- **Multi-language code generation** — Generate parsers in 8 target languages
- **Tree-sitter export** — Emit `grammar.js` for editor tooling
- **No runtime dependencies** — Generated parsers are self-contained
- **Semantic analysis** — First/follow sets, left-recursion elimination
- **Structured errors** — Source locations on lexer/parser failures
- **Error recovery & multi-error reporting** — Continues parsing past errors and reports every diagnostic at once
- **Lexer modes** — `mode NAME;` blocks (default + named) with `pushMode` / `popMode` / `mode` commands
- **Visitor / listener** — Rust target emits `<Name>Visitor` / `<Name>Listener` traits plus `walk_*` tree-walkers
- **MCP server** — `pargen-mcp` binary with 6 tools for AI integration
- **Structured logging** — `tracing`-based output with `RUST_LOG` support

## Supported Target Languages

| Language | Status | Output file |
|---|---|---|
| Rust | Supported | `{name}_parser.rs` |
| Go | Supported | `{name}_parser.go` |
| TypeScript | Supported | `{name}_parser.ts` |
| Python | Supported | `{name}_parser.py` |
| Java | Supported | `{name}_parser.java` |
| C | Supported | `{name}_parser.h` |
| C++ | Supported | `{name}_parser.hpp` |
| Tree-sitter | Supported | `{name}_parser.js` |

> The C and C++ targets emit a single header-only file (`*.h` / `*.hpp`) containing both the lexer and the parser. Tree-sitter output is a `grammar.js` module (the file is named `{name}_parser.js`).

## Installation

```bash
cargo install --path .      # from a checkout
```

## CLI Reference

```bash
pargen generate -g grammar.g4 -l <lang> -o output/ [--lib dir]...   # lang: rust, go, typescript, python, java, c, cpp, treesitter — or comma list / `all`
pargen visualize -g grammar.g4 -o docs/                                # self-contained HTML grammar browser
pargen check -g grammar.g4 [--lib dir]...                          # validate without generating
pargen parse -g grammar.g4 -f input.txt [--lang rust|python] [--format tree|tokens|json] [--lib dir]...  # parse text (rust needs rustc; python needs python3)
pargen init -n MyGrammar -o ./myproject             # scaffold a new grammar
pargen-mcp                                          # MCP server (stdio) for AI assistants
```

`--lib <dir>` (repeatable) adds grammar search paths for `import`/`tokenVocab`
dependencies — the equivalent of ANTLR's `-lib`. Deps are looked up next to the
grammar first, then in each `--lib` dir; `.tokens` vocab files are supported.

## Architecture

```
.g4 → Lexer → Parser → AST → Analysis → CodeGen → output
```

See [ARCHITECTURE.md](ARCHITECTURE.md) for module layout and extension points.

## Development

```bash
cargo build
cargo test          # 309 tests

# `default-run = "pargen"` is set, so bare `cargo run --` works; use
# `--bin pargen-mcp` for the MCP server.
RUST_LOG=debug cargo run -- generate -g path/to/grammar.g4 -l rust -o output/
```

## Error Recovery

Both the lexer and parser report multiple diagnostics at once instead of
stopping at the first error. The CLI `check` and `generate` commands print
every diagnostic with its `severity: line:column: message` and any
attached `note`. Internally:

- `G4Lexer::tokenize_recover()` returns `(Vec<G4Token>, Vec<Diagnostic>)`
- `G4Parser::parse_recover()` returns `(Option<Grammar>, Vec<Diagnostic>)`
- `pargen::parse_grammar_source_detailed(source)` ties both together and
  returns `(Option<Grammar>, Vec<Diagnostic>)`. The grammar is `None` only
  if even the header (`grammar X;`) failed to parse.

This makes authoring grammars much faster — fix several errors at once
instead of one per re-run.

## Lexer Modes

`pargen` understands ANTLR4's `mode` syntax for context-sensitive
lexing. Rules declared after a `mode NAME;` header belong to that mode;
the default mode is implicit and contains rules that appear before any
mode declaration or are not inside a mode block.

```antlr
grammar Json;

start: value;

STRING: '"' -> pushMode(STRING) ;
NUMBER: [0-9]+ ;
WS: [ \t\r\n]+ -> skip ;

mode STRING;
CONTENT: ~'"'+ ;
END: '"' -> popMode ;
```

The Rust target emits a `LexerMode` enum, a `mode` field on the lexer,
and per-mode dispatch functions. `pushMode(NAME)`, `popMode`, and
`mode(NAME)` lexer commands translate to assignments that update the
mode state after a token matches. Call `Grammar::lexer_modes()` to list
all modes declared in a grammar (always including `DEFAULT_MODE`).

All imperative targets implement the mode stack (`pushMode`/`popMode`/
`mode`) at runtime.

## Using Generated Parsers

Every target emits the same two-step runtime API plus a one-call
convenience wrapper:

| Step | Rust | Go | TypeScript | Python | Java | C++ | C |
|------|------|----|-----------|--------|------|-----|---|
| Lex | `XLexer::new(input).tokenize()` | `NewXLexer(input).Tokenize()` | `new XLexer(input).tokenize()` | `XLexer(input).tokenize()` | `new XLexer(input).tokenize()` | `XLexer(input).tokenize()` | `x_lexer_tokenize(&lx, &n)` |
| Parse | `XParser::new(tokens).parse()` | `NewXParser(tokens).Parse()` | `new XParser(tokens).parse()` | `XParser(tokens).parse()` | `new XParser(tokens).parse()` | `XParser(tokens).parse()` | `x_parser_parse(&p)` |
| **One call** | `parse_input(input)` | `ParseX(input)` | `parseX(input)` | `parse_x(input)` | `XParser.parseInput(input)` | `XParser::parseInput(input)` | `x_parse_input(input)` |

The one-call form runs the lexer then the parser and returns the CST
root (or the target's error type — `Result`/`error`/throw/`NULL`).
Rust's `ParseError` gained a `LexError` variant so lexer failures
surface through the same `Result`. The C form frees the token array
after parsing (nodes copy token text); callers still own the returned
`XNode*` and must `x_node_free` it.

## Visitors and Listeners (Rust target)

The Rust target emits two tree-walker traits over the generated `<Name>Node`
CST, plus traversal functions:

```rust
pub trait CalculatorVisitor {
    fn visit_expr(&mut self, _node: &CalculatorNode) {}
    fn visit_token(&mut self, _node: &CalculatorNode) {}
}

pub trait CalculatorListener {
    fn enter_expr(&mut self, _node: &CalculatorNode) {}
    fn exit_expr(&mut self, _node: &CalculatorNode) {}
    fn visit_token(&mut self, _node: &CalculatorNode) {}
}
```

- `walk_calculator(visitor, &node)` — visitor DFS; calls `visit_<rule>` *before* recursing.
- `walk_calculator_listen(listener, &node)` — listener DFS; brackets children between `enter_<rule>` and `exit_<rule>`.

All trait methods have no-op defaults, so you override only what you need.
The walkers accept trait objects (`?Sized` bound), so `Box<dyn Visitor>` works.

```rust
struct PrintDots;
impl CalculatorVisitor for PrintDots {
    fn visit_expr(&mut self, n: &CalculatorNode) {
        println!("[expr with {} children]", match n {
            CalculatorNode::expr { children } => children.len(),
            _ => 0,
        });
    }
}
let tree = parser.parse_expr()?;
walk_calculator(&mut PrintDots, &tree);
```

> **Rust target only.** The other 7 targets emit language-idiomatic ASTs
> without a typed CST enum root, so the same machinery does not translate
> cleanly yet.

## License

Apache-2.0
