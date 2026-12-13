# pargen - Task List

## High Priority

### [x] 1. Upgrade to Rust Edition 2024
- Update `Cargo.toml`: `edition = "2024"`, `rust-version = "1.85"`
- Fix any compile errors from edition migration

### [x] 2. Add Core Dependencies
- `serde` + `serde_json` — AST serialization, future MCP integration
- `thiserror` — Structured error types (replace raw `anyhow::anyhow!` strings)
- `tracing` + `tracing-subscriber` — Replace `println!` with structured logging

### [x] 3. Create `core` Module with Traits
- `GrammarParser` trait: `parse_file`, `parse_string`
- `SemanticAnalyzer` trait: `analyze`, `diagnostics`
- `CodeGenerator` trait: `generate`, `target_language`
- Unified `Error` / `Result` types with `thiserror`

> **Note**: RESOLVED 2026-11-01 — `src/core/traits.rs` was deleted entirely (all three traits were dead; `core::CodeGenerator` was itself unused — the real trait is `codegen::CodeGenerator` with `lang_name`/`file_extension`/`generate -> String`). `pargen::codegen::CodeGenerator` is now the only `CodeGenerator` in the public API.

### [x] 4. Add Serde Serialization to AST
- Add `Serialize` / `Deserialize` derives to `Grammar`, `Rule`, `Alternative`, `Element`, etc.
- Enables programmatic inspection and future MCP tooling

### [x] 5. Refactor `lib.rs` with Re-Exports
- Expose `Grammar`, `Rule`, etc. at crate root
- Expose traits from `core` at crate root
- Make public API discoverable without deep module paths

### [x] 6. Create `README.md`
- Project description, install, usage, supported languages
- Badges, example grammar, CLI commands

### [x] 7. Create `ARCHITECTURE.md`
- Module overview (grammar, analysis, codegen)
- Data flow: grammar file -> lexer -> parser -> AST -> analysis -> codegen
- Extension points (new target languages)

## Medium Priority

### [x] 8. Add Logging with `tracing`
- Replace all `println!` in `main.rs` and `codegen` with `tracing::info!` / `tracing::debug!`
- Add `RUST_LOG` support via `tracing-subscriber`

### [x] 9. Add Dev Dependencies
- `insta` — Snapshot testing for codegen output
- `criterion` — Benchmarks for parser/codegen performance
- `tempfile` — Integration tests

### [x] 10. Add Release Profile Optimization
```toml
[profile.release]
opt-level = 3
lto = true
codegen-units = 1
strip = true
```

## Low Priority / Future

### [x] 24. ANTLR compatibility Phase 2 — generated-lexer engine (Rust target)
- **Done for Rust** (`src/codegen/rust.rs`): real backtracking lexer engine. Per-element sequence matchers (`match_<set>_alt<j>(idx)`), greedy quantified blocks with checkpoint backtracking (`cps` vec — lets `'"' (ESC|SAFE)* '"'` give the closing quote back), per-alternative-set longest-match dispatchers (`match_<set>`), fragment inlining via `RuleRef`, `~`/range/charset/`.`/literal element matching, implicit-literal candidates in default-mode dispatch, ANTLR longest-match + rule-order dispatch across all rules, real `-> skip`/`type(X)`/`mode(X)`/`pushMode`/`popMode` (with a mode stack), `LexStep::{Token,Skip,NoMatch}` results.
- Also fixed: unconditional `is_whitespace` skip removed (skip rules do the work — grammars without one now correctly error); `tokens{}`/`channels{}` whitespace no longer eaten inside `[...]` (space is a set member — was dropping `[ \t]`'s space); implicit literal tokens are now actually dispatched (were dead code).
- Verified end-to-end: JSON.g4 lexes real JSON docs perfectly (strings w/ escapes, numbers, literals, ws); Java8Lexer lexes real Java (keywords, comments skipped); modes grammar pushMode/popMode works; all 8 corpus grammars generate compiling Rust.
- **Remaining**: the other 7 targets still emit the old single-element `try_match_*` + consume-all fallback. Port the engine per-target (item 28).
- Tests: 2 new codegen tests (engine structure + charset-space regression); mode-enum test updated for real mode stack.

### [x] 25. ANTLR compatibility Phase 2 — `tokenVocab`/`import` merging
- `Grammar.imports` now records `import X;` names; `resolve_grammar_deps(grammar, base_dir)` in `lib.rs` loads `<Name>.g4` deps recursively (cycle-safe), merges `tokenVocab` deps' token side only (lexer rules + `tokens {}`/`channels {}` specs) and `import` deps' full rule set, deduped by name with importer winning conflicts. Missing files are hard errors.
- Wired into `pargen generate` and `pargen check`. `tokens {}` specs now reach the token enum via `collect_tokens` → `all_tokens()` (fixes INDENT/DEDENT-style virtual tokens). FIRST-set sentinels (`__EPSILON__`, `__DOT__`, `__NOT__`, …) filtered from generated `is_*_first` matchers.
- Verified: `Java8Parser.g4`, `CPP14Parser.g4`, `Python3Parser.g4` (real grammars-v4 corpus) now generate Rust that compiles with 0 errors — previously missing all lexer token kinds. MCP tools take grammar text (no filesystem context) so dep resolution is CLI-only by design.
- Tests: 3 new integration tests (tokenVocab merge, import merge + conflict, missing-dep error).

### [x] 26. ANTLR compatibility Phase 2 — parser dispatch parity
- Alternatives sharing a common first token (`'{' pair ... '}' | '{' '}'`) emit duplicate `case` labels (Go/Java/C/C++) or unreachable patterns (Rust). Needs prefix merging or bounded backtracking (save/restore `pos` around alternative attempts).
- `RuleRef`-first alternatives: Rust emits `is_{rule}_first()` guards (added in item 23); Go/TS/Java/C/C++ still emit catch-all `default:` arms → multiple defaults (compile errors) or shadowed arms. Port the FIRST-set guard approach to remaining targets.
- ANTLR longest-match/ALL(*) disambiguation and semantic predicate enforcement remain deferred (see brainstorming).
- **Done**: ordered-backtracking dispatch on all 7 imperative targets (Tree-sitter's GLR `choice()` handles ambiguity natively). Shared `needs_alt_trials()`/`alt_first_token()` helpers in `codegen/mod.rs` decide when a rule needs trials; each target emits `parse<R>Alt<j>` attempt fns (own node → no partial AST) plus a dispatcher that tries alternatives in declaration order behind save/restore of the token cursor, reporting the error from the furthest-reaching attempt. Token/literal-first alternatives get cheap viability guards (`current().kind == ...`); `RuleRef`/block-first alternatives are always attempted (Rust additionally uses `is_{rule}_first` FIRST-set guards when the set exists).
- **Block elements fixed everywhere** (were broken in ALL targets, not just dispatch): `Optional`/`ZeroOrMore`/`OneOrMore`/`Group` previously captured `saved` but never restored on error, and concatenated *all* block alternatives sequentially instead of choosing one. Each target now emits `blk<N>`/`__blk_<id>` matchers — a dispatcher trying block alternatives in order with pos restore and children-splice, plus `blk<N>Alt<j>` fragment fns.
- **C-specific**: no exceptions → `parser_expect` now sets `p->failed`/`err_line`/`err_col` and returns NULL instead of `exit(1)`; every fallible call site checks `p->failed` and unwinds. Error prints once at `_parser_parse` top level.
- Pre-existing compile bugs fixed along the way (all targets now emit compilable code for the test corpus): Java lexer dispatch `if (tok)`→`!= null` + per-rule `csMatch` charset predicates; C++ `NULL` token → `NULLKw` enum variant (`cpp_token_ident`); C `lexer_advance` `{prefix}`/`'{'` typos, missing `match_*`/`parse_*`/`blk*` forward declarations, `char_in_range` ordering, undeclared `text` in fallback lexer paths, `%%c`→`%c` fprintf.
- Verified: 212 tests; Rust JSON.g4 round-trips real JSON; Java8Parser (236 rules) generated Rust/C++/C all compile clean; functional parser tests pass for Rust/Go/TS/Python/Java/C++/C on common-first-token + block grammars.

### [x] 27. ANTLR compatibility Phase 3 — pargen runtime API
- **Decision**: drop-in ANTLR-runtime compatibility is out of scope; pargen documents its own per-language runtime API instead. Surface: `{Name}Lexer::tokenize()` → `{Name}Parser::parse()` two-step API (already uniform across all 8 targets) **plus a new one-call `parse_input` convenience** on every target: Rust `parse_input(&str) -> Result<Node, ParseError>` (new `ParseError::LexError` variant wraps lexer errors), Go `Parse{Name}(string)`, TS `parse{Name}(string)`, Python `parse_{snake}(str)`, Java/C++ `parseInput(String)`, C `{prefix}_parse_input(const char*)` (frees the token array — nodes copy token text).
- **Verified**: `parse_input` exercised end-to-end on JSON.g4 for all 7 imperative targets (real JSON parses OK); snapshot test asserts the signature on every target. 219 tests.

### [x] 28. Port lexer engine to non-Rust targets
- **Done for all 7 imperative targets** (Tree-sitter uses its native regex DSL — N/A). Each target now emits the same engine shape as Rust: `match_<set>` longest-match alternative-set dispatchers, `match_<set>_alt<j>(idx)` recursive sequence matchers, quantifier checkpoint backtracking, `match_blk_<N>` block matchers, `match_implicit_<tok>` literal matchers, per-mode `tryMatchMode<MODE>` dispatch applying `skip`/`type`/`mode`/`pushMode`/`popMode` with a mode stack.
- **Per-target idioms**: Go returns `(LexStep, Token)` pairs + `[]LexLexerMode` stack; TS uses a `LexStep` discriminated union + string-union modes; Python returns `(step, token)` tuples + `if idx == N` chains; Java uses a `LexResult` holder + `CharPred` interface + `List<int[]>` checkpoints; C++ uses `std::optional` + `enum class LexStep` + `std::vector<Pos>` checkpoints + template `class1`; C uses `XLexResult` out-struct + malloc'd `int(*)[3]` checkpoint array + `mode_stack[64]` (no exceptions).
- **Shared helpers hoisted to `codegen/mod.rs`**: `collect_alt_blocks`, `resolve_lexer_ref`, and new `lexer_matcher(pg, name)` which disambiguates snake_case collisions (`Static_assert` vs `StaticAssert` in CLexer.g4 → `match_static_assert__<idx>`).
- **Verified**: JSON.g4 tokenizes+parses real JSON on all 7 targets; Mode.g4 pushMode/popMode/skip verified on all 7; CLexer.g4 (real C lexer, ~200 rules) generates compiling/syntax-clean output for all 7 targets, and Go tokenizes real C input correctly. 218 tests.

### [x] 11. MCP Server Integration
- Added `rmcp` + `tokio` + `schemars` dependencies
- Created `src/mcp.rs` with 5 tools:
  - `parse_grammar` — parse grammar text and return AST summary (rules count, lexer/parser rule counts, options)
  - `validate_grammar` — parse + analyze grammar, return success/failure + diagnostics
  - `generate_code` — parse + analyze + generate code for any supported target language, return generated code
  - `get_grammar_info` — detailed rule lists (parser rules, lexer rules, counts, options)
  - `list_target_languages` — list all 8 supported languages with descriptions
- Added `pargen-mcp` binary with `tokio::main` and `stdio` transport

### [x] 12. Property-Based Testing
- Added `proptest = "1.6"` dev dependency
- Property tests in lexer: never panics, whitespace→EOF, comment→EOF, grammar header tokens

### [x] 13. Tree-sitter Grammar Generator
- Added `treesitter` codegen target
- Generates `grammar.js` with `choice`, `seq`, `optional`, `repeat`, `repeat1`, `token`, regex charsets

### [x] 14. Error Diagnostics with Locations
- Lexer tokens carry `(line, column, offset)`
- `core::Error::lexer()` / `core::Error::parser()` create structured errors with `SourceLocation`
- `G4Lexer::tokenize()` and `G4Parser::parse()` now return `crate::core::Result<>` with proper error types
- `lib.rs` uses `?` propagation directly without `map_err` wrappers

### [x] 15. Error Recovery & Multi-Error Reporting
- `Diagnostic` now has an optional `note` field for fix-it hints
- `ErrorBag` collects multiple `Diagnostic`s; `Error::Multiple { diagnostics }` wraps a bag
- `G4Lexer::tokenize_recover()` returns `(Vec<G4Token>, Vec<Diagnostic>)` — skips unexpected chars, emits EOF on unterminated tokens
- `G4Parser::parse_recover()` returns `(Option<Grammar>, Vec<Diagnostic>)` — syncs to next `;` after each failed rule
- `parse_grammar_source_detailed(source)` is the public multi-error entry point
- CLI `check` and `generate` print every diagnostic with severity + location + note
- MCP `validate_grammar` returns the full `diagnostics` array (not just the first error)

### [x] 16. Lexer Modes Code Generation

### [x] 17. Visitor / Listener Tree-Walker Generation (Rust target)
- Emits `<Name>Visitor` trait with `visit_<rule>(&mut self, _node: &<Name>Node)` per parser rule + `visit_token`. Default impls are no-ops; override what you need.
- Emits `<Name>Listener` trait with `enter_<rule>` / `exit_<rule>` per parser rule + `visit_token`. Default impls are no-ops.
- Emits `walk_<snake_grammar_name>(visitor, &node)` for visitor DFS and `walk_<snake_grammar_name>_listen(listener, &node)` for listener DFS.
- Operates on the existing `<Name>Node` CST — no grammar changes required.
- Scope-limited to Rust target in this iteration; other targets emit language-idiomatic CSTs without walkers (deferred, see brainstorming).
- Tests: 5 new tests in `tests/codegen_test.rs` lock the trait shapes, per-rule methods, walker names, and Rust-only scope. Snapshot updated for the simple grammar. Verified end-to-end with a hand-built `Cargo` verify crate that compiles and runs 2 walker tests.

### [x] 18. Semantic Predicate Detection (analysis + reporting only)
- Add `Grammar::predicates() -> Vec<PredicateInfo>` + `PredicateInfo { rule_name, alternative_index, element_index, source }` to `src/grammar/ast.rs`.
- Re-export `PredicateInfo` from `lib.rs`.
- CLI `check` reports the count of `Semantic predicates: N`.
- MCP `get_grammar_info` returns a `predicates` array (rule, alt, idx, source).
- **No changes** to generated parser code — predicates remain no-ops at runtime. This is detection-only, exposing information users and tooling can build on. Full alternative-disambiguating predicate execution is deferred to a later iteration (it would require threading a predicate solver through every generated `parse_<rule>` invocation).
- Tests: inline unit tests in `ast.rs` for the helper; integration test counting predicates on the existing `test_parse_predicate` grammar shape.

### [x] 19. Fix undefined `RANGES`/`char_in_ranges` in Rust lexer codegen
- **Bug**: generated lexers referenced `Self::char_in_ranges(c, &RANGES)` and `&RANGES`, but neither was ever defined. Any grammar that used a charset (`[a-z]`, `[\t\n]`, etc.) in a lexer rule produced code that failed to compile.
- **Fix**: replaced the broken refs with an inline boolean expression built from each `CharSetDef`'s ranges via the new `charset_match_expr` helper in `src/codegen/rust.rs`. Char ranges are emitted as `('a'..='z').contains(&c)`, single-char ranges as `c == '\t'`, OR-combined for multi-range sets, and wrapped in `!{...}` for negated charsets.
- **Scope**: surgical 2-line replacement + the new ~40-line helper. Per Mature Module Policy (rust.rs is a mature file) no surrounding code was touched.
- **Snapshot**: `tests/snapshots/codegen_test__snapshot_simple_rust.snap` refreshed to show `('a'..='z').contains(&c)` and `c == '\t' || c == '\n'` for the simple grammar's `ID: [a-z]+` and `WS: [\t\n]+`.
- **Tests**: 3 new regression tests in `tests/codegen_test.rs::test_rust_codegen_charset_*` lock the absence of undefined refs, presence of inline range checks, and behavior under negation.

## Completed

### Lexer Modes (TODO item 16)
- `Rule::mode: Option<String>` tracks which mode each rule belongs to
- `Grammar::lexer_modes()` lists all modes (default + named, sorted)
- `Grammar::lexer_rules_in_mode(mode)` groups rules by mode
- `LexerCommand::mode_target()` returns `ModeTarget::Named` or `ModeTarget::Default`
- Parser tracks `current_mode` across `mode NAME;` blocks; recovery version handles partial mode declarations
- Rust target emits a `LexerMode` enum, a `mode` field on the lexer, and per-mode `try_match_mode_<name>` dispatch functions
- `pushMode(NAME)`, `popMode`, `mode(NAME)` translate to `self.mode = LexerMode::NAME` after a token matches
- Other targets still treat all rules as default-mode (channel support still un-emitted)

### [x] 20. Lexer Channel Detection (analysis + reporting only)
- Add `Grammar::channels() -> Vec<ChannelInfo>` plus `ChannelInfo { name, assigned_rules: Vec<String> }` to `src/grammar/ast.rs`. Reports declared channels (`Grammar::channel_specs`) and the parser-lexer rules that use `-> channel(NAME)`. Mirrors item 18's predicate-detection pattern.
- Re-export `ChannelInfo` from `lib.rs`.
- CLI `check` reports `Lexer channels: N` plus per-channel rule list.
- MCP `get_grammar_info` adds a `channels` array (name + rule list).
- **No codegen change** — same as item 18: detection-first unblocks tooling and human inspection. Full channel routing (default vs hidden filtering, parser-side channel selection) is deferred because it requires touching every generated `parse_<rule>` plus the lexer's token-emit loop.
- Tests: inline unit tests in `ast.rs` for the helper; integration test counting channels + assigning rules for a grammar that uses `channels { HIDDEN, ERROR }` plus `COMMENT: ... -> channel(HIDDEN);`.

### [x] 21. Criterion Benchmarks (baseline)
- Added `benches/parser_codegen.rs` (4 targets via `criterion_group!`).
- Wired via `[[bench]] name = "parser_codegen", harness = false` in `Cargo.toml`.
- Initial quick-mode numbers (release profile, --warm-up-time 0.1, --measurement-time 0.2):
  - `parse_grammar_source_strict`: ~4.2 µs
  - `parse_grammar_source_detailed`: ~4.1 µs
  - `codegen_rust_full_pipeline`: ~260 µs (~58× slower than parse — String allocation per line is the dominant cost)
  - `parse_grammar_source_scaling_n64`: ~11.3 µs (synthetic N=64 implicit-token grammar)
- 3 smoke tests in `tests/bench_smoke.rs` exercise the same public API the benches call. Run via `cargo test --test bench_smoke`; the benchmark harness itself is invoked via `cargo bench`.

### [x] 22. Dependency & binary footprint reduction
- `tokio` features narrowed from `"full"` to `["macros", "rt"]` — drops `net`, `fs`, `process`, `signal`, `mio`, `socket2`, `signal-hook-registry`, `parking_lot` (the MCP server only uses stdio transport; `sync`/`time`/`io-util`/`io-std` come via `rmcp`'s own tokio requirements).
- `pargen-mcp` switched to `#[tokio::main(flavor = "current_thread")]` — no `rt-multi-thread` needed for a single-connection stdio server.
- Unique normal deps: **103 → 95**. Release binaries: `pargen-mcp` 1,826,880 → 1,727,120 B (~5.5% smaller); `pargen` unchanged at 1,594,272 B (its binary never linked the MCP/tokio code paths — linker GC already stripped them).
- Attempted `rmcp` `default-features = false` to drop `base64`; failed — rmcp 0.12 uses `base64` unconditionally in `model/prompt.rs` despite making it optional. Kept defaults; noted in `Cargo.toml` comment.
- Verified: `cargo test` 175/175 green; `pargen-mcp` initialize handshake over stdio works (behavior parity with baseline confirmed for tool calls).

### [x] 23. ANTLR4 `.g4` front-end compatibility (Phase 1 — parse real grammars)
- Built a corpus from grammars-v4 (`JSON.g4`, `Java8Lexer/Parser`, `CPP14Lexer/Parser`, `CSharpLexer`, `Python3Lexer/Parser` — ~5,600 lines) and drove parse errors from **578 → 0** across all files (strict + recovery paths).
- Lexer (`src/grammar/lexer.rs`): char ranges `'a'..'z'` (`DotDot`), set complement `~[...]`/`~"..."`, `\p{...}`/`\uXXXX`/`\f`/`\b` escapes in charsets and string literals, `options {}`/`channels {}`/`tokens {}` blocks (brace-after-keyword no longer slurped as `Action`), whitespace preserved inside `[...]` (it's a set member), lexer commands incl. `mode(...)`/`pushMode`/`popMode`/`type(...)`, reluctant `*?`/`+?`/`??` suffixes, embedded actions/predicates in lexer alternatives.
- Parser (`src/grammar/parser.rs`): `~` operands for `[set]`/`'lit'`/`(...)`, suffix quantifiers on parser-rule atoms, `mode(...)` command name, `CharSetDef.properties` for `\p{...}`.
- AST (`src/grammar/ast.rs`): `CharSetDef` gained `properties`; `lexer_modes()` dedups explicit `mode DEFAULT_MODE;` (C#-style grammars).
- Codegen fixes uncovered by real grammars (all targets): implicit-token names that start with a digit (`'0'`→`T0`) or contain non-ASCII now sanitize to valid identifiers; `TokenRef("EOF")` maps to each target's EOF variant via `eof_aware_token`; implicit-token matchers now use the **real literal** (`ProcessedGrammar::implicit_literals`) instead of the broken `token_name_to_literal*` reverse-mapping (which produced e.g. `"lbrace"` for `'{'` — a silent correctness bug in every target); duplicate implicit tokens deduped; Go `case` keyword added to switch arms, skip rules dispatched (not appended), unused-var errors fixed; Rust `is_{rule}_first()` FIRST-set predicates are now emitted (previously referenced but undefined → compile error for `RuleRef`-first alternatives); treesitter implicit tokens emit the literal, not the name.
- Verified: `cargo test` 200/200 green; generated **Rust** for JSON/Java8Lexer/CPP14Lexer/CSharpLexer/Python3Lexer all compile; snapshots refreshed (`'HELLO'`→`'hello'` captured the literal bug).
- Known remaining gaps → Phase 2/3 items below (lexer rule sequences, tokenVocab merge, common-prefix alternatives, non-Rust `RuleRef`-first dispatch).

### Full Item Index

- [x] 1. Upgrade to Rust Edition 2024
- [x] 2. Add Core Dependencies (serde, thiserror, tracing, insta, criterion, tempfile)
- [x] 3. Create `core` module with Error, Diagnostic, GrammarParser, SemanticAnalyzer, CodeGenerator traits
- [x] 4. Add `Serialize`/`Deserialize` derives to all AST types
- [x] 5. Refactor `lib.rs` with re-exports for discoverable public API
- [x] 6. Create `README.md` with install, usage, and example
- [x] 7. Create `ARCHITECTURE.md` with module overview and data flow
- [x] 8. Replace all `println!` with `tracing` macros + `tracing_subscriber::fmt::init()`
- [x] 9. Add `insta`, `criterion`, `tempfile`, `proptest` to dev-dependencies
- [x] 10. Add release profile optimization (opt-level 3, lto, codegen-units 1, strip)
- [x] 11. MCP server integration (`pargen-mcp` binary with 5 tools)
- [x] 12. Property-based testing with `proptest` (lexer robustness)
- [x] 13. Tree-sitter grammar generator (`treesitter` codegen target)
- [x] 14. Error Diagnostics with Locations (lexer/parser return `crate::core::Result`)
- [x] 15. Error Recovery & Multi-Error Reporting (ErrorBag, tokenize_recover, parse_recover, parse_grammar_source_detailed)
- [x] 16. Lexer Modes Code Generation (Rule::mode, Grammar::lexer_modes(), Rust mode-aware LexerMode dispatch)
- [x] 17. Visitor / Listener Tree-Walker Generation (Rust target only). Emits `<Name>Visitor`, `<Name>Listener`, `walk_<snake>(visitor, &node)`, `walk_<snake>_listen(listener, &node)`. 5 new codegen tests + snapshot refresh. End-to-end verified with a hand-compiled `Cargo` verify crate (2 tests run the walker over a synthetic CST).
- [x] 18. Semantic Predicate Detection (reporting-only). Added `Grammar::predicates() -> Vec<PredicateInfo>` (recursive walk through nested groups), `PredicateInfo { rule_name, alternative_index, element_index, source }` re-exported from `lib.rs`. CLI `check` prints `Semantic predicates: N` followed by per-predicate details. MCP `get_grammar_info` returns `predicates` array. No codegen changes — predicates remain no-ops at runtime. 7 new tests (4 inline in `src/grammar/ast.rs` + 3 integration covering top-level, nested-in-group, multi-alternative, no-predicate, and serde round-trip).
- [x] 19. Rust Lexer Codegen: Fix Undefined `RANGES` / `char_in_ranges` References. Pre-existing bug from MEMORY.md. Generated lexers for grammars with charset rules (`[a-z]+`, `[\t\n]+`, etc.) emitted references to `Self::char_in_ranges` and `&RANGES` — neither of which was ever defined. Replaced with inline range checks via new `charset_match_expr` helper. 3 regression tests + snapshot refresh.
- [x] 20. Lexer Channel Detection (reporting-only). Added `Grammar::channels() -> Vec<ChannelInfo>` plus `ChannelInfo { name, assigned_rules: Vec<String> }`. Surfaces both declared (`channels { HIDDEN }`) and implicitly-referenced channels in `-> channel(NAME)` order. CLI `check` prints `Lexer channels: N (routing not emitted by codegen yet)` plus per-channel rule list. MCP `get_grammar_info` adds `channels` array. 9 new tests (6 inline in `src/grammar/ast.rs` + 3 integration) covering declared-only, implicit-only, declared+implicit, multiple-rules-to-one-channel, ordering, and serde round-trip. Discovered that the strict lexer still slurps `{ HIDDEN }` as a single Action token (a pre-existing limitation blocking `channels { ... }` declaration parsing); integration test uses `parse_grammar_source_detailed` for the recovery path and demonstrates the implicit-channel fallback.
- [x] 21. Criterion Benchmarks (baseline). 4 criterion targets in `benches/parser_codegen.rs`; smoke tests in `tests/bench_smoke.rs`. Baseline: strict parse ~4.2 µs, recovery ~4.1 µs, Rust codegen pipeline ~260 µs, scaling N=64 ~11.3 µs.
- [x] 22. Dependency footprint: `tokio` narrowed from `"full"` to `["macros", "rt"]`, `pargen-mcp` on `current_thread` runtime. 103 → 95 unique normal deps; `pargen-mcp` release binary 1.83 → 1.73 MB (`pargen` unchanged — MCP code was already linker-stripped).
- [x] 23. ANTLR4 `.g4` front-end compatibility (Phase 1): real grammars-v4 corpus parses with 0 errors (was 578); lexer/parser accept char ranges, set complement, `\p{...}`, options/channels/tokens blocks, lexer commands, reluctant suffixes; codegen fixes for implicit-token naming/literals, `EOF` refs, `is_*_first` predicates, Go switch arms, mode dedup. 200 tests.
- [x] 25. `tokenVocab`/`import` dependency resolution: `Grammar.imports` field, `resolve_grammar_deps` (recursive, cycle-safe, importer-wins dedup), wired into `generate` + `check`; `tokens {}` specs reach token enums; FIRST-set sentinels filtered from `is_*_first`. Real parser grammars (Java8/CPP14/Python3) now emit compiling Rust. 203 tests.
- [x] 24. Generated-lexer engine (Rust target): backtracking sequence matchers, checkpoint-quantifier backtracking, longest-match + rule-order dispatch, fragment inlining, `~`/range/charset/`.` elements, implicit-literal candidates, real skip/type/mode commands with mode stack. Verified: JSON.g4 + Java8Lexer tokenize real input correctly; all 8 corpus grammars compile. 205 tests.
- [x] 27. Pargen runtime API: one-call `parse_input` convenience on all 7 imperative targets wrapping lexer+parser; Rust gains `ParseError::LexError` variant. Documented two-step + one-call API per language in README. 219 tests.
- [x] 28. Lexer engine port (Go/TS/Python/Java/C++/C): same backtracking matcher architecture as Rust — longest-match alt-set dispatchers, recursive seq matchers, checkpoint-quantifier backtracking, blk matchers, implicit-literal matchers, per-mode dispatch with mode commands. Per-target idioms (pair-returns, discriminated unions, tuples, LexResult holders, XLexResult out-struct). `lexer_matcher` disambiguates snake_case collisions (found via CLexer.g4). Verified: JSON.g4 + Mode.g4 functional on all 7 targets; CLexer.g4 compile-clean all 7 + Go tokenizes real C. 218 tests.
- [x] 26. Parser dispatch parity (all 7 imperative targets): `parse<R>Alt<j>` attempt fns + ordered-backtracking dispatcher with token-cursor save/restore and best-error reporting; `blk<N>` block matchers fix `Optional`/`ZeroOrMore`/`OneOrMore`/`Group` alternative choice (was broken in every target); C uses `p->failed` flag instead of exceptions. Fixed latent compile bugs in Java/C/C++/C++ lexers+enum (`!= null`, `csMatch` preds, `NULLKw`, C forward decls + `char_in_range` ordering). Java8Parser compiles for Rust/C++/C; JSON.g4 parses real JSON. 212 tests.

**Test Summary**: 291 tests passing
- 35 lexer unit tests (includes 1 proptest property + 4 recovery)
- 54 parser unit tests (includes 5 recovery + 5 mode parsing + ANTLR4 syntax coverage)
- 7 left-recursion unit tests
- 3 first/follow unit tests (implicit-token name sanitization)
- 20 core error unit tests
- 11 ast unit tests (predicate + channel detection + mode dedup coverage)
- 41 integration tests (end-to-end CLI/MCP/public-API coverage + ANTLR4-compat grammar + dep resolution)
- 31 codegen tests (structure assertions + 8 insta snapshots + mode codegen + visitor/listener + charset regression + lexer-engine structure)
- 3 bench smoke tests

---

## Audit Findings (2026-10-31)

Doc-drift audit across `README.md`, `SPEC.md`, `ARCHITECTURE.md`, `TODO.md`, and `MEMORY.md` against the implementation. All *documentation* drift was fixed in this pass. The items below are the **code-level** findings that remain.

### High Value

- [x] **Remove the unused `core/traits.rs` traits** — done 2026-11-01: `src/core/traits.rs` deleted entirely — `GrammarParser`, `SemanticAnalyzer`, AND `core::CodeGenerator` were all dead (the live trait is `codegen::CodeGenerator`). Re-exports removed from `core/mod.rs` + `lib.rs`; version bumped 0.1.7 → 0.2.0.
  - Success criterion: `grep -rn "GrammarParser\|SemanticAnalyzer" src/ tests/` returns nothing; `pargen::codegen::CodeGenerator` is the only `CodeGenerator` in the public API; `cargo test` stays green.
- [x] **Single source of truth for the supported-language list** — done 2026-11-01: `codegen::SUPPORTED_LANGUAGES` is now the single list; `get_generator`'s error, `Error::UnsupportedLanguage`'s thiserror message, and the CLI help all derive from it (aliases documented as non-canonical).

### Medium Value

- [x] **Set `default-run` in `Cargo.toml`** — done 2026-11-01: `default-run = "pargen"` added; bare `cargo run -- generate …` now works.
- [x] **Verify generated parsers compile in every target language** — done 2026-11-01: `tests/compile_check.rs` generates a feature-rich grammar in all 8 targets and compile-checks each with the real toolchain, skipping when absent. `resolve_tool` skips PATH-shadow binaries (the `~/.cargo/bin/tsc` shim fails `--version`).
  - Verified manually on 2026-10-31: all 8 targets generate, the Rust output compiles standalone (warnings only), and the Python and Tree-sitter outputs pass `py_compile` / `node --check`. Only the Rust, Python, and Tree-sitter targets have a toolchain-free or locally-available check today.
- [x] **Add a doc-drift test** — done 2026-11-01: `tests/docs_sync.rs` asserts every `SUPPORTED_LANGUAGES` entry + extension appears in SPEC.md's target table.

### Lower Priority / Exploratory

- [x] **`parse` CLI subcommand** — done 2026-11-01: generates the Rust parser into a temp dir, compiles a driver with `rustc` (`-A warnings`), runs it on `--input`/`--file`. Formats: `tree` (pretty CST via Debug) and `tokens`; others rejected. Requires `rustc` on PATH with a clear error otherwise. `load_grammar` helper deduplicates the generate/check/parse grammar-loading path. Also fixed ANTLR implicit-literal precedence: implicit tokens (`'let'` in parser rules) are now dispatched BEFORE lexer rules in all 7 imperative targets — previously `ID: [a-z]+` shadowed keywords. 224 tests.

---

## Brainstorming (Competitive Intelligence)

Compared against ANTLR4, LALRPOP, Pest, and Tree-sitter. Prioritized by competitive advantage for `pargen`'s niche (ANTLR4 grammar → multi-target standalone parsers).

### High Value

- [x] **Error recovery & multi-error reporting** — Added `Diagnostic::note`, `ErrorBag`, `Error::Multiple`, `tokenize_recover`, `parse_recover`, and `parse_grammar_source_detailed`. Parser syncs to next `;` after a failed rule. CLI `check`/`generate` and MCP `validate_grammar` print every diagnostic with severity + location + note.
- [x] **Codegen snapshot tests with `insta`** — 8 snapshot tests lock generated output per language for the simple grammar.
- [x] **Lexer modes code generation** — Added `Rule::mode`, `Grammar::lexer_modes()`, `Grammar::lexer_rules_in_mode()`, `LexerCommand::mode_target()`. Parser tracks `current_mode` across `mode NAME;` blocks. Rust target emits a `LexerMode` enum, a `mode` field, and per-mode dispatch functions with `pushMode`/`popMode`/`mode` command handling. Tests cover mode parsing, default vs. named mode assignment, and codegen output.
- [x] **Semantic predicate enforcement** — Done (2026-12-13): all 7 imperative targets emit `{ ... }?` guards — false predicate fails the alternative (`return false` in bool matchers; target-native error in parse fns), and trial dispatch then tries the next alternative (ANTLR disambiguation). Rust adds `ParseError::PredicateFailed(String)`. Predicate source is emitted verbatim — it must be a boolean expression valid in the *target* language with the parser receiver in scope (`self`/`this`/`p`/`p->`/bare fields). Verified live per target (false pred rejects both alts; true pred parses). Actions `{ ... }` remain no-ops. `test_codegen_semantic_predicates_all_targets` asserts emission in all 7 outputs.
- [x] **Visitor / listener pattern generation** — Done (Rust target). Emits `<Name>Visitor` with one method per rule + `visit_token`, `<Name>Listener` with `enter_<rule>`/`exit_<rule>` per rule + `visit_token`, plus `walk_<snake>` and `walk_<snake>_listen` DFS helpers. Operates on the typed `<Name>Node` CST — no grammar changes required. Deferring other-target visitors until at least one non-Rust target grows a typed CST enum.

### Medium Value

- [x] **Grammar import resolution** — Done (item 25): `import`/`tokenVocab` deps resolved recursively from sibling `.g4` files; verified against real grammars-v4 parser grammars.
- [x] **Channel support in generated lexers** — DONE (2026-12-13): all 7 imperative targets route channels. `Token.channel` (0=default), lexer stamps `-> channel(X)` (numeric literal / named → 1-based `Grammar::channels()` index), parser lookahead skips `channel != 0` tokens (ANTLR LT(1)); off-channel tokens remain in the stream for tooling. Verified live per target (COMMENT on ch=1 skipped by parser, present in raw token list) + `test_codegen_channel_routing_all_targets` asserts markers in all 7 outputs. Tree-sitter needs nothing (GLR sees all tokens; queries can match them).
- [ ] **Benchmarks with `criterion`** — Baseline + all-target coverage done (12 criterion targets: strict/recovery parse, `codegen_<lang>` ×8, `codegen_all_8_targets` aggregate, scaling probe). Canonical baseline + per-target quick-mode numbers in ARCHITECTURE.md. Remaining: hand-written-parser / `pest`/`lalrpop` reference comparisons, memory-footprint benches, CI regression threshold.
- [x] **`generate` batch mode** — Done (2026-11-01): `-l/--lang` now accepts a comma-separated list or `all` (`pargen generate -g x.g4 -l rust,go,treesitter`, `-l all` → all 8 targets). All names validated before any file is written; grammar processed once.
- [x] **`pargen parse --format json`** — Done (2026-11-01): Rust codegen now emits `<Name>Node::to_json()` (hand-rolled, zero-dep — rule nodes → `{"rule":..,"children":[..]}`, tokens → `{"token":..,"text":..}` with full string escaping). `pargen parse --format json` uses it; also useful API surface for library users.
- [x] **`pargen parse --lang python`** — Done: `parse` gained `--lang` (default `rust`); `python` generates the Python parser into the temp dir and runs a driver script that discovers the `*_parser.py` module, `*Lexer` class, and `parse_<grammar>` entry point by name convention. All three formats work (`tree` indented dump, `tokens` `KIND text @line:col`, `json` via a `node_json` serializer matching Rust's `to_json` shape). Other targets still rejected with a clear message; `python3` checked on PATH like `rustc`.
- [ ] **WASM codegen target** — Enable browser-based grammar playgrounds (competitive with Ohm.js / Peggy).
- [ ] **Swift / C# codegen targets** — ANTLR's strongest ecosystems beyond what pargen already covers.
- [ ] **Grammar diff / migration tool** — Convert between ANTLR4 and Tree-sitter grammars bidirectionally (pargen already does ANTLR → Tree-sitter one-way).
- [x] **grammars-v4 conformance corpus** — Done (2026-11-01): `pargen check` over the full grammars-v4 cache (~1131 `.g4` files, `archive/pargen2/grammars-v4-cache`) now passes **1109**, fails 22 (11 unique). Remaining failures are invalid-ANTLR files (`(:` blocks, `options=` labels, negative-test LexerElementLabel) or deps needing `--lib`. Drove 7 ANTLR4-compliance fixes: non-nesting block comments, `//` comments in action blocks, context-aware `[...]` scanning (flat charsets vs nested arg brackets), rule-level `options {}` (incl. action values), `<...>` element options, `channel(N)` int args, post-`;` `catch`/`finally` exception groups, rule-invocation args `r[...]` (parsed+discarded), scoped-action keyword fix. Also added `--lib <dir>` dep search (ANTLR `-lib`) + `.tokens` vocab support.
- [x] **Resource limits in generated parsers** — DONE (2026-11-01): all 7 imperative targets emit a `depth`/`depth_limit` guard (default 512, configurable) via a `parse_<r>` wrapper around `parse_<r>__inner`, so every rule call is counted. Verified end-to-end on a 600-deep paren grammar: Rust `ParseError::DepthLimit`, Go `fmt.Errorf`, TS `Error`, Python `ValueError` (+ `parse()` bumps `sys.setrecursionlimit` so the guard fires before `RecursionError`), Java/C++ `RuntimeError`/`runtime_error`, C NULL+`failed` flag. Tree-sitter needs none (GLR, heap-based).
- [ ] **Error-tolerant partial CST** — Tree-sitter produces a tree for *any* input (error nodes); pargen's generated parsers return `Err` on first failure. A tolerant mode emitting a partial CST through errors would open editor-adjacent uses without requiring the tree-sitter target. (Distinct from the `.g4` front-end recovery already shipped.)

### Lower Priority / Exploratory

- [ ] **Incremental parsing** — Tree-sitter's core advantage for editors. Requires GLR/incremental runtime, not just grammar.js export.
- [x] **Tree-sitter query/highlight generation** — DONE (2026-11-01): `CodeGenerator::extra_files` hook + treesitter emits `<name>_highlights.scm` with heuristic captures (@comment/@string/@number/@keyword/@operator/@punctuation/@type/@variable) derived from lexer-rule names and string literals. `injections.scm`/`locals.scm`/folds remain possible follow-ups.
- [x] **Grammar visualization** — DONE (2026-11-01): `pargen visualize -g x.g4 -o dir` writes a self-contained `<name>_docs.html` (src/html_doc.rs) rendering every rule as styled element chips — rule/token/literal/charset colors, `?`/`*`/`+` quantifier badges, `|` alternative separators, fragment/return-type badges. True railroad SVG diagrams remain a possible upgrade.
- [ ] **Online playground** — Web UI for paste-grammar-generate (Ohm.js, Peggy offer this).
- [ ] **LALRPOP-style grammar macros** — Parameterized rule templates for DRY grammars (comma-separated lists, etc.).
- [ ] **AST auto-generation** — ANTLR and LALRPOP build typed AST nodes; pargen generates parse functions only.

---

## Codebase Scorecard (2026-11-01, post-audit)

Evidence-based scoring (0–5 per dimension, /30 total). Measured via `cargo llvm-cov` (88.2% regions / 87.6% lines overall).

| Dimension | Score | Evidence |
|---|---|---|
| Correctness & coverage | 4→5 | 284 tests green. grammars-v4 corpus: 1109/1131 `check` pass (was ~86 fails → 22, all invalid-ANTLR or `--lib`-resolvable). ANTLR4 front-end compliance pass added rule options, element options, exception groups, rule args, `.tokens` vocabs, `--lib` dirs |
| Generated-code fidelity | 3 → **5** | Was: compile-checked all 8 targets but only Rust functionally run. Fixed this iteration: `tests/functional_check.rs` runs generated parsers in Go/TS/Python/Java/C/C++ (Rust via `pargen parse` test) — all accept valid + reject invalid input |
| Maintainability | 3→4 | `cargo clippy --fix` + 2 manual fixes → **0 warnings** (was ~72: useless_format ×37, collapsible_if, map_or, ?-operator). Also removed a dead `*tok == ...` comparison in rust.rs token enum gen. Codegen files still 1000–1400 lines each |
| Docs alignment | 5 | Full md audit this session + `tests/docs_sync.rs` guard |
| Wiring & ergonomics | 4 | CLI (generate/check/init/parse), 5 MCP tools, lib API, `default-run` |
| Footprint | 4 | ~95 deps (rmcp/tokio dominate); release bins ~1.6 MB |

**Total: ~27/30.** Fixed this pass: `mcp.rs` 0%→tested (startup-crash bug), `main.rs` CLI e2e, grammar front-end unit coverage (ast 96%/lexer 88%/parser 80%). Remaining: deep parser recovery branches (~20% of parser.rs); clippy cleanup done — 0 warnings.

---

Last updated: 2026-11-01
- [x] **Unknown lexer-command validation** — Done: `ProcessedGrammar::process` now rejects `-> <name>` commands outside ANTLR's set (`skip`, `channel`, `mode`, `pushMode`, `popMode`, `type`, `more`) — previously a typo like `-> skpi` was silently ignored by every target. `type(X)` arg validation unchanged. (`more` is accepted as a known command; its concat semantics remain unimplemented — same posture as other parsed-but-partial constructs.)
