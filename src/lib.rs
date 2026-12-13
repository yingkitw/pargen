pub mod core;
pub mod grammar;
pub mod analysis;
pub mod codegen;
pub mod html_doc;
pub mod mcp;

pub use core::{Error, Result, Diagnostic, DiagnosticSeverity, ErrorBag, SourceLocation};
pub use grammar::{Grammar, GrammarKind, Rule, RuleModifier, Alternative, Element, ElementKind, PredicateInfo, ChannelInfo};
pub use analysis::ProcessedGrammar;

use anyhow::Result as AnyhowResult;

pub fn parse_grammar_file(path: &str) -> AnyhowResult<grammar::Grammar> {
    let source = std::fs::read_to_string(path)?;
    parse_grammar_source(&source)
}

pub fn parse_grammar_source(source: &str) -> AnyhowResult<grammar::Grammar> {
    let lexer = grammar::G4Lexer::new(source);
    let tokens = lexer.tokenize()?;
    let parser = grammar::G4Parser::new(tokens);
    let grammar = parser.parse()?;
    Ok(grammar)
}

/// Parse a grammar source and return the partial grammar plus all collected
/// diagnostics, rather than bailing on the first error. The grammar may be
/// `None` if recovery failed completely; otherwise it reflects the rules
/// that were successfully parsed.
pub fn parse_grammar_source_detailed(source: &str) -> (Option<grammar::Grammar>, Vec<Diagnostic>) {
    let (tokens, lexer_diags) = grammar::G4Lexer::new(source).tokenize_recover();
    let (grammar, parser_diags) = grammar::G4Parser::new(tokens).parse_recover();
    let mut all = lexer_diags;
    all.extend(parser_diags);
    (grammar, all)
}

pub fn generate(grammar: grammar::Grammar, lang: &str, output_dir: &str) -> AnyhowResult<()> {
    let processed = analysis::ProcessedGrammar::process(grammar)?;
    let output_path = std::path::Path::new(output_dir);
    codegen::generate_output(&processed, lang, output_path)?;
    Ok(())
}

/// What a dependency contributes to the importing grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DepKind {
    /// `import X;` — merge all rules plus token/channel specs.
    Import,
    /// `options { tokenVocab = X; }` — merge only the token side
    /// (lexer rules, token specs, channel specs), matching ANTLR.
    TokenVocab,
}

/// Resolve `import` and `options { tokenVocab = X }` references by loading
/// `<Name>.g4` from `base_dir` (recursively, with cycle protection) and
/// merging the dependency's rules into `grammar`.
///
/// - `import X;` merges X's parser *and* lexer rules.
/// - `tokenVocab = X;` merges only X's token side (lexer rules,
///   `tokens {}` specs, `channels {}` specs) — the importing grammar keeps
///   its own parser rules.
///
/// The importing grammar's own rules always win on name conflicts; dep
/// rules are appended in dependency order. Dep `options` and `actions`
/// are not merged. Missing files are an error.
pub fn resolve_grammar_deps(grammar: &mut grammar::Grammar, base_dir: &std::path::Path) -> AnyhowResult<()> {
    resolve_grammar_deps_with_libs(grammar, base_dir, &[])
}

/// Like [`resolve_grammar_deps`], but also searches each directory in
/// `libs` for `<Name>.g4` when the file is not next to the importing
/// grammar — the equivalent of ANTLR's `-lib` option.
pub fn resolve_grammar_deps_with_libs(
    grammar: &mut grammar::Grammar,
    base_dir: &std::path::Path,
    libs: &[std::path::PathBuf],
) -> AnyhowResult<()> {
    let mut visited = std::collections::HashSet::new();
    resolve_deps_inner(grammar, base_dir, libs, &mut visited)
}

fn resolve_deps_inner(
    grammar: &mut grammar::Grammar,
    base_dir: &std::path::Path,
    libs: &[std::path::PathBuf],
    visited: &mut std::collections::HashSet<std::path::PathBuf>,
) -> AnyhowResult<()> {
    let mut deps: Vec<(String, DepKind)> = grammar
        .imports
        .iter()
        .map(|n| (n.clone(), DepKind::Import))
        .collect();
    if let Some(vocab) = grammar.options.get("tokenVocab") {
        deps.push((vocab.clone(), DepKind::TokenVocab));
    }

    for (dep_name, kind) in deps {
        // Search the importing file's directory first, then each `-lib`
        // dir — matching ANTLR's lookup order. `tokenVocab`/`import` may
        // also reference a serialized `.tokens` vocabulary file.
        let file_stem = |ext: &str| format!("{}{}", dep_name, ext);
        let mut candidates: Vec<std::path::PathBuf> = vec![base_dir.join(file_stem(".g4"))];
        candidates.extend(libs.iter().map(|d| d.join(file_stem(".g4"))));
        let g4_path = candidates.iter().find(|p| p.is_file()).cloned();

        let (path, is_tokens) = match g4_path {
            Some(p) => (p, false),
            None => {
                let mut tok_candidates: Vec<std::path::PathBuf> =
                    vec![base_dir.join(file_stem(".tokens"))];
                tok_candidates.extend(libs.iter().map(|d| d.join(file_stem(".tokens"))));
                match tok_candidates.iter().find(|p| p.is_file()).cloned() {
                    Some(p) => (p, true),
                    None => (candidates[0].clone(), false),
                }
            }
        };

        let canon = path.canonicalize().unwrap_or_else(|_| path.clone());
        if !visited.insert(canon) {
            continue;
        }
        if is_tokens {
            let source = std::fs::read_to_string(&path).map_err(|e| {
                anyhow::anyhow!("cannot resolve grammar dependency '{}': {}", dep_name, e)
            })?;
            for name in parse_tokens_file(&source) {
                if !grammar.token_specs.contains(&name) {
                    grammar.token_specs.push(name);
                }
            }
            continue;
        }
        let source = std::fs::read_to_string(&path).map_err(|e| {
            anyhow::anyhow!("cannot resolve grammar dependency '{}': {}", dep_name, e)
        })?;
        let mut dep = parse_grammar_source(&source)
            .map_err(|e| anyhow::anyhow!("failed to parse dependency '{}': {}", dep_name, e))?;
        let dep_dir = path.parent().unwrap_or(base_dir).to_path_buf();
        resolve_deps_inner(&mut dep, &dep_dir, libs, visited)?;
        merge_dependency(grammar, &dep, kind);
    }
    Ok(())
}

/// Parse an ANTLR `.tokens` vocabulary file. Lines look like
/// `NAME = 4`, `NAME='literal'`, or bare `NAME`; comments start with `#`.
fn parse_tokens_file(source: &str) -> Vec<String> {
    source
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let name = line.split(['=', ' ', '\'']).next()?.trim();
            if name.is_empty() || !name.chars().next()?.is_alphabetic() && name != "_" {
                return None;
            }
            Some(name.to_string())
        })
        .collect()
}

fn merge_dependency(grammar: &mut grammar::Grammar, dep: &grammar::Grammar, kind: DepKind) {
    for spec in &dep.token_specs {
        if !grammar.token_specs.contains(spec) {
            grammar.token_specs.push(spec.clone());
        }
    }
    for spec in &dep.channel_specs {
        if !grammar.channel_specs.contains(spec) {
            grammar.channel_specs.push(spec.clone());
        }
    }
    let rules: Vec<&grammar::Rule> = match kind {
        DepKind::Import => dep.rules.iter().collect(),
        DepKind::TokenVocab => dep.lexer_rules(),
    };
    for rule in rules {
        if !grammar.rules.iter().any(|r| r.name == rule.name) {
            grammar.rules.push(rule.clone());
        }
    }
}
