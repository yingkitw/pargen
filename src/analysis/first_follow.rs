use crate::grammar::ast::*;
use std::collections::{HashMap, HashSet};
use anyhow::Result;

#[derive(Debug, Clone)]
pub struct ProcessedGrammar {
    pub grammar: Grammar,
    pub first_sets: HashMap<String, HashSet<String>>,
    pub follow_sets: HashMap<String, HashSet<String>>,
    pub transformed_rules: Vec<Rule>,
    pub implicit_tokens: Vec<String>,
    /// `(token_name, literal)` pairs for implicit tokens, deduplicated by
    /// name in the same order as `implicit_tokens`. Codegen needs the real
    /// literal text — it cannot be recovered from the generated name
    /// (`Lbrace` does not encode `'{'`).
    pub implicit_literals: Vec<(String, String)>,
}

impl ProcessedGrammar {
    pub fn process(grammar: Grammar) -> Result<Self> {
        let (implicit_tokens, implicit_literals) = Self::collect_implicit_tokens(&grammar);
        Self::validate_lexer_commands(&grammar, &implicit_tokens)?;
        let first_sets = compute_first_sets(&grammar, &implicit_tokens);
        let follow_sets = compute_follow_sets(&grammar, &first_sets, &implicit_tokens);
        let transformed_rules = eliminate_left_recursion(&grammar.rules.iter().filter(|r| r.is_parser_rule()).cloned().collect::<Vec<_>>());

        Ok(Self {
            grammar,
            first_sets,
            follow_sets,
            transformed_rules,
            implicit_tokens,
            implicit_literals,
        })
    }

    pub fn parser_rules(&self) -> Vec<&Rule> {
        self.transformed_rules.iter().chain(
            self.grammar.rules.iter().filter(|r| r.is_parser_rule() && !self.transformed_rules.iter().any(|tr| tr.name == r.name))
        ).collect()
    }

    pub fn lexer_rules(&self) -> Vec<&Rule> {
        self.grammar.lexer_rules()
    }

    pub fn all_tokens(&self) -> Vec<String> {
        let mut tokens = self.grammar.token_specs.clone();
        for rule in self.lexer_rules() {
            if !tokens.contains(&rule.name) {
                tokens.push(rule.name.clone());
            }
        }
        for tok in &self.implicit_tokens {
            if !tokens.contains(tok) {
                tokens.push(tok.clone());
            }
        }
        tokens
    }

    /// Literal text for an implicit token name, if present.
    pub fn implicit_literal(&self, token_name: &str) -> Option<&str> {
        self.implicit_literals
            .iter()
            .find(|(n, _)| n == token_name)
            .map(|(_, l)| l.as_str())
    }

    /// `-> type(X)` must name a real token type — a lexer rule, a
    /// `tokens { ... }` spec, or an implicit literal token. Anything
    /// else would emit a reference to a nonexistent enum variant in
    /// every target. Mode/channel command args need no validation:
    /// undeclared modes and channels are auto-collected. Command names
    /// must be in ANTLR's set — an unknown name (e.g. a `skpi` typo)
    /// would otherwise be silently ignored by every target.
    fn validate_lexer_commands(grammar: &Grammar, implicit_tokens: &[String]) -> Result<()> {
        const KNOWN_COMMANDS: &[&str] = &[
            "skip", "channel", "mode", "pushMode", "popMode", "type", "more",
        ];
        let mut valid: HashSet<&str> = grammar
            .token_specs
            .iter()
            .map(String::as_str)
            .collect();
        valid.extend(grammar.lexer_rules().iter().map(|r| r.name.as_str()));
        valid.extend(implicit_tokens.iter().map(String::as_str));

        for rule in grammar.lexer_rules() {
            for cmd in &rule.commands {
                if !KNOWN_COMMANDS.contains(&cmd.name.as_str()) {
                    anyhow::bail!(
                        "lexer rule {}: unknown lexer command `-> {}` (expected one of: {})",
                        rule.name,
                        cmd.name,
                        KNOWN_COMMANDS.join(", ")
                    );
                }
                if cmd.name == "type"
                    && let Some(arg) = &cmd.arg
                    && !valid.contains(arg.as_str())
                {
                    anyhow::bail!(
                        "lexer rule {}: `-> type({})` names an unknown token type",
                        rule.name,
                        arg
                    );
                }
            }
        }
        Ok(())
    }

    fn collect_implicit_tokens(grammar: &Grammar) -> (Vec<String>, Vec<(String, String)>) {
        let mut implicit = Vec::new();
        let mut literals = Vec::new();
        let visitor = GrammarVisitor::new(grammar);
        for lit in visitor.collect_string_literals() {
            let name = string_literal_to_token_name(&lit);
            if grammar.rules.iter().any(|r| r.name == name) || implicit.contains(&name) {
                continue;
            }
            implicit.push(name.clone());
            literals.push((name, lit));
        }
        (implicit, literals)
    }
}

pub fn string_literal_to_token_name(lit: &str) -> String {
    if lit.is_empty() {
        return "EMPTY".to_string();
    }
    let mut name = String::new();
    for c in lit.chars() {
        match c {
            '+' => name.push_str("Plus"),
            '-' => name.push_str("Minus"),
            '*' => name.push_str("Star"),
            '/' => name.push_str("Slash"),
            '=' => name.push_str("Assign"),
            '!' => name.push_str("Bang"),
            '<' => name.push_str("Lt"),
            '>' => name.push_str("Gt"),
            '&' => name.push_str("Amp"),
            '|' => name.push_str("Pipe"),
            '^' => name.push_str("Caret"),
            '%' => name.push_str("Percent"),
            '(' => name.push_str("Lparen"),
            ')' => name.push_str("Rparen"),
            '[' => name.push_str("Lbrack"),
            ']' => name.push_str("Rbrack"),
            '{' => name.push_str("Lbrace"),
            '}' => name.push_str("Rbrace"),
            ';' => name.push_str("Semi"),
            ':' => name.push_str("Colon"),
            ',' => name.push_str("Comma"),
            '.' => name.push_str("Dot"),
            '@' => name.push_str("At"),
            '#' => name.push_str("Hash"),
            '~' => name.push_str("Tilde"),
            '?' => name.push_str("Question"),
            ' ' | '\t' | '\n' | '\r' => {}
            c if c.is_ascii_alphanumeric() => name.push(c.to_ascii_uppercase()),
            _ => {
                name.push('U');
                for b in (c as u32).to_be_bytes() {
                    name.push_str(&format!("{:02X}", b));
                }
            }
        }
    }
    let name = if name.is_empty() {
        "EMPTY".to_string()
    } else {
        name
    };
    // Token names must be valid identifiers in every target language —
    // a literal like '0' or '1st' would otherwise produce "0"/"1ST",
    // which cannot be used as e.g. a Rust enum variant.
    if name.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("T{}", name)
    } else {
        name
    }
}

pub fn compute_first_sets(
    grammar: &Grammar,
    implicit_tokens: &[String],
) -> HashMap<String, HashSet<String>> {
    let mut first: HashMap<String, HashSet<String>> = HashMap::new();

    for rule in &grammar.rules {
        if rule.is_lexer_rule() {
            first.entry(rule.name.clone()).or_default().insert(rule.name.clone());
        }
    }
    for tok in implicit_tokens {
        first.entry(tok.clone()).or_default().insert(tok.clone());
    }
    for tok in &grammar.token_specs {
        first.entry(tok.clone()).or_default().insert(tok.clone());
    }
    for rule in &grammar.rules {
        if rule.is_parser_rule() {
            first.entry(rule.name.clone()).or_default();
        }
    }

    let mut changed = true;
    while changed {
        changed = false;
        for rule in &grammar.rules {
            if rule.is_lexer_rule() {
                continue;
            }
            let rule_name = &rule.name;
            for alt in &rule.alternatives {
                let alt_first = first_of_alternative(&alt.elements, &first, implicit_tokens);
                let entry = first.entry(rule_name.clone()).or_default();
                for t in &alt_first {
                    if !entry.contains(t) {
                        entry.insert(t.clone());
                        changed = true;
                    }
                }
            }
        }
    }

    first
}

pub fn first_of_alternative(
    elements: &[Element],
    first_sets: &HashMap<String, HashSet<String>>,
    implicit_tokens: &[String],
) -> HashSet<String> {
    let mut result = HashSet::new();
    let mut all_nullable = true;

    for elem in elements {
        match &elem.kind {
            ElementKind::RuleRef(name) => {
                if let Some(s) = first_sets.get(name) {
                    result.extend(s.iter().cloned());
                }
                all_nullable = false;
                break;
            }
            ElementKind::TokenRef(name) => {
                result.insert(name.clone());
                all_nullable = false;
                break;
            }
            ElementKind::StringLiteral(lit) => {
                let tok_name = string_literal_to_token_name(lit);
                if implicit_tokens.contains(&tok_name) || !result.contains(&tok_name) {
                    result.insert(tok_name);
                }
                all_nullable = false;
                break;
            }
            ElementKind::Optional(block) | ElementKind::ZeroOrMore(block) => {
                for alt in &block.alternatives {
                    let alt_first = first_of_alternative(&alt.elements, first_sets, implicit_tokens);
                    result.extend(alt_first);
                }
            }
            ElementKind::OneOrMore(block) => {
                for alt in &block.alternatives {
                    let alt_first = first_of_alternative(&alt.elements, first_sets, implicit_tokens);
                    result.extend(alt_first);
                }
                all_nullable = false;
            }
            ElementKind::Group(block) => {
                let mut group_nullable = true;
                for alt in &block.alternatives {
                    let alt_first = first_of_alternative(&alt.elements, first_sets, implicit_tokens);
                    result.extend(alt_first);
                    if !alt.elements.is_empty() {
                        group_nullable = false;
                    }
                }
                if !group_nullable {
                    all_nullable = false;
                }
            }
            ElementKind::Dot => {
                result.insert("__DOT__".to_string());
                all_nullable = false;
                break;
            }
            ElementKind::Action(_) | ElementKind::Predicate(_) => {}
            ElementKind::Range(_, _) => {
                result.insert("__RANGE__".to_string());
                all_nullable = false;
                break;
            }
            ElementKind::CharSet(_) => {
                result.insert("__CHARSET__".to_string());
                all_nullable = false;
                break;
            }
            ElementKind::Not(_) => {
                result.insert("__NOT__".to_string());
                all_nullable = false;
                break;
            }
        }
    }

    if all_nullable && elements.is_empty() {
        result.insert("__EPSILON__".to_string());
    }

    result
}

pub fn compute_follow_sets(
    grammar: &Grammar,
    first_sets: &HashMap<String, HashSet<String>>,
    implicit_tokens: &[String],
) -> HashMap<String, HashSet<String>> {
    let mut follow: HashMap<String, HashSet<String>> = HashMap::new();

    if let Some(start) = grammar.start_rule() {
        follow.entry(start.name.clone()).or_default().insert("$EOF".to_string());
    }

    for rule in &grammar.rules {
        follow.entry(rule.name.clone()).or_default();
    }

    let mut changed = true;
    while changed {
        changed = false;
        for rule in &grammar.rules {
            if rule.is_lexer_rule() {
                continue;
            }
            for alt in &rule.alternatives {
                let elems = &alt.elements;
                for (i, elem) in elems.iter().enumerate() {
                    if let ElementKind::RuleRef(ref_name) = &elem.kind {
                        let rest: Vec<Element> = elems[i + 1..].to_vec();
                        let rest_first = first_of_alternative(
                            &rest,
                            first_sets,
                            implicit_tokens,
                        );

                        let parent_follow = if rest_first.contains("__EPSILON__") || rest.is_empty() {
                            follow.get(&rule.name).cloned().unwrap_or_default()
                        } else {
                            HashSet::new()
                        };

                        let follow_entry = follow.entry(ref_name.clone()).or_default();
                        for t in &rest_first {
                            if t != "__EPSILON__" && !follow_entry.contains(t) {
                                follow_entry.insert(t.clone());
                                changed = true;
                            }
                        }

                        for t in &parent_follow {
                            if !follow_entry.contains(t) {
                                follow_entry.insert(t.clone());
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
    }

    follow
}

use super::left_rec::eliminate_left_recursion;

#[cfg(test)]
mod tests {
    use super::string_literal_to_token_name;

    #[test]
    fn test_literal_names_customary_punctuation() {
        assert_eq!(string_literal_to_token_name("+"), "Plus");
        assert_eq!(string_literal_to_token_name("("), "Lparen");
        assert_eq!(string_literal_to_token_name("{"), "Lbrace");
        assert_eq!(string_literal_to_token_name("true"), "TRUE");
    }

    #[test]
    fn test_literal_names_never_start_with_digit() {
        // '0' → "T0", '1st' → "T1ST" — valid identifiers in all targets.
        assert_eq!(string_literal_to_token_name("0"), "T0");
        assert_eq!(string_literal_to_token_name("1st"), "T1ST");
        for lit in ["0", "9", "42", "3.14"] {
            let name = string_literal_to_token_name(lit);
            assert!(
                !name.chars().next().unwrap().is_ascii_digit(),
                "token name {:?} for literal {:?} starts with a digit",
                name,
                lit
            );
        }
    }

    #[test]
    fn test_literal_names_non_alnum_fallback() {
        // Non-alphanumeric chars fall back to U + hex codepoint.
        let name = string_literal_to_token_name("\\");
        assert!(name.starts_with('U'));
        assert!(name.chars().all(|c| c.is_ascii_alphanumeric()));
    }

    #[test]
    fn test_literal_names_empty_and_unicode() {
        assert_eq!(string_literal_to_token_name(""), "EMPTY");
        // Multi-byte char → U + UTF-32BE hex bytes.
        let name = string_literal_to_token_name("é");
        assert!(name.starts_with('U'));
        assert!(name.chars().all(|c| c.is_ascii_alphanumeric()));
    }

    #[test]
    fn test_literal_names_all_punctuation_arms() {
        // Every mapped punctuation arm produces its CamelCase suffix.
        for (lit, suffix) in [
            ("+", "Plus"), ("-", "Minus"), ("*", "Star"), ("/", "Slash"),
            ("=", "Assign"), ("!", "Bang"), ("<", "Lt"), (">", "Gt"),
            ("&", "Amp"), ("|", "Pipe"), ("^", "Caret"), ("%", "Percent"),
            ("(", "Lparen"), (")", "Rparen"), ("[", "Lbrack"), ("]", "Rbrack"),
            ("{", "Lbrace"), ("}", "Rbrace"), (";", "Semi"), (":", "Colon"),
            (",", "Comma"), (".", "Dot"), ("@", "At"), ("#", "Hash"),
            ("~", "Tilde"), ("?", "Question"),
        ] {
            assert_eq!(string_literal_to_token_name(lit), suffix, "literal {lit:?}");
        }
        // Whitespace-only literal strips to empty -> EMPTY.
        assert_eq!(string_literal_to_token_name(" \t"), "EMPTY");
    }

    #[test]
    fn test_first_follow_sets_via_process() {
        // Exercises compute_first_sets / compute_follow_sets including
        // nullable-prefix and epsilon paths through the public pipeline.
        let src = r#"grammar FF;
s: a b | ;
a: 'x' b?;
b: 'y' | 'z';
"#;
        let grammar = crate::parse_grammar_source(src).unwrap();
        let pg = crate::analysis::ProcessedGrammar::process(grammar).unwrap();
        assert!(pg.first_sets.contains_key("s"));
        assert!(pg.first_sets.contains_key("a"));
        assert!(pg.follow_sets.contains_key("s"));
        // 's' can start with 'x' (via a) or be empty.
        let s_first = &pg.first_sets["s"];
        assert!(s_first.iter().any(|t| t.contains("x") || t.contains("X")));
    }
}
