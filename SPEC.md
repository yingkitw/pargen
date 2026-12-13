# pargen — Specification

## Scope

`pargen` is a standalone parser generator that reads ANTLR4 grammar files (`.g4`) and emits self-contained parsers or Tree-sitter grammars. It targets developers who already have ANTLR4 grammars and want generated parsers without a Java runtime or ANTLR toolchain.

## Goals

1. **ANTLR4 grammar compatibility** — Accept standard `.g4` syntax for lexer and parser rules.
2. **Multi-target code generation** — Emit parsers in Rust, Go, TypeScript, Python, Java, C, C++, and Tree-sitter `grammar.js`.
3. **Zero runtime in generated code** — Generated parsers must not depend on `pargen` or ANTLR at runtime.
4. **Programmatic API** — Expose `parse_grammar_file`, `parse_grammar_source`, and `generate` for library use.
5. **MCP integration** — Provide a `pargen-mcp` binary for AI tooling (parse, validate, generate, inspect).

## Non-Goals

- Full ANTLR4 feature parity. Specifically: `{ ... }` *actions* are still no-ops in generated parsers (only `{ ... }?` predicates are enforced).
- Incremental or error-tolerant parsing in generated parsers.
- Building a full compiler pipeline (type checking, optimization, code emission beyond parsers).
- Visitor/listener generation for the non-Rust targets (the Rust target emits them; see below).

### Supported Subsets

| Feature | Status |
|---|---|
| Lexer modes (`mode NAME;`) | Implemented in all 7 imperative targets (Rust/Go/TypeScript/Python/Java/C/C++) with a real mode stack. Tree-sitter has no mode concept — its `grammar.js` is a token DSL. |
| Visitor / listener traits | Implemented in the Rust target only. |
| Semantic predicates (`{ ... }?`) | Enforced in all 7 imperative targets: a false predicate fails the alternative (trial dispatch tries the next). Source is emitted verbatim — must be a boolean expression in the target language. `{ ... }` actions remain no-ops. |
| Lexer channels (`-> channel(NAME)`) | Routed in all 7 imperative targets: tokens carry a channel index, the lexer stamps `-> channel(X)` results, and the parser skips off-channel tokens (off-channel tokens remain in the raw stream for tooling). Tree-sitter has no channel concept. |
| Grammar `import` / `tokenVocab` | Resolved recursively via `resolve_grammar_deps_with_libs` — sibling `.g4` files first, then `--lib` dirs (ANTLR `-lib` equivalent); `.tokens` vocab files are supported for `tokenVocab`. CLI `generate`/`check`/`parse` only (MCP takes grammar text). |

## Technical Stack

| Layer | Technology |
|-------|------------|
| Language | Rust 2024 (MSRV 1.85) |
| CLI | `clap` |
| Errors | `thiserror` (library), `anyhow` (CLI/high-level API) |
| Logging | `tracing` + `tracing-subscriber` |
| Serialization | `serde` + `serde_json` |
| MCP server | `rmcp` + `tokio` + `schemars` |
| Testing | `cargo test`, `insta`, `proptest`, `tempfile`, `criterion` |

## Pipeline

```
.g4 file → Lexer → Parser → AST → Analysis → CodeGen → output file
```

### Analysis Phase

- Compute FIRST/FOLLOW sets
- Eliminate direct and indirect left recursion
- Promote implicit string-literal tokens

### Code Generation

Each target implements the `codegen::CodeGenerator` trait. Output is written to `{grammar_name_lowercase}_parser{extension}` in the specified directory.

| Language | CLI flag | Output extension |
|----------|----------|------------------|
| Rust | `rust` | `.rs` |
| Go | `go` | `.go` |
| TypeScript | `typescript`, `ts` | `.ts` |
| Python | `python`, `py` | `.py` |
| Java | `java` | `.java` |
| C | `c` | `.h` |
| C++ | `cpp`, `c++`, `cplusplus` | `.hpp` |
| Tree-sitter | `treesitter`, `tree-sitter` | `.js` (+ `<name>_highlights.scm` query file) |

The C and C++ targets emit a single header-only file containing both the lexer and the parser. The Tree-sitter target emits a `grammar.js` module (named `{grammar}_parser.js`).

## Quality Bar

- All changes must pass `cargo test` (currently 309 tests).
- New codegen targets require integration tests in `tests/`.
- New lexer/parser behavior requires unit tests alongside the component.
- Public API changes must be reflected in `README.md` and `ARCHITECTURE.md`.
- Structured errors must include source location (line, column) where applicable.
- Diagnostics may include a `note` for fix-it hints.
- The test-count ledger is maintained in both `ARCHITECTURE.md` and `TODO.md`.

## CLI Commands

| Command | Description |
|---------|-------------|
| `generate -g <file> -l <lang> -o <dir> [--lib <dir>]...` | Parse grammar and emit target-language parser; `<lang>` is a name, comma-separated list, or `all` |
| `check -g <file> [--lib <dir>]...` | Validate grammar and report rule counts |
| `visualize -g <file> -o <dir> [--lib <dir>]...` | Write a self-contained `<name>_docs.html` grammar browser (styled element chips per rule/alternative) |
| `init -n <name> -o <dir>` | Scaffold a minimal `.g4` file |
| `parse -g <file> (-i <text> \| -f <file>) [--format tree\|tokens\|json] [--lang rust\|python] [--lib <dir>]...` | Generate the parser to a temp dir and run it on the input — `rust` compiles a driver with `rustc` (requires `rustc`), `python` runs a driver script (requires `python3`) |

## MCP Tools (`pargen-mcp`)

| Tool | Purpose |
|------|---------|
| `parse_grammar` | Parse grammar text, return AST summary |
| `validate_grammar` | Parse + analyze, return diagnostics |
| `generate_code` | Full pipeline to target language |
| `get_grammar_info` | Detailed rule lists and options |
| `list_target_languages` | List all 8 supported targets |

## Supported Targets

See the Code Generation table above for the authoritative flag and extension mapping.

---

Last updated: 2026-11-01
