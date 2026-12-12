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
}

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
        _ => Err(anyhow!("Unsupported language: {}. Supported: rust, go, typescript, python, java, c, cpp, treesitter", lang)),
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
    Ok(())
}

struct CodeWriter {
    lines: Vec<String>,
    indent_level: usize,
    indent_str: String,
}

impl CodeWriter {
    fn new(indent_str: &str) -> Self {
        Self {
            lines: Vec::new(),
            indent_level: 0,
            indent_str: indent_str.to_string(),
        }
    }

    fn line(&mut self, s: &str) {
        if s.is_empty() {
            self.lines.push(String::new());
        } else {
            self.lines.push(format!("{}{}", self.indent_str.repeat(self.indent_level), s));
        }
    }

    fn blank(&mut self) {
        self.lines.push(String::new());
    }

    fn indent(&mut self) {
        self.indent_level += 1;
    }

    fn dedent(&mut self) {
        if self.indent_level > 0 {
            self.indent_level -= 1;
        }
    }

    fn to_string(&self) -> String {
        self.lines.join("\n")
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

pub(crate) fn camel_case(name: &str) -> String {
    let pascal = pascal_case(name);
    if let Some(c) = pascal.chars().next() {
        format!("{}{}", c.to_ascii_lowercase(), &pascal[c.len_utf8()..])
    } else {
        pascal
    }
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
