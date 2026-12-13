# pargen Architecture

## Overview

`pargen` is a parser generator that reads ANTLR4 grammar files (`.g4`) and emits parsers in multiple target languages. It is designed around a clear pipeline: **lex → parse → analyze → generate**.

Key design principles:

- **Modular by domain**: each pipeline phase lives in its own module (`grammar`, `analysis`, `codegen`).
- **Trait-based extension**: adding a new target language requires implementing a single trait.
- **Serde-ready AST**: all AST types derive `Serialize` and `Deserialize` for programmatic inspection and future tooling.
- **Structured errors**: `thiserror`-based error enum with source locations and diagnostics.
- **Observability**: `tracing` is used throughout instead of `println!`.

---

## Module Layout

```
src/
├── core/
│   ├── error.rs    — Error, Result, SourceLocation, Diagnostic, DiagnosticSeverity
│   ├── traits.rs   — GrammarParser, SemanticAnalyzer, CodeGenerator traits
│   │                (see "Two CodeGenerator Traits" below — currently unused)
│   └── mod.rs      — re-exports
├── grammar/
│   ├── ast.rs      — Grammar, Rule, Alternative, Element, ElementKind, CharSetDef, etc.
│   ├── lexer.rs    — G4Lexer: tokenizes ANTLR4 source into G4TokenKind stream
│   ├── parser.rs   — G4Parser: recursive-descent parser producing Grammar AST
│   └── mod.rs      — re-exports
├── analysis/
│   ├── first_follow.rs — FIRST/FOLLOW sets, implicit-token collection, ProcessedGrammar
│   ├── left_rec.rs     — left-recursion detection & elimination
│   └── mod.rs          — re-exports
├── codegen/
│   ├── mod.rs          — CodeGenerator trait, CodeWriter, get_generator, generate_output
│   ├── rust.rs         — RustGenerator
│   ├── go.rs           — GoGenerator
│   ├── typescript.rs   — TypeScriptGenerator
│   ├── python.rs       — PythonGenerator
│   ├── java.rs         — JavaGenerator
│   ├── c.rs            — CGenerator
│   ├── cpp.rs          — CppGenerator
│   └── treesitter.rs   — TreeSitterGenerator (grammar.js)
├── mcp.rs              — MCP server tools (parse, validate, generate, inspect)
├── bin/pargen-mcp.rs   — MCP binary entry point (stdio transport)
├── lib.rs              — public API: parse_grammar_file, parse_grammar_source,
│                         parse_grammar_source_detailed, resolve_grammar_deps, generate
└── main.rs             — CLI entry point (clap subcommands: generate, init, parse, check)
```

---

## Data Flow

```
.g4 file
   │
   ▼
┌─────────────┐
│   Lexer     │  G4Lexer::new(source).tokenize()
│  (grammar)  │  → Vec<G4Token>                       (strict mode)
│             │  G4Lexer::new(source).tokenize_recover()
│             │  → (Vec<G4Token>, Vec<Diagnostic>)   (recovery mode)
└─────────────┘
   │
   ▼
┌─────────────┐
│   Parser    │  G4Parser::new(tokens).parse()
│  (grammar)  │  → Grammar AST                       (strict mode)
│             │  G4Parser::new(tokens).parse_recover()
│             │  → (Option<Grammar>, Vec<Diagnostic>) (recovery mode)
└─────────────┘
   │
   ▼  (optional — only when the grammar has imports/tokenVocab)
┌──────────────────────┐
│  Dep Resolution      │  resolve_grammar_deps(&mut grammar, base_dir)
│  (lib.rs)            │  → loads <Name>.g4 recursively, merges rules,
│                      │    token_specs, channel_specs (cycle-safe)
└──────────────────────┘
   │
   ▼
┌─────────────┐
│  Analysis   │  ProcessedGrammar::process(grammar)
│  (analysis) │  → FIRST/FOLLOW, left-rec elimination, implicit tokens
└─────────────┘
   │
   ▼
┌─────────────┐
│   CodeGen   │  get_generator(lang).generate(&processed)
│  (codegen)  │  → source code string
└─────────────┘
   │
   ▼
 output file
```

### Error Recovery

The strict entry points (`tokenize`, `parse`) return the first error and
stop. The recovery entry points (`tokenize_recover`, `parse_recover`)
collect every diagnostic and continue as far as they can:

- **Lexer** skips an unexpected character and records a diagnostic;
  unterminated strings / actions / comments produce a diagnostic and
  emit an EOF so the parser still has a token stream.
- **Parser** synchronizes to the next `;` after a failed rule, emits a
  partial rule (with empty alternatives) so the outer loop can keep
  going, and records a diagnostic for each failure.

`lib::parse_grammar_source_detailed(source)` ties both passes together and
returns `(Option<Grammar>, Vec<Diagnostic>)`. The grammar is `None` only
when the header itself could not be parsed. The CLI `check` and `generate`
commands use this API; their output lists every diagnostic with severity,
location, and note.

### Generated Lexer Runtime (all imperative targets)

The Rust lexer is a backtracking matcher, not a table or regex engine.
For every alternative set — each lexer rule's alternatives and each
`( ... )` group's alternatives — codegen emits:

- `match_<set>(&mut self) -> Option<usize>`: tries every alternative
  from the same position, keeps the **longest** end position (ties →
  earliest alternative), restores `pos`/`line`/`col` on failure.
- `match_<set>_alt<j>(&mut self, idx: usize) -> bool`: recursive
  sequence matcher; arm `idx` handles element `idx` and tail-calls
  `idx + 1` (`elements.len()` returns `true`).

Quantified elements (`X*`, `X+`, `X?`) push `(pos, line, col)`
checkpoints after each greedy iteration, then retry the continuation
from most iterations to fewest — this is what lets `'"' (ESC|SAFE)* '"'`
hand the closing quote back to the trailing literal. Elements match via
`lit()` (literal strings), `class1()` (single char against a predicate:
charset/range/`.`/`~`-complement), or nested `match_*` calls (fragments
and rule refs, including implicit literal tokens).

Mode dispatch (`try_match_mode_<mode>`) trials **every** non-fragment
rule in the mode — skip rules included — plus implicit literals in the
default mode, picks the longest match with rule-order tie-breaks, then
applies the winner's `->` commands (`skip` → `LexStep::Skip`,
`type(X)` → token-kind override, `mode`/`pushMode`/`popMode` → mode
stack) and returns `LexStep::{Token, Skip, NoMatch}`. There is no
implicit whitespace skipping: `WS: ... -> skip` rules do the work, so
grammars without one correctly fail on whitespace.

### Generated Runtime API (all targets)

Every generated parser exposes a uniform two-step API —
`{Name}Lexer::tokenize()` producing `{Name}Token`s, then
`{Name}Parser::parse()` producing the CST root — plus a one-call
`parse_input` convenience (`Parse{Name}` in Go, `parse{Name}` in
TS, `parse_{snake}` in Python, `parseInput` in Java/C++,
`{prefix}_parse_input` in C, free fn `parse_input` in Rust) that
runs both stages. Rust's `ParseError` has a `LexError(XLexError)`
variant so lexer failures propagate through the same `Result`; C's
`parse_input` frees the token array after parsing (nodes strdup
token text).

### Generated Parser Runtime (all imperative targets)

Parser-rule dispatch is ordered backtracking, not first-token switch.
`codegen::needs_alt_trials` decides per rule: when alternatives can
share a prefix (common first token, `RuleRef`-first, block-first, or
empty alternatives), codegen emits:

- `parse_<R>Alt<j>` — one fn per alternative, each building its own
  node so a failed attempt leaves no partial AST.
- `parse_<R>` — a dispatcher that saves the token cursor, tries
  alternatives in declaration order, restores on failure, and rethrows
  (or returns the best-position error in C) the error from the
  furthest-reaching attempt. Token/literal-first alternatives get a
  cheap viability guard on `current().kind`; `RuleRef`/block-first
  alternatives are always attempted (Rust additionally emits
  `is_<r>_first` FIRST-set guards where the set exists).

`( ... )` block elements (`?`/`*`/`+`/group) get the same treatment one
level down: `blk<N>`/`__blk_<id>` matchers try the block's alternatives
in order with cursor restore and splice the winner's children into the
parent node; `blk<N>Alt<j>` fns build fragment nodes. This replaced
earlier code that captured `saved` but never restored it and
concatenated *all* block alternatives sequentially — broken in every
target.

Error models differ per target: exceptions (Java/C++), error returns
(Go/Rust/TypeScript/Python), and a `failed` flag + `err_line`/`err_col`
on the parser struct (C — `parser_expect` no longer calls `exit(1)`).
Tree-sitter needs none of this: its GLR `choice()` handles ambiguity
natively.

---

## Core Types

### Error (`core::error`)

```rust
pub enum Error {
    Io(String),
    Lexer  { location: SourceLocation, message: String },
    Parser { location: SourceLocation, message: String },
    Analysis(String),
    Codegen(String),
    UnsupportedLanguage(String),
    ValidationFailed { count: usize },
    Multiple { diagnostics: ErrorBag },
}
```

- `SourceLocation` tracks `(line, column, file)` and serializes cleanly.
- `Diagnostic` pairs a `DiagnosticSeverity` with a message, an optional `SourceLocation`, and an optional `note` for fix-it hints.
- `ErrorBag` collects multiple `Diagnostic`s. It is the engine behind multi-error reporting — `Error::Multiple` wraps it; `to_error()` collapses a bag of one diagnostic into a single `Error::Parser` for ergonomic single-error use.
- Expected items use `Diagnostic::error(msg).at(line, col).with_note("expected …")` to attach context.

> **Note on `UnsupportedLanguage`**: the supported-language list is duplicated in two places — the `thiserror` message in `src/core/error.rs` and the `anyhow!` in `src/codegen/mod.rs::get_generator`. Both must list all 8 targets (`rust, go, typescript, python, java, c, cpp, treesitter`). Keep them in sync when adding a target; `src/core/error.rs::test_unsupported_language_error` asserts the exact string.

### AST (`grammar::ast`)

| Type | Purpose |
|------|---------|
| `Grammar` | Root container: `name`, `kind`, `options`, `token_specs`, `channel_specs`, `actions`, `rules` |
| `Rule` | Single rule: `name`, `is_fragment`, `modifiers`, `return_type`, `locals_decl`, `throws`, `alternatives`, `commands`, `mode` |
| `RuleModifier` | Enum: `Public`, `Private`, `Protected`, `Fragment` — rule-level visibility/fragment flags |
| `Alternative` | One branch of a rule (`\|`-separated); `elements` + optional `label` |
| `Element` | One item inside an alternative (rule ref, token ref, literal, charset, etc.) + optional `label` |
| `ElementKind` | Enum: `RuleRef`, `TokenRef`, `StringLiteral`, `Range`, `CharSet`, `Optional`, `ZeroOrMore`, `OneOrMore`, `Group`, `Action`, `Predicate`, `Dot`, `Not` |
| `AltBlock` | A group of alternatives used by `Optional` / `ZeroOrMore` / `OneOrMore` / `Group` |
| `CharSetDef` | Character set definition: list of `CharRange` + negation flag |
| `CharRange` | Inclusive `start..=end` character range |
| `LexerCommand` | **Struct** `{ name: String, arg: Option<String> }` — a lexer-side action. Built via `LexerCommand::skip()`, `::channel(name)`, `::push_mode(name)`, `::pop_mode()`, `::mode(name)`, `::r#type(name)` |
| `ModeTarget` | Return type of `LexerCommand::mode_target()` — `Named(String)` or `Default` |
| `PredicateInfo` | One `{ ... }?` predicate location: `rule_name`, `alternative_index`, `element_index`, `source`. Returned by `Grammar::predicates()`. |
| `ChannelInfo` | One lexer channel: `name` (declared via `channels { HIDDEN }` or referenced implicitly by `-> channel(NAME)`) plus `assigned_rules: Vec<String>`. Returned by `Grammar::channels()`. |
| `GrammarAction` | A grammar-level action: `scope`, `name`, `content` |

All AST types implement `Debug`, `Clone`, `PartialEq`, `Serialize`, `Deserialize`.

`Grammar::lexer_modes()` returns every mode referenced (default + named, sorted) and `Grammar::lexer_rules_in_mode(mode)` returns the lexer rules belonging to a given mode. `DEFAULT_MODE` is the implicit mode for rules outside any `mode NAME;` block. `Grammar::predicates()` walks every alternative (including inside `( ... )`, `( ... )?`, `( ... )*`, `( ... )+`) and reports each `{ ... }?` predicate as a `PredicateInfo`. Predicates are detected for reporting and (eventually) enforcement; today the generated parsers skip them at runtime — see Known Limitations. `Grammar::channels()` walks `channel_specs` plus every lexer rule's `-> channel(NAME)` command and reports each channel as a `ChannelInfo`. Declared channels come first in declaration order; implicitly-referenced channels are appended in the order first seen, mirroring ANTLR's implicit-channel behavior. Channel routing is reporting-only today — see Known Limitations.

### ProcessedGrammar (`analysis::first_follow`)

```rust
pub struct ProcessedGrammar {
    pub grammar: Grammar,
    pub first_sets: HashMap<String, HashSet<String>>,
    pub follow_sets: HashMap<String, HashSet<String>>,
    pub transformed_rules: Vec<Rule>,   // left-recursion eliminated
    pub implicit_tokens: Vec<String>,   // string literals promoted to tokens
}
```

---

## Lexer (`grammar::lexer`)

`G4Lexer` is a hand-written character-at-a-time lexer. It recognizes:

- Keywords (`grammar`, `lexer`, `parser`, `fragment`, `mode`, `skip`, `channel`, etc.)
- Identifiers and string literals (single- and double-quoted)
- Character sets `[a-zA-Z]`
- Action blocks `{ ... }`
- Operators and punctuation (`;`, `:`, `|`, `*`, `+`, `?`, `->`, etc.)
- Line (`//`) and block (`/* */`) comments

Tokens carry `line`, `column`, and `offset` for error reporting.

---

## Parser (`grammar::parser`)

`G4Parser` is a recursive-descent parser over the token stream. It builds:

1. Grammar header (`grammar Name;`)
2. Options block
3. Token / channel declarations
4. Imports
5. Actions (`@name { ... }`, `@scope::name { ... }`)
6. Rules (lexer rules with uppercase names, parser rules with lowercase names)

Each rule contains one or more `Alternative`s, each containing `Element`s with `ElementKind`s.

---

## Analysis (`analysis`)

### FIRST / FOLLOW Sets

Computed per-rule over the transformed grammar. Used by codegen to determine parse decisions (look-ahead).

### Left-Recursion Elimination

`left_rec.rs` provides one public entry point plus three private helpers:

- `eliminate_left_recursion(rules: &[Rule]) -> Vec<Rule>` — the public entry point.
- `has_direct_left_recursion(rule)` — checks if first element references the rule itself.
- `transform_direct_left_recursion(rule)` — converts `A → A α \| β` into `A → β A'` and `A' → α A' \| ε`.
- `eliminate_indirect_lr(rules)` — resolves mutual/indirect left recursion via rule reordering and substitution.

### Implicit Tokens

String literals used directly in parser rules (e.g., `'+'`, `'if'`) are collected and promoted to implicit token names (`T_1`, `T_2`, etc.) so the generated lexer has something to match.

---

## Lexer Modes

Modes are tracked on `Rule::mode` (an `Option<String>`). The parser keeps a
`current_mode` cursor that updates when it sees `mode NAME;`; each
subsequent rule inherits that mode. `Grammar::lexer_modes()` is the
canonical list of modes (default + any named modes referenced by rules
or by `pushMode`/`mode` commands).

The Rust target emits a `LexerMode` enum, a `mode` field on the lexer,
and a `match self.mode` dispatch in `tokenize` that routes to a per-mode
`try_match_mode_<name>` function. After a rule matches, the dispatch
applies the rule's lexer commands — `pushMode(NAME)` and `mode(NAME)`
set `self.mode = LexerMode::NAME`; `popMode` resets to `DEFAULT_MODE`.

## Code Generation (`codegen`)

### `CodeGenerator` Trait

```rust
pub trait CodeGenerator {
    fn lang_name(&self) -> &str;
    fn file_extension(&self) -> &str;
    fn generate(&self, grammar: &ProcessedGrammar) -> String;
}
```

Each target language lives in its own file (`rust.rs`, `go.rs`, etc.) and implements this trait.

### Two CodeGenerator Traits

There are **two** traits named `CodeGenerator` in this crate, and it matters which one you mean:

| Trait | Location | Used by |
|---|---|---|
| `codegen::CodeGenerator` | `src/codegen/mod.rs` | **All 8 codegen targets.** This is the real extension point. |
| `core::CodeGenerator` | `src/core/traits.rs` | Nothing. No type implements it; no code calls it. |

`core/traits.rs` also defines `GrammarParser` and `SemanticAnalyzer`, which are likewise unimplemented and unused. They were introduced in TODO item 3 as a scaffold; the actual pipeline is concrete code (`G4Lexer`/`G4Parser` → `ProcessedGrammar::process` → `codegen::get_generator`) rather than trait-based dispatch.

**When adding a new target language, implement `codegen::CodeGenerator`** — not the `core` one. The `core` traits are dead weight; removing them is tracked on the backlog. Because both are re-exported at the crate root, `use pargen::CodeGenerator;` resolves to the `core` one and will not satisfy the `codegen` trait bound — import `pargen::codegen::CodeGenerator` when writing a generator.

### `CodeWriter`

A small indentation helper used by every generator:

```rust
let mut w = CodeWriter::new("    ");
w.line("fn foo() {");
w.indent();
w.line("bar();");
w.dedent();
w.line("}");
let code = w.to_string();
```

### Utility Functions

| Function | Purpose |
|----------|---------|
| `snake_case` | `RuleName` → `rule_name` |
| `pascal_case` | `rule_name` → `RuleName` |
| `camel_case` | `rule_name` → `ruleName` |
| `escape_string` | `"` → `\"`, `\n` → `\n`, etc. |
| `collect_tokens` | Gather lexer rules + implicit tokens |
| `charset_match_expr` (Rust target only) | Build an inline Rust boolean expression for matching a `char` against a `CharSetDef`. Emits `'a'..='z'` for multi-char ranges and `c == '\t'` for single-char, OR-combined and negated as needed. The generated lexer uses this directly — no helper method or global constant is required. |

### Generating for a New Language

1. Create `src/codegen/<lang>.rs`.
2. Define a struct (e.g., `LangGenerator`) and implement **`codegen::CodeGenerator`**:
   ```rust
   impl CodeGenerator for LangGenerator {
       fn lang_name(&self) -> &str { "Lang" }
       fn file_extension(&self) -> &str { ".lang" }
       fn generate(&self, pg: &ProcessedGrammar) -> String { /* ... */ }
   }
   ```
3. Register it in `codegen::get_generator`:
   ```rust
   "lang" => Ok(Box::new(lang::LangGenerator)),
   ```
4. Add the language to the supported list in `src/core/error.rs` (`UnsupportedLanguage` message) and `src/codegen/mod.rs` (the `anyhow!` message) — both must stay in sync.
5. Add a snapshot or integration test in `tests/`, and update the test-count ledger in this file and in `TODO.md`.
6. Add the target to the CLI help text in `src/main.rs` and to the tables in `README.md` / `SPEC.md`.

---

## Visitors and Listeners (Rust target)

The Rust target emits two tree-walker traits and two traversal functions on top of the existing `<Name>Node` CST. They are generated by `gen_visitor`, `gen_listener`, and `gen_walker` in `src/codegen/rust.rs`.

**`<Name>Visitor`** — one default-no-op method per parser rule plus `visit_token`:
```rust
pub trait SimpleVisitor {
    fn visit_start(&mut self, _node: &SimpleNode) {}
    fn visit_token(&mut self, _node: &SimpleNode) {}
}
```

**`<Name>Listener`** — `enter_<rule>` / `exit_<rule>` per parser rule plus `visit_token`. Default impls are no-ops:
```rust
pub trait SimpleListener {
    fn enter_start(&mut self, _node: &SimpleNode) {}
    fn exit_start(&mut self, _node: &SimpleNode) {}
    fn visit_token(&mut self, _node: &SimpleNode) {}
}
```

**Walkers** — both operate on `&<Name>Node`, dispatch on the variant, and recurse into `children`:

- `walk_<snake_grammar_name>(visitor: &mut V, &<Name>Node)` calls `visit_<rule>` *before* recursing.
- `walk_<snake_grammar_name>_listen(listener: &mut L, &<Name>Node)` brackets children between `enter_<rule>` and `exit_<rule>`.

Walkers take `&mut dyn` via `?Sized` so they accept trait objects as well as owned impls.

**Scope**: visitor/listener/walker code is emitted *only* by the Rust target. The other 7 targets emit language-idiomatic ASTs that have no equivalent typed enum; deferring their walkers until at least one other target grows a typed CST enum. Both traits are zero-cost to implement (override only what you need) and the walker functions are total — exhaustive match on every `<Name>Node` variant is guaranteed at generate time.

Example usage on the calculator grammar:
```rust
struct PrintDots;
impl CalculatorVisitor for PrintDots {
    fn visit_expr(&mut self, n: &CalculatorNode) {
        println!("[enter expr ({} children)]", match n {
            CalculatorNode::expr { children } => children.len(),
            _ => 0,
        });
    }
}
let tree = parser.parse_expr()?;
walk_calculator(&mut PrintDots, &tree);
```

---

## Public API (`lib.rs`)

```rust
pub use core::{Error, Result, Diagnostic, DiagnosticSeverity, ErrorBag, SourceLocation};
pub use core::{GrammarParser, SemanticAnalyzer, CodeGenerator};
pub use grammar::{Grammar, GrammarKind, Rule, RuleModifier, Alternative, Element, ElementKind, PredicateInfo, ChannelInfo};
pub use analysis::ProcessedGrammar;

pub fn parse_grammar_file(path: &str) -> anyhow::Result<Grammar>;
pub fn parse_grammar_source(source: &str) -> anyhow::Result<Grammar>;
pub fn parse_grammar_source_detailed(source: &str) -> (Option<Grammar>, Vec<Diagnostic>);
pub fn resolve_grammar_deps(grammar: &mut Grammar, base_dir: &Path) -> anyhow::Result<()>;
pub fn generate(grammar: Grammar, lang: &str, output_dir: &str) -> anyhow::Result<()>;
```

These functions are the primary programmatic interface. `parse_grammar_source` is the strict entry point; `parse_grammar_source_detailed` is the recovery entry point — it returns the partial grammar plus every diagnostic, never `Err`.

`resolve_grammar_deps` resolves `import X;` and `options { tokenVocab = X; }` references against `<base_dir>/<Name>.g4` files (recursively, with cycle protection). `tokenVocab` merges only the dependency's token side — lexer rules plus `tokens {}`/`channels {}` specs — matching ANTLR; `import` merges the full rule set. The importing grammar's own rules win on name conflicts; missing files are a hard error. The CLI `generate` and `check` commands call it automatically when `grammar.imports` is non-empty or `tokenVocab` is set; the MCP tools take grammar *text* (no filesystem context) so dep resolution is CLI-only. Note that `tokenVocab`/`import` names are resolved by convention (`<Name>.g4` in the grammar's directory) — subdirectory paths inside the name are honored via `Path::join`, but `.tokens` vocab files are not supported.

> **Note**: `pargen::CodeGenerator` re-exports the *unused* `core::traits::CodeGenerator`. The trait you need when writing a generator is `pargen::codegen::CodeGenerator` — see "Two CodeGenerator Traits" above.

---

## CLI (`main.rs`)

Subcommands:

| Command | Purpose |
|---------|---------|
| `generate` | Parse `.g4` and emit parser in target language |
| `init` | Scaffold a minimal `.g4` file |
| `parse` | Parse grammar + (placeholder) parse input with generated parser |
| `check` | Parse grammar and report rule counts / diagnostics |

`tracing_subscriber::fmt::init()` enables `RUST_LOG=info pargen ...` for structured logging.

---

## Testing

Tests are organized by scope:

| Test File | Count | Scope |
|-----------|-------|-------|
| `src/grammar/lexer.rs` (`#[cfg(test)]`) | 35 | Token kinds, literals, comments, errors, proptests, recovery |
| `src/grammar/parser.rs` (`#[cfg(test)]`) | 54 | Grammar headers, rules, alternatives, labels, actions, fragments, error cases, recovery, modes, ANTLR4 charset/set/range/command syntax |
| `src/analysis/left_rec.rs` (`#[cfg(test)]`) | 7 | Direct/indirect left recursion, empty alternatives |
| `src/analysis/first_follow.rs` (`#[cfg(test)]`) | 3 | Implicit-token name sanitization (digit-prefix, non-ASCII) |
| `src/core/error.rs` (`#[cfg(test)]`) | 20 | Display, IO conversion, serde round-trip, clone/equality, ErrorBag + Diagnostic builders |
| `src/grammar/ast.rs` (`#[cfg(test)]`) | 11 | Semantic-predicate detection, lexer-channel detection, mode dedup, serde shapes |
| `tests/integration_test.rs` | 41 | End-to-end parse + generate for all 8 targets, error cases, `parse_grammar_source_detailed`, mode helpers, semantic predicate detection, ANTLR4-compat grammar, `import`/`tokenVocab` dep resolution |
| `tests/codegen_test.rs` | 38 | Structure verification + insta snapshots per language, mode-aware Rust codegen, visitor/listener/walker codegen (Rust target only), charset lexer regression tests, lexer-engine structure tests, trial-dispatch/block-matcher tests per target |
| `tests/bench_smoke.rs` | 3 | Smoke-tests the public API the criterion benches depend on (`parse_grammar_source`, `parse_grammar_source_detailed`, `ProcessedGrammar::process`, `codegen::get_generator`). Ensures a regression in those APIs surfaces in `cargo test`, not only `cargo bench`. |
| `tests/compile_check.rs` | 1 | Generates a feature-rich grammar (charsets, fragments, escapes, skip, modes, implicit literals, blocks, trial dispatch) in all 8 targets and compile-checks each with the real toolchain (`rustc`, `go build`, `tsc --strict`, `py_compile`, `javac`, `gcc`, `g++`, `node --check`); skips silently when a toolchain is absent |
| `tests/docs_sync.rs` | 1 | Asserts every `SUPPORTED_LANGUAGES` entry and its file extension is documented in SPEC.md's target table |

**223 tests total**, all run with `cargo test`.

---

## Benchmarks (`benches/`)

`benches/parser_codegen.rs` is a single criterion bench target with four phases of the pipeline measured independently:

| Target | Phase Measured |
|---|---|
| `parse_grammar_source_strict` | Lex + parse a small grammar with bail-on-first-error |
| `parse_grammar_source_detailed` | Same input through the recovery / multi-error path |
| `codegen_rust_full_pipeline` | Parse → analysis → Rust code generation in one shot |
| `parse_grammar_source_scaling_n64` | Synthetic grammar with 64 implicit tokens to probe scaling |

Run with `cargo bench --bench parser_codegen`. The bench uses `criterion::black_box` to prevent the optimizer from shortcutting inputs/outputs, and `sample_size(50)` to keep CI-bound runs bounded when reducing warm-up time.

Initial baseline numbers (release profile, `--warm-up-time 0.1 --measurement-time 0.2`, 2026-10-13):

| Phase | Time |
|---|---|
| strict parse | ~4.2 µs |
| recovery parse | ~4.1 µs |
| full Rust pipeline | ~260 µs |
| scaling N=64 | ~11.3 µs |

Codegen is ~58× slower than parsing — the dominant cost is `String` allocation per line via `CodeWriter`. Future work to widen this benchmark: add all 8 codegen targets, add a hand-written-parser comparison, add memory-footprint benches, and add a regression threshold so CI catches sub-1.5× slowdowns.

---

## Dependencies

| Crate | Role |
|-------|------|
| `clap` | CLI argument parsing |
| `anyhow` | Ergonomic error propagation in CLI / high-level API |
| `thiserror` | Structured `Error` enum with `Display` |
| `serde` + `serde_json` | AST serialization / diagnostics |
| `tracing` + `tracing-subscriber` | Structured logging |
| `insta` (dev) | Snapshot testing (ready for codegen snapshots) |
| `criterion` (dev) | Benchmark harness. Wired via `benches/parser_codegen.rs` (4 targets). Smoke-tested via `tests/bench_smoke.rs` integration tests. Run with `cargo bench --bench parser_codegen`. Quick-mode initial baseline (~release profile): strict parse 4.2 µs, recovery parse 4.1 µs, full codegen pipeline 260 µs, scaling N=64 11.3 µs. |
| `tempfile` (dev) | Integration test output directories |
| `proptest` (dev) | Property-based lexer robustness tests |
| `rmcp` + `tokio` + `schemars` | MCP server (`pargen-mcp` binary). `tokio` is pinned to `["macros", "rt"]` — `rmcp` supplies `sync`/`time`/`io-util`/`io-std`; `pargen-mcp` runs `current_thread`. ~95 unique normal deps total; release binaries 1,594,272 B (`pargen`) / 1,727,120 B (`pargen-mcp`). |

---

## Known Limitations & Extension Points

1. **Lexer / Parser**: hand-written recursive-descent. Future work could adopt a generated or table-driven approach.
2. **Options / channels / tokens blocks**: `options { ... }`, `channels { ... }`, and `tokens { ... }` declaration blocks now parse via the strict lexer (the lexer emits `Lbrace`/`Rbrace` after those keywords instead of slurping the block as an `Action`). Option *values* are stored but not all are honored by codegen (e.g. `caseSensitive`, `superClass` are ignored).
3. **Lexer modes & channels**: lexer `mode` declarations are parsed and the Rust target emits mode-aware dispatch. The other 7 targets still treat all rules as default-mode. Channel support (`-> channel(HIDDEN)`) is detected and surfaced via `Grammar::channels()` (CLI + MCP), but generated parsers do not route tokens by channel — full routing requires touching every generated `parse_<rule>` plus the lexer's token-emit loop.
4. **Semantic predicates**: `{ ... }?` predicates are detected and exposed by `Grammar::predicates()` (with CLI/MCP surfacing), but generated parsers do not execute them to disambiguate alternatives. Full enforcement requires threading a predicate solver through every `parse_<rule>` call — deferred to a future iteration.
5. **`parse` CLI command**: placeholder — requires a generated parser to actually parse input text.
5a. **Generated lexers — real engine on all imperative targets**: every imperative target (Rust/Go/TypeScript/Python/Java/C/C++) emits the same backtracking-lexer architecture — `match_<set>` dispatchers pick the longest alternative match, `match_<set>_alt<j>(idx)` sequence functions handle every element kind (literals, charsets, ranges, `.`, `~` complements, fragment `RuleRef`s), quantified blocks `( ... )*`/`+`/`?` record checkpoints and backtrack into the continuation (required for `'"' (ESC|SAFE)* '"'` to give the closing quote back), mode dispatch tries every rule in the mode plus implicit literals and applies `skip`/`type`/`mode`/`pushMode`/`popMode` commands (with a real mode stack). Per-target idioms: Go `(LexStep, Token)` pairs, TS discriminated-union `LexStep`, Python `(step, token)` tuples, Java `LexResult`+`CharPred`, C++ `std::optional`+template `class1`, C `XLexResult` out-struct + malloc'd checkpoints. Tree-sitter uses its native regex DSL (GLR). Verified: JSON.g4 + Mode.g4 functional on all 7; CLexer.g4 compile-clean on all 7.
5b. **Parser-rule dispatch — resolved (TODO item 26)**: all 7 imperative targets now emit ordered-backtracking dispatch (`parse_<R>Alt<j>` attempt fns + save/restore dispatcher) for rules whose alternatives can share a prefix, and `blk<N>` matchers for `( ... )` block elements (previously broken in every target — `Optional` never restored on error, `ZeroOrMore`/`OneOrMore`/`Group` concatenated all alternatives). `RuleRef`-first alternatives are always attempted behind the dispatcher; Rust additionally uses `is_<r>_first` FIRST-set guards. C uses a `p->failed` flag instead of exceptions. Remaining gap: ANTLR ALL(*)/longest-match disambiguation and semantic predicates are still deferred — trials are ordered-first-match, not full ALL(*).
6. **Generated Rust lexer position-restore (investigated, benign)**: `src/codegen/rust.rs::gen_lexer_match_fn` emits four `return None;` paths that don't explicitly restore `self.pos = saved_pos`. Investigation (2026-10-13) showed this is benign today: `peek_at` doesn't advance `self.pos`, and the `len == 0` branch only fires at EOF where `self.pos == input.len()` already. `gen_lexer_element_match` (a sibling path used inside OneOrMore blocks) does emit the restore because it can run in a context where partially-advanced state would matter, but that path was also unused-by-current-tests. No fix applied — per Mature Module Policy, drive-by changes to mature modules need a concrete reproducer. Re-evaluate if a future codegen path starts exercising peek_at-with-side-effects or a non-EOF `len == 0` branch.
7. **`channels { HIDDEN }` declaration block**: FIXED (2026-12) — the lexer now emits `Lbrace`/`Rbrace` after `options`/`channels`/`tokens` keywords instead of slurping `{ ... }` as an `Action`, so declaration blocks parse via the strict path.

---

## MCP Server (`pargen-mcp`)

The `src/mcp.rs` module exposes five tools over stdio transport:

| Tool | Purpose |
|------|---------|
| `parse_grammar` | Parse grammar text, return AST summary |
| `validate_grammar` | Parse + analyze, return diagnostics |
| `generate_code` | Full pipeline to any target language |
| `get_grammar_info` | Detailed rule lists and options |
| `list_target_languages` | List all 8 supported targets |

---

Last updated: 2026-10-31
