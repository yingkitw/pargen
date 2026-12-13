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
│   └── mod.rs      — re-exports
├── grammar/
│   ├── ast.rs      — Grammar, Rule, Alternative, Element, ElementKind, CharSetDef, etc.
│   ├── lexer.rs    — G4Lexer: tokenize/tokenize_recover drivers + token types
│   │   └── lexer/readers.rs — per-token scanners (literals, actions, options, symbols)
│   ├── parser.rs   — G4Parser: strict recursive-descent parser producing Grammar AST
│   │   └── parser/recover.rs — error-recovery path (diagnostics + partial grammars)
│   └── mod.rs      — re-exports
├── analysis/
│   ├── first_follow.rs — FIRST/FOLLOW sets, implicit-token collection, ProcessedGrammar
│   ├── left_rec.rs     — left-recursion detection & elimination
│   └── mod.rs          — re-exports
├── codegen/
│   ├── mod.rs          — CodeGenerator trait, SUPPORTED_LANGUAGES, CodeWriter,
│   │                    get_generator, generate_output, shared naming/dispatch helpers
│   ├── rust.rs         — RustGenerator (orchestrator only)
│   │   ├── rust/lexer_emit.rs   — token enum/struct, lexer, block matchers, mode dispatch
│   │   └── rust/parser_emit.rs  — CST node + to_json, parser, visitor/listener/walker, errors
│   ├── go.rs / typescript.rs / python.rs / java.rs / c.rs / cpp.rs
│   │                    — same split: <lang>.rs orchestrator + <lang>/lexer_emit.rs
│   │                      + <lang>/parser_emit.rs per target
│   └── treesitter.rs   — TreeSitterGenerator (grammar.js + highlights.scm)
├── html_doc.rs         — self-contained HTML grammar browser for `pargen visualize`
├── mcp.rs              — MCP server tools (parse, validate, generate, inspect)
├── bin/pargen-mcp.rs   — MCP binary entry point (stdio transport)
├── lib.rs              — public API: parse_grammar_file, parse_grammar_source,
│                         parse_grammar_source_detailed, resolve_grammar_deps, generate
└── main.rs             — CLI entry point (clap subcommands: generate, init, parse, check, visualize)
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

Mode dispatch (`try_match_mode_<mode>`) trials implicit literals first,
then **every** non-fragment rule in the mode — skip rules included —
in the default mode (implicit literals precede lexer rules, matching
ANTLR: `'let'` beats `ID: [a-z]+` on equal-length matches). It picks
the longest match with candidate-order tie-breaks, then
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
token text). The Rust target additionally emits
`<Name>Node::to_json()` — a zero-dependency CST serializer
(`{"rule":..,"children":[..]}` / `{"token":..,"text":..}`) used by
`pargen parse --format json` and available to library users. Generated Rust parsers also carry a recursion guard: `depth`/`depth_limit` fields, `DEFAULT_MAX_DEPTH = 512`, `set_depth_limit()`, and a `parse_<r>` wrapper around each `parse_<r>__inner` returning `ParseError::DepthLimit` — deep input errors instead of overflowing the stack. All 7 imperative targets emit the same guard (default 512, configurable setter); tree-sitter needs none (GLR).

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

> **Note on `UnsupportedLanguage`**: the supported-language list has a single source of truth — `codegen::SUPPORTED_LANGUAGES`. `get_generator`'s error, `Error::UnsupportedLanguage`'s `thiserror` message (via a named format arg), and the CLI help all derive from it. `tests/docs_sync.rs` keeps SPEC.md's target table in sync.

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

`Grammar::lexer_modes()` returns every mode referenced (default + named, sorted) and `Grammar::lexer_rules_in_mode(mode)` returns the lexer rules belonging to a given mode. `DEFAULT_MODE` is the implicit mode for rules outside any `mode NAME;` block. `Grammar::predicates()` walks every alternative (including inside `( ... )`, `( ... )?`, `( ... )*`, `( ... )+`) and reports each `{ ... }?` predicate as a `PredicateInfo`. Predicates are detected for reporting AND enforced at runtime: a false `{ ... }?` fails the alternative (`return false` in bool matchers, a target-native parse error in `parse_*` fns), and ordered trial dispatch then tries the next alternative. The predicate source is emitted verbatim, so it must be a boolean expression in the target language with the parser receiver in scope. `Grammar::channels()` walks `channel_specs` plus every lexer rule's `-> channel(NAME)` command and reports each channel as a `ChannelInfo`. Declared channels come first in declaration order; implicitly-referenced channels are appended in the order first seen, mirroring ANTLR's implicit-channel behavior. Channel routing executes on all 7 imperative targets: each `Token` carries a `channel` field (0 = default), the lexer stamps `-> channel(X)` results (numeric args literal, named channels 1-based in `Grammar::channels()` order), and the parser's lookahead (`current()`/`parser_current()`/`_current()`) skips off-channel tokens — ANTLR LT(1) semantics while keeping off-channel tokens in the stream for tooling. Tree-sitter has no channel concept.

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
- Character sets `[a-zA-Z]` — scanned flat in lexer rules (a `[` inside is a
  literal member, e.g. `[\]\\[]`) and nested in parser rules (rule args,
  `returns`/`locals`/`catch` specs may contain `int[]`); the lexer tracks
  rule context (name case + `:`/`;` boundaries) to pick the mode
- Element options `<assoc = right>` and action blocks `{ ... }` (with
  nested braces, `'...'`/`"..."` strings, `//` and `/* */` comments inside)
- Operators and punctuation (`;`, `:`, `|`, `*`, `+`, `?`, `->`, `#`, `<...>`, etc.)
- Line (`//`) and block (`/* */`) comments — block comments do NOT nest,
  matching ANTLR4Lexer (`'/*' .*? '*/'`)

Tokens carry `line`, `column`, and `offset` for error reporting.

---

## Parser (`grammar::parser`)

`G4Parser` is a recursive-descent parser over the token stream. It builds:

1. Grammar header (`grammar Name;`)
2. Options block (grammar-level and rule-level `options { k = v; }`,
   including `{ ... }` action-block values)
3. Token / channel declarations
4. Imports
5. Actions (`@name { ... }`, `@scope::name { ... }` — `parser`/`lexer`
   scope names lex as keywords and are accepted explicitly)
6. Rules (lexer rules with uppercase names, parser rules with lowercase names)
   - rule modifiers (`public`/`private`/`protected`/`fragment`)
   - `returns`/`throws`/`locals` clauses, rule-prequel `options {}`/`@action`
   - rule-invocation args `rulename[arg, ...]` (parsed, not lowered)
   - element options `<assoc = right>` (skipped)
   - post-rule exception groups `catch [T e] { } finally { }` (skipped)
   - alternative labels `# name` (skipped)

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

String literals used directly in parser rules (e.g., `'+'`, `'if'`) are collected and promoted to content-derived implicit token names (`Plus`, `If`, `Lbrace`, `T0` for digit-leading literals — see `string_literal_to_token_name`) so the generated lexer has something to match. Implicit literals are dispatched **before** lexer rules in the default mode, matching ANTLR — `'let'` beats `ID: [a-z]+` on equal-length matches.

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

Each target language lives in its own file (`rust.rs`, `go.rs`, etc.) and implements this trait. It lives in `codegen/mod.rs` and is reached as `pargen::codegen::CodeGenerator` — it is deliberately *not* re-exported at the crate root.

> **History**: `core/traits.rs` once defined a second, incompatible `CodeGenerator` plus `GrammarParser`/`SemanticAnalyzer` — all dead code. The file was deleted in 2026-11 (v0.2.0), removing the crate-root re-export trap.

### `CodeWriter`

A small indentation helper used by every generator. Internally a single growable `String` buffer plus an incrementally-maintained indent `prefix` — `line()` appends with zero per-line allocation (previously `Vec<String>` + `format!` + `indent_str.repeat(level)` per line, which dominated codegen cost):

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
| `snake_case` / `pascal_case` | `RuleName` ↔ `rule_name` / `RuleName` |
| `escape_string` | `"` → `\"`, `\n` → `\n`, etc. |
| `eof_aware_token` | Map `"EOF"` token refs to each target's EOF variant name |
| `collect_tokens` | Gather lexer rules + implicit tokens for the token enum |
| `alt_first_token` / `needs_alt_trials` | Parser dispatch: classify an alternative's first element; decide if ordered-backtracking trials are needed |
| `collect_alt_blocks` / `resolve_lexer_ref` / `lexer_matcher` | Shared helpers for `( ... )` block matchers and lexer-rule/fragment matcher naming (the latter disambiguates `snake_case` collisions with `__<idx>` suffixes) |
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
4. Add the language to `codegen::SUPPORTED_LANGUAGES` in `src/codegen/mod.rs` and a match arm in `get_generator` — the error message and `Error::UnsupportedLanguage` pick it up automatically.
5. Add a snapshot or integration test in `tests/`, and update the test-count ledger in this file and in `TODO.md`.
6. `tests/docs_sync.rs` will fail until SPEC.md's target table documents the new flag + extension; update `README.md` / `SPEC.md` tables too.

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
pub use grammar::{Grammar, GrammarKind, Rule, RuleModifier, Alternative, Element, ElementKind, PredicateInfo, ChannelInfo};
pub use analysis::ProcessedGrammar;

pub fn parse_grammar_file(path: &str) -> anyhow::Result<Grammar>;
pub fn parse_grammar_source(source: &str) -> anyhow::Result<Grammar>;
pub fn parse_grammar_source_detailed(source: &str) -> (Option<Grammar>, Vec<Diagnostic>);
pub fn resolve_grammar_deps(grammar: &mut Grammar, base_dir: &Path) -> anyhow::Result<()>;
pub fn generate(grammar: Grammar, lang: &str, output_dir: &str) -> anyhow::Result<()>;
```

These functions are the primary programmatic interface. `parse_grammar_source` is the strict entry point; `parse_grammar_source_detailed` is the recovery entry point — it returns the partial grammar plus every diagnostic, never `Err`.

`resolve_grammar_deps_with_libs` resolves `import X;` and `options { tokenVocab = X; }` references: `<Name>.g4` is searched in the importing file's directory first, then each `--lib` directory (ANTLR's `-lib` option; `resolve_grammar_deps` is the no-libs wrapper). If no `.g4` is found, `<Name>.tokens` vocabulary files are tried the same way — their `NAME = n` entries merge as token specs (this is how ANTLR's own grammars resolve `tokenVocab = predefined`). Resolution is recursive with cycle protection. `tokenVocab` merges only the dependency's token side — lexer rules plus `tokens {}`/`channels {}` specs — matching ANTLR; `import` merges the full rule set. The importing grammar's own rules win on name conflicts; missing files are a hard error. The CLI `generate`, `check`, and `parse` commands call it automatically when `grammar.imports` is non-empty or `tokenVocab` is set; the MCP tools take grammar *text* (no filesystem context) so dep resolution is CLI-only.

> Generators implement `pargen::codegen::CodeGenerator` — deliberately not re-exported at the crate root (the dead `core` traits that used to shadow it were removed in v0.2.0).

---

## CLI (`main.rs`)

Subcommands:

| Command | Purpose |
|---------|---------|
| `generate` | Parse `.g4` and emit parser in target language |
| `init` | Scaffold a minimal `.g4` file |
| `parse` | Generate the parser to a temp dir and run it on `--input`/`--file` (`--format tree\|tokens\|json`, `--lang rust\|python`; rust compiles a driver with `rustc`, python runs a driver script via `python3`) |
| `check` | Parse grammar and report rule counts / diagnostics |

`tracing_subscriber::fmt::init()` enables `RUST_LOG=info pargen ...` for structured logging.

---

## Testing

Tests are organized by scope:

| Test File | Count | Scope |
|-----------|-------|-------|
| `src/grammar/lexer.rs` (`#[cfg(test)]`) | 47 | Token kinds, literals, comments, errors, proptests, recovery |
| `src/grammar/parser.rs` (`#[cfg(test)]`) | 65 | Grammar headers, rules, alternatives, labels, actions, fragments, error cases, recovery, modes, ANTLR4 charset/set/range/command syntax |
| `src/analysis/left_rec.rs` (`#[cfg(test)]`) | 7 | Direct/indirect left recursion, empty alternatives |
| `src/analysis/first_follow.rs` (`#[cfg(test)]`) | 3 | Implicit-token name sanitization (digit-prefix, non-ASCII) |
| `src/core/error.rs` (`#[cfg(test)]`) | 20 | Display, IO conversion, serde round-trip, clone/equality, ErrorBag + Diagnostic builders |
| `src/grammar/ast.rs` (`#[cfg(test)]`) | 17 | Semantic-predicate detection, lexer-channel detection, mode dedup, serde shapes |
| `tests/integration_test.rs` | 54 | End-to-end parse + generate for all 8 targets, error cases, `parse_grammar_source_detailed`, mode helpers, semantic predicate detection, ANTLR4-compat grammar, `import`/`tokenVocab` dep resolution, strict-vs-recover AST parity, recover-path malformed battery, unknown lexer-command rejection, proptest no-panic + generated-grammar parity |
| `tests/codegen_test.rs` | 48 | Structure verification + insta snapshots per language, mode-aware Rust codegen, visitor/listener/walker codegen (Rust target only), charset lexer regression tests, lexer-engine structure tests, trial-dispatch/block-matcher tests per target |
| `tests/bench_smoke.rs` | 3 | Smoke-tests the public API the criterion benches depend on (`parse_grammar_source`, `parse_grammar_source_detailed`, `ProcessedGrammar::process`, `codegen::get_generator`). Ensures a regression in those APIs surfaces in `cargo test`, not only `cargo bench`. |
| `tests/compile_check.rs` | 8 | One test per target (was a single mega-test); generates a feature-rich grammar (charsets, fragments, escapes, skip, modes, implicit literals, blocks, trial dispatch) per target and compile-checks it with the real toolchain (`rustc`, `go build`, `tsc --strict`, `py_compile`, `javac`, `gcc`, `g++`, `node --check`); skips silently when that target's toolchain is absent |
| `tests/docs_sync.rs` | 1 | Asserts every `SUPPORTED_LANGUAGES` entry and its file extension is documented in SPEC.md's target table |
| `tests/functional_check.rs` | 6 | Compiles AND runs a generated parser per imperative target (Go `go build`+run, TS `tsc`+`node`, Python `py_compile`-style driver, Java `javac`+`java`, C `gcc`+run, C++ `g++`+run); asserts valid input parses (`PARSE_OK`) and invalid input is rejected (`PARSE_ERR`). Rust covered by `test_parse_cli_end_to_end`. Skips per missing toolchain |
| `tests/mcp_test.rs` | 13 | Calls each MCP tool method directly (no transport) and asserts on the JSON payloads; verifies `list_target_languages` matches `SUPPORTED_LANGUAGES`. Regression-guards the `Parameters<()>` → null inputSchema panic that crashed `pargen-mcp` on startup |
| `tests/cli_test.rs` | 19 | End-to-end `pargen` binary tests via `CARGO_BIN_EXE_pargen`: `generate`/`init`/`check`/`parse`/`visualize` happy paths and error paths (bad lang, broken grammar, mutually exclusive `-i`/`-f`, missing input, unknown format, unsupported `--lang`, PATH-less rustc lookup). `parse` compile paths gated on rustc/python3 |

**312 tests total**, all run with `cargo test`.

---

## Benchmarks (`benches/`)

`benches/parser_codegen.rs` is a single criterion bench target covering the dominant phases:

| Target | Phase Measured |
|---|---|
| `parse_grammar_source_strict` | Lex + parse a small grammar with bail-on-first-error |
| `parse_grammar_source_detailed` | Same input through the recovery / multi-error path |
| `codegen_<lang>` × 8 | Parse → analysis → codegen per target (rust, go, typescript, python, java, c, cpp, treesitter) |
| `codegen_all_8_targets` | Aggregate "generate --all" batch cost |
| `parse_grammar_source_scaling_n64` | Synthetic grammar with 64 implicit tokens to probe scaling |

Run with `cargo bench --bench parser_codegen`. The bench uses `criterion::black_box` to prevent the optimizer from shortcutting inputs/outputs, and `sample_size(50)` to keep CI-bound runs bounded when reducing warm-up time.

Full-run baseline (release profile, default warm-up/measurement, 50 samples, 2026-11-01, Apple Silicon):

| Phase | Time |
|---|---|
| strict parse | ~22.8 µs |
| recovery parse | ~19.9 µs |
| full Rust pipeline | ~681 µs |
| scaling N=64 | ~55.4 µs |

Per-target codegen, quick-mode run (reduced warm-up, 2026-12-13, Apple Silicon — comparative only, not canonical): treesitter ~48 µs < java ~68 µs < typescript ~79 µs ≈ python ~79 µs < c ~88 µs ≈ cpp ~87 µs < go ~103 µs < rust ~95 µs; all 8 ≈ 591 µs. (Post-`CodeWriter` rewrite: was 1.39 ms aggregate — per-line `String` allocation was the hotspot, now a single amortized buffer; rust 195→95 µs, java 362→68 µs.) Remaining benchmark work: hand-written-parser / `pest`/`lalrpop` reference comparisons, memory-footprint benches, and a CI regression threshold for sub-1.5× slowdowns.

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
| `criterion` (dev) | Benchmark harness. Wired via `benches/parser_codegen.rs` (12 targets: parse strict/recovery, codegen ×8 targets + all-targets aggregate, scaling probe). Smoke-tested via `tests/bench_smoke.rs` integration tests. Run with `cargo bench --bench parser_codegen`. Baseline (release, full criterion run 2026-11-01): strict parse ~23 µs, recovery parse ~20 µs, full codegen pipeline ~681 µs, scaling N=64 ~55 µs. |
| `tempfile` (dev) | Integration test output directories |
| `proptest` (dev) | Property-based lexer robustness tests |
| `rmcp` + `tokio` + `schemars` | MCP server (`pargen-mcp` binary). `tokio` is pinned to `["macros", "rt"]` — `rmcp` supplies `sync`/`time`/`io-util`/`io-std`; `pargen-mcp` runs `current_thread`. ~95 unique normal deps total; release binaries 1,594,272 B (`pargen`) / 1,727,120 B (`pargen-mcp`). |

---

## Known Limitations & Extension Points

1. **Lexer / Parser**: hand-written recursive-descent. Future work could adopt a generated or table-driven approach.
2. **Options / channels / tokens blocks**: `options { ... }`, `channels { ... }`, and `tokens { ... }` declaration blocks now parse via the strict lexer (the lexer emits `Lbrace`/`Rbrace` after those keywords instead of slurping the block as an `Action`). Option *values* are stored but not all are honored by codegen (e.g. `caseSensitive`, `superClass` are ignored).
3. **Lexer modes & channels**: all 7 imperative targets emit mode-aware dispatch with a real mode stack (`pushMode`/`popMode`/`mode`) and channel routing: `Token.channel` (0 = default), the lexer stamps each token with its rule's channel index (numeric args literal, named channels 1-based in `Grammar::channels()` order), and the parser's lookahead skips off-channel tokens — ANTLR LT(1) semantics while keeping off-channel tokens in the stream for tooling. Tree-sitter has neither concept (GLR + query DSL).
4. **Semantic predicates**: `{ ... }?` predicates ARE enforced in all 7 imperative targets (false → alternative fails → trial dispatch tries next; Rust reports `ParseError::PredicateFailed`). The source is emitted verbatim and must compile as a target-language boolean expression. `{ ... }` *actions* remain no-ops — users needing side effects must post-process the CST.
5. **Generated lexers — real engine on all imperative targets**: every imperative target (Rust/Go/TypeScript/Python/Java/C/C++) emits the same backtracking-lexer architecture — `match_<set>` dispatchers pick the longest alternative match, `match_<set>_alt<j>(idx)` sequence functions handle every element kind (literals, charsets, ranges, `.`, `~` complements, fragment `RuleRef`s), quantified blocks `( ... )*`/`+`/`?` record checkpoints and backtrack into the continuation (required for `'"' (ESC|SAFE)* '"'` to give the closing quote back), mode dispatch tries every rule in the mode plus implicit literals and applies `skip`/`type`/`mode`/`pushMode`/`popMode` commands (with a real mode stack). Per-target idioms: Go `(LexStep, Token)` pairs, TS discriminated-union `LexStep`, Python `(step, token)` tuples, Java `LexResult`+`CharPred`, C++ `std::optional`+template `class1`, C `XLexResult` out-struct + malloc'd checkpoints. Tree-sitter uses its native regex DSL (GLR) and additionally emits a `<name>_highlights.scm` query file via the `CodeGenerator::extra_files` hook (heuristic @-captures from lexer-rule names). Verified: JSON.g4 + Mode.g4 functional on all 7; CLexer.g4 compile-clean on all 7.
6. **Parser-rule dispatch — resolved (TODO item 26)**: all 7 imperative targets now emit ordered-backtracking dispatch (`parse_<R>Alt<j>` attempt fns + save/restore dispatcher) for rules whose alternatives can share a prefix, and `blk<N>` matchers for `( ... )` block elements (previously broken in every target — `Optional` never restored on error, `ZeroOrMore`/`OneOrMore`/`Group` concatenated all alternatives). `RuleRef`-first alternatives are always attempted behind the dispatcher; Rust additionally uses `is_<r>_first` FIRST-set guards. C uses a `p->failed` flag instead of exceptions. Remaining gap: ANTLR ALL(*)/longest-match disambiguation is still deferred — trials are ordered-first-match, not full ALL(*). Semantic predicates are enforced (see item 4).
7. **Generated Rust lexer position-restore (investigated, benign)**: `src/codegen/rust.rs::gen_lexer_match_fn` emits four `return None;` paths that don't explicitly restore `self.pos = saved_pos`. Investigation (2026-10-13) showed this is benign today: `peek_at` doesn't advance `self.pos`, and the `len == 0` branch only fires at EOF where `self.pos == input.len()` already. `gen_lexer_element_match` (a sibling path used inside OneOrMore blocks) does emit the restore because it can run in a context where partially-advanced state would matter, but that path was also unused-by-current-tests. No fix applied — per Mature Module Policy, drive-by changes to mature modules need a concrete reproducer. Re-evaluate if a future codegen path starts exercising peek_at-with-side-effects or a non-EOF `len == 0` branch.
8. **`channels { HIDDEN }` declaration block**: FIXED (2026-12) — the lexer now emits `Lbrace`/`Rbrace` after `options`/`channels`/`tokens` keywords instead of slurping `{ ... }` as an `Action`, so declaration blocks parse via the strict path.

---

## MCP Server (`pargen-mcp`)

The `src/mcp.rs` module exposes six tools over stdio transport:

| Tool | Purpose |
|------|---------|
| `parse_grammar` | Parse grammar text, return AST summary |
| `validate_grammar` | Parse + analyze, return diagnostics |
| `generate_code` | Full pipeline to any target language (includes `extra_files` companions like tree-sitter `highlights.scm`) |
| `visualize_grammar` | Self-contained HTML grammar browser |
| `get_grammar_info` | Detailed rule lists and options |
| `list_target_languages` | List all 8 supported targets |

---

Last updated: 2026-11-01
