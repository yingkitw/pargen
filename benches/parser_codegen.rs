//! Criterion benchmarks for the pargen pipeline.
//!
//! Benches cover the dominant phases users hit:
//!   1. Strict parse of a small grammar (calculator).
//!   2. Recovery parse of the same grammar (multi-error path).
//!   3. Full codegen pipeline (parse → analyze → generate) for each of
//!      the 8 targets, plus an aggregate "generate --all" bench.
//!   4. Scalability probe: synthesize a larger grammar with N
//!      implicit-token rules and parse it.
//!
//! Run with `cargo bench --bench parser_codegen`. Build-only check:
//! `cargo bench --bench parser_codegen -- --quick` or invoke the smoke
//! test in `tests/codegen_test.rs`-style via `cargo test --lib`.
//!
//! The benches use `criterion::black_box` to keep the optimizer honest
//! about inputs/outputs.

use criterion::{Criterion, black_box, criterion_group, criterion_main};
use pargen::{ProcessedGrammar, parse_grammar_source, parse_grammar_source_detailed};

/// A small but realistic grammar — same source as the integration tests'
/// `calculator_grammar()` so the benchmark measures something the
/// project actually exercises.
const CALCULATOR_SOURCE: &str = r#"grammar Calculator;

expr: term (('+' | '-') term)*;
term: factor (('*' | '/') factor)*;
factor: NUMBER | '(' expr ')';

NUMBER: [0-9]+;
WS: [ \t\r\n]+ -> skip;
"#;

/// Run the strict (non-recovery) parser on the calculator grammar.
fn bench_parse_strict(c: &mut Criterion) {
    let source = CALCULATOR_SOURCE;
    c.bench_function("parse_grammar_source_strict", |b| {
        b.iter(|| parse_grammar_source(black_box(source)).expect("strict parse"));
    });
}

/// Recovery-mode parse of the calculator grammar. This exercises the
/// `parse_grammar_source_detailed` path including `tokenize_recover`
/// and `parse_recover`.
fn bench_parse_recovery(c: &mut Criterion) {
    let source = CALCULATOR_SOURCE;
    c.bench_function("parse_grammar_source_detailed", |b| {
        b.iter(|| {
            let (g, diags) = parse_grammar_source_detailed(black_box(source));
            // Ensure the compiler doesn't drop the work.
            black_box(g.is_some());
            black_box(diags.len());
        });
    });
}

/// Full pipeline: strict parse → analysis → codegen for one target.
/// `generate()` returns the emitted source as a `String` — no files are
/// written, so the benchmark measures pure generator work.
macro_rules! codegen_bench {
    ($name:ident, $lang:literal) => {
        fn $name(c: &mut Criterion) {
            let source = CALCULATOR_SOURCE;
            c.bench_function(concat!("codegen_", $lang), |b| {
                b.iter(|| {
                    // Re-parse every iteration to keep the pipeline shape
                    // identical to a real user invocation.
                    let grammar = parse_grammar_source(source).expect("parse");
                    let processed = ProcessedGrammar::process(grammar).expect("analyze");
                    let generator =
                        pargen::codegen::get_generator($lang).expect("generator");
                    black_box(generator.generate(&processed).len());
                });
            });
        }
    };
}

codegen_bench!(bench_codegen_rust, "rust");
codegen_bench!(bench_codegen_go, "go");
codegen_bench!(bench_codegen_typescript, "typescript");
codegen_bench!(bench_codegen_python, "python");
codegen_bench!(bench_codegen_java, "java");
codegen_bench!(bench_codegen_c, "c");
codegen_bench!(bench_codegen_cpp, "cpp");
codegen_bench!(bench_codegen_treesitter, "treesitter");

/// Aggregate: all 8 targets in one iteration — the "generate --all"
/// batch-mode cost.
fn bench_codegen_all_targets(c: &mut Criterion) {
    let source = CALCULATOR_SOURCE;
    c.bench_function("codegen_all_8_targets", |b| {
        b.iter(|| {
            let grammar = parse_grammar_source(source).expect("parse");
            let processed = ProcessedGrammar::process(grammar).expect("analyze");
            let mut total = 0usize;
            for lang in pargen::codegen::SUPPORTED_LANGUAGES {
                let generator = pargen::codegen::get_generator(lang).expect("generator");
                total += generator.generate(&processed).len();
            }
            black_box(total);
        });
    });
}

/// Scalability probe: synthesize a grammar with N implicit tokens
/// (arithmetic operators + a nested rule) and parse it. Captures how
/// the parser scales with token count, which matters for grammars
/// pulled from real-world projects.
fn bench_scaling_grammar_parse(c: &mut Criterion) {
    let n = 64usize;
    let source = synthesize_grammar(n);

    c.bench_function(&format!("parse_grammar_source_scaling_n{n}"), |b| {
        b.iter(|| parse_grammar_source(black_box(source.as_str())).expect("strict parse"));
    });
}

/// Build a synthetic grammar with `n` implicit tokens: an `expr` rule
/// that accepts any of the N operators in a sequence, plus a `NUMBER`
/// terminal. Used only by the scaling benchmark.
fn synthesize_grammar(n: usize) -> String {
    let mut s = String::from("grammar Synth;\n\nexpr: NUMBER (");
    let ops: Vec<String> = (0..n)
        .map(|i| format!("'+{}' ", i))
        .collect();
    s.push_str(&ops.join("| "));
    s.push_str(") NUMBER;\n\nNUMBER: [0-9]+;\nWS: [ \\t\\r\\n]+ -> skip;\n");
    s
}

criterion_group!(
    name = parser_codegen_benches;
    config = Criterion::default().sample_size(50);
    targets =
        bench_parse_strict,
        bench_parse_recovery,
        bench_codegen_rust,
        bench_codegen_go,
        bench_codegen_typescript,
        bench_codegen_python,
        bench_codegen_java,
        bench_codegen_c,
        bench_codegen_cpp,
        bench_codegen_treesitter,
        bench_codegen_all_targets,
        bench_scaling_grammar_parse,
);

criterion_main!(parser_codegen_benches);
