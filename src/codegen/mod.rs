pub mod rust;
pub mod go;
pub mod typescript;
pub mod python;
pub mod java;
pub mod c;
pub mod cpp;
pub mod treesitter;

use crate::analysis::ProcessedGrammar;
use anyhow::{anyhow, Result};
use std::path::Path;

pub trait CodeGenerator {
    fn lang_name(&self) -> &str;
    fn file_extension(&self) -> &str;
    fn generate(&self, grammar: &ProcessedGrammar) -> String;
    /// Additional files to write alongside the main output (filename,
    /// content). Used by targets that emit companion artifacts, e.g.
    /// tree-sitter `.scm` query files.
    fn extra_files(&self, _grammar: &ProcessedGrammar) -> Vec<(String, String)> {
        Vec::new()
    }
}

/// Canonical target-language names, in display order. Aliases
/// (`ts`, `py`, `c++`, `tree-sitter`) are accepted by `get_generator`
/// but not listed here.
pub const SUPPORTED_LANGUAGES: &[&str] = &[
    "rust", "go", "typescript", "python", "java", "c", "cpp", "treesitter",
];

pub fn get_generator(lang: &str) -> Result<Box<dyn CodeGenerator>> {
    match lang {
        "rust" => Ok(Box::new(rust::RustGenerator)),
        "go" => Ok(Box::new(go::GoGenerator)),
        "typescript" | "ts" => Ok(Box::new(typescript::TypeScriptGenerator)),
        "python" | "py" => Ok(Box::new(python::PythonGenerator)),
        "java" => Ok(Box::new(java::JavaGenerator)),
        "c" => Ok(Box::new(c::CGenerator)),
        "cpp" | "c++" | "cplusplus" => Ok(Box::new(cpp::CppGenerator)),
        "treesitter" | "tree-sitter" => Ok(Box::new(treesitter::TreeSitterGenerator)),
        _ => Err(anyhow!(
            "Unsupported language: {}. Supported: {}",
            lang,
            SUPPORTED_LANGUAGES.join(", ")
        )),
    }
}

pub fn generate_output(grammar: &ProcessedGrammar, lang: &str, output_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(output_dir)?;
    let generator = get_generator(lang)?;
    let code = generator.generate(grammar);
    let filename = format!("{}_parser{}", grammar.grammar.name.to_lowercase(), generator.file_extension());
    let output_path = output_dir.join(&filename);
    std::fs::write(&output_path, &code)?;
    tracing::info!("Generated {} parser: {}", generator.lang_name(), output_path.display());
    for (filename, content) in generator.extra_files(grammar) {
        let extra_path = output_dir.join(&filename);
        std::fs::write(&extra_path, &content)?;
        tracing::info!("Generated {} companion file: {}", generator.lang_name(), extra_path.display());
    }
    Ok(())
}

struct CodeWriter {
    buf: String,
    indent_level: usize,
    indent_str: String,
    /// `indent_str` repeated `indent_level` times, maintained
    /// incrementally so `line()` never re-allocates the prefix.
    prefix: String,
}

impl CodeWriter {
    fn new(indent_str: &str) -> Self {
        Self {
            buf: String::new(),
            indent_level: 0,
            indent_str: indent_str.to_string(),
            prefix: String::new(),
        }
    }

    fn line(&mut self, s: &str) {
        if s.is_empty() {
            self.buf.push('\n');
        } else {
            self.buf.push_str(&self.prefix);
            self.buf.push_str(s);
            self.buf.push('\n');
        }
    }

    fn blank(&mut self) {
        self.buf.push('\n');
    }

    fn indent(&mut self) {
        self.indent_level += 1;
        self.prefix.push_str(&self.indent_str);
    }

    fn dedent(&mut self) {
        if self.indent_level > 0 {
            self.indent_level -= 1;
            self.prefix.truncate(self.prefix.len() - self.indent_str.len());
        }
    }

}

impl std::fmt::Display for CodeWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // `buf` keeps a trailing '\n' after every line; the original
        // Vec<String> + join("\n") form had none — strip exactly one.
        f.write_str(self.buf.strip_suffix('\n').unwrap_or(&self.buf))
    }
}

pub(crate) fn snake_case(name: &str) -> String {
    let mut result = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() {
            if i > 0 {
                result.push('_');
            }
            result.push(c.to_ascii_lowercase());
        } else {
            result.push(c);
        }
    }
    result
}

pub(crate) fn pascal_case(name: &str) -> String {
    let mut result = String::new();
    let mut capitalize_next = true;
    for c in name.chars() {
        if c == '_' || c == '-' {
            capitalize_next = true;
        } else if capitalize_next {
            result.push(c.to_ascii_uppercase());
            capitalize_next = false;
        } else {
            result.push(c);
        }
    }
    result
}

pub(crate) fn escape_string(s: &str) -> String {
    s.replace('\\', "\\\\")
     .replace('"', "\\\"")
     .replace('\n', "\\n")
     .replace('\r', "\\r")
     .replace('\t', "\\t")
}

/// `.g4` grammars may reference ANTLR's built-in `EOF` token. Each target
/// spells its end-of-file variant differently — map the reference so the
/// generated code names a variant that actually exists.
pub(crate) fn eof_aware_token<'a>(tok: &'a str, eof_variant: &'a str) -> &'a str {
    if tok == "EOF" { eof_variant } else { tok }
}

pub(crate) fn collect_tokens(grammar: &ProcessedGrammar) -> Vec<String> {
    grammar.all_tokens()
}

/// First-element token key for parser-alternative dispatch: `Some(token_name)`
/// when the alternative's first element is a single token (`TokenRef` or
/// `StringLiteral`), `None` for opaque starts (rule refs, blocks, empty
/// alternatives, actions, ...). The name is already enum-variant-ready.
pub(crate) fn alt_first_token(alt: &crate::grammar::ast::Alternative) -> Option<String> {
    let elem = alt.elements.first()?;
    match &elem.kind {
        crate::grammar::ast::ElementKind::TokenRef(t) => Some(t.clone()),
        crate::grammar::ast::ElementKind::StringLiteral(l) => {
            Some(crate::analysis::first_follow::string_literal_to_token_name(l))
        }
        _ => None,
    }
}

/// Collect every `AltBlock` reachable through quantifier/group elements.
/// Used by both lexer-side `( ... )` blocks and parser-side blocks; the
/// pointer-keyed id map lets each target emit one matcher fn per block.
pub(crate) fn collect_alt_blocks<'a>(
    elements: &'a [crate::grammar::ast::Element],
    out: &mut Vec<&'a crate::grammar::ast::AltBlock>,
) {
    use crate::grammar::ast::ElementKind;
    for elem in elements {
        match &elem.kind {
            ElementKind::Optional(b)
            | ElementKind::ZeroOrMore(b)
            | ElementKind::OneOrMore(b)
            | ElementKind::Group(b) => {
                out.push(b);
                for alt in &b.alternatives {
                    collect_alt_blocks(&alt.elements, out);
                }
            }
            _ => {}
        }
    }
}

/// Resolve a `RuleRef`/`TokenRef` inside a lexer rule to the matcher fn
/// that implements it: another lexer rule's matcher, or an implicit
/// literal token's matcher. Returns `None` for references with no
/// lexer implementation (the alternative can never match).
pub(crate) fn resolve_lexer_ref(pg: &ProcessedGrammar, name: &str) -> Option<String> {
    lexer_matcher(pg, name)
}

/// Matcher fn name for a lexer rule or implicit literal token.
///
/// Matcher names are `match_<snake_case(name)>` for rules and
/// `match_implicit_<snake_case(name)>` for implicit literals. When two
/// referents collapse to the same identifier (e.g. `Static_assert` vs
/// `StaticAssert` in CLexer.g4), a `__<index>` suffix is appended,
/// where `<index>` is the referent's position in declaration order
/// (lexer rules first, then implicit literals).
pub(crate) fn lexer_matcher(pg: &ProcessedGrammar, name: &str) -> Option<String> {
    // (base, owner) pairs in declaration order.
    let mut entries: Vec<(String, &str)> = Vec::new();
    for r in pg.lexer_rules() {
        entries.push((snake_case(&r.name), r.name.as_str()));
    }
    for (tok, _) in &pg.implicit_literals {
        entries.push((format!("implicit_{}", snake_case(tok)), tok.as_str()));
    }

    let is_rule = pg
        .grammar
        .find_rule(name)
        .is_some_and(|r| r.is_lexer_rule());
    let is_implicit = pg.implicit_literals.iter().any(|(n, _)| n == name);
    let base = if is_rule {
        snake_case(name)
    } else if is_implicit {
        format!("implicit_{}", snake_case(name))
    } else {
        return None;
    };

    let same: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, (b, _))| *b == base)
        .map(|(i, _)| i)
        .collect();
    if same.len() <= 1 {
        return Some(format!("match_{}", base));
    }
    // Position of this referent among same-base entries.
    let idx = entries
        .iter()
        .enumerate()
        .filter(|(_, (b, o))| *b == base && *o == name)
        .map(|(i, _)| i)
        .next()
        .unwrap_or(same[0]);
    Some(format!("match_{}__{}", base, idx))
}

/// Channel index for a lexer rule's `-> channel(X)` command: numeric
/// args pass through literally (ANTLR `channel(2)`), named channels map
/// to 1-based indices in `Grammar::channels()` order. Rules without a
/// channel command get `0` (the default channel).
pub(crate) fn channel_expr(pg: &ProcessedGrammar, rule: &crate::grammar::ast::Rule) -> String {
    let Some(arg) = rule
        .commands
        .iter()
        .find(|c| c.name == "channel")
        .and_then(|c| c.arg.as_deref())
    else {
        return "0".to_string();
    };
    if arg.chars().all(|c| c.is_ascii_digit()) {
        return arg.to_string();
    }
    match pg.grammar.channels().iter().position(|c| c.name == arg) {
        Some(i) => (i + 1).to_string(),
        // Undeclared name — still off the default channel.
        None => "1".to_string(),
    }
}

/// True when a rule's alternatives need ordered backtracking trials instead of
/// a plain first-token dispatch: either an alternative has an opaque first
/// element (its viability can't be decided by looking at the current token),
/// or two alternatives share the same first token (a dispatch arm would be
/// unreachable / a duplicate `case`).
pub(crate) fn needs_alt_trials(rule: &crate::grammar::ast::Rule) -> bool {
    let mut seen = std::collections::HashSet::new();
    for alt in &rule.alternatives {
        match alt_first_token(alt) {
            Some(key) => {
                if !seen.insert(key) {
                    return true;
                }
            }
            None => return true,
        }
    }
    false
}
