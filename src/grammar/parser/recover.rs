//! Error-recovery parsing path for `.g4` grammars: mirrors the strict
//! parser in the parent module but collects [`Diagnostic`]s and produces
//! partial grammars instead of aborting on the first error. Split from
//! `parser.rs` — both paths must be patched together for new syntax.

use super::{push_error_as_diagnostic, G4Parser};
use crate::core::Diagnostic;
use crate::grammar::ast::*;
use crate::grammar::lexer::{G4Token, G4TokenKind};

impl G4Parser {
    /// Parse with error recovery. Returns the partial grammar and a
    /// list of collected diagnostics. The grammar is `None` if the
    /// header itself could not be parsed.
    pub fn parse_recover(self) -> (Option<Grammar>, Vec<Diagnostic>) {
        let mut parser = self;
        let mut diagnostics = Vec::new();
        let grammar = parser.parse_grammar_recover(&mut diagnostics);
        if !parser.at_end() {
            let tok = parser.current().clone();
            diagnostics.push(
                Diagnostic::error(format!(
                    "Unexpected token {:?} ('{}'), expected end of input",
                    tok.kind, tok.text
                ))
                .at(tok.line, tok.col)
                .with_note("trailing input after last rule"),
            );
        }
        (grammar, diagnostics)
    }

    fn parse_grammar_recover(&mut self, diagnostics: &mut Vec<Diagnostic>) -> Option<Grammar> {
        let mut kind = GrammarKind::Combined;
        if self.peek_kind() == G4TokenKind::Lexer {
            self.advance();
            kind = GrammarKind::Lexer;
        } else if self.peek_kind() == G4TokenKind::Parser {
            self.advance();
            kind = GrammarKind::Parser;
        }

        self.expect_recover(G4TokenKind::Grammar, diagnostics)?;
        let name_tok = self.expect_recover(G4TokenKind::Id, diagnostics)?;
        let name = name_tok.text;
        self.expect_recover(G4TokenKind::Semi, diagnostics)?;

        let mut grammar = Grammar {
            name,
            kind,
            options: std::collections::HashMap::new(),
            token_specs: Vec::new(),
            channel_specs: Vec::new(),
            imports: Vec::new(),
            actions: Vec::new(),
            rules: Vec::new(),
        };

        let mut current_mode: Option<String> = None;

        while !self.at_end() {
            match self.peek_kind() {
                G4TokenKind::Options => {
                    if self.parse_options_recover(&mut grammar, diagnostics).is_none() {
                        self.sync_to_statement(diagnostics);
                    }
                }
                G4TokenKind::Tokens => {
                    if self.parse_tokens_recover(&mut grammar, diagnostics).is_none() {
                        self.sync_to_statement(diagnostics);
                    }
                }
                G4TokenKind::Channels => {
                    if self.parse_channels_recover(&mut grammar, diagnostics).is_none() {
                        self.sync_to_statement(diagnostics);
                    }
                }
                G4TokenKind::Import => {
                    if self.parse_import_recover(&mut grammar, diagnostics).is_none() {
                        self.sync_to_statement(diagnostics);
                    }
                }
                G4TokenKind::At => {
                    if self.parse_action_recover(&mut grammar, diagnostics).is_none() {
                        self.sync_to_statement(diagnostics);
                    }
                }
                G4TokenKind::Mode => match self.parse_mode_recover(diagnostics) {
                    Some(name) => current_mode = Some(name),
                    None => self.sync_to_statement(diagnostics),
                },
                _ => match self.parse_rule_recover(diagnostics) {
                    Some(mut rule) => {
                        rule.mode = current_mode.clone();
                        grammar.rules.push(rule);
                    }
                    None => self.sync_to_statement(diagnostics),
                },
            }
        }

        Some(grammar)
    }

    fn expect_recover(
        &mut self,
        kind: G4TokenKind,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<G4Token> {
        if self.peek_kind() == kind {
            Some(self.advance())
        } else {
            let tok = self.current().clone();
            diagnostics.push(
                Diagnostic::error(format!(
                    "Expected {} but found {:?} ('{}')",
                    kind, tok.kind, tok.text
                ))
                .at(tok.line, tok.col)
                .with_note(format!("expected {}", kind)),
            );
            None
        }
    }

    fn sync_to_statement(&mut self, diagnostics: &mut Vec<Diagnostic>) {
        while !self.at_end() && self.peek_kind() != G4TokenKind::Semi {
            self.advance();
        }
        if self.peek_kind() == G4TokenKind::Semi {
            self.advance();
        } else if !self.at_end() {
            // Stuck on a malformed rule; advance one token to make progress.
            self.advance();
            let tok = self.current().clone();
            diagnostics.push(
                Diagnostic::warning("unable to synchronize; advanced past unexpected token")
                    .at(tok.line, tok.col),
            );
        }
    }

    fn parse_options_recover(
        &mut self,
        grammar: &mut Grammar,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<()> {
        self.parse_options_block_recover(&mut grammar.options, diagnostics);
        Some(())
    }

    /// Recover-mode `options { k = v; ... }` block shared by grammar-
    /// and rule-level options specs. Always returns `Some(())`-equivalent
    /// progress — mismatches become diagnostics, not aborts.
    fn parse_options_block_recover(
        &mut self,
        options: &mut std::collections::HashMap<String, String>,
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        if self.expect_recover(G4TokenKind::Options, diagnostics).is_none() {
            return;
        }
        if self.expect_recover(G4TokenKind::Lbrace, diagnostics).is_none() {
            return;
        }
        while self.peek_kind() != G4TokenKind::Rbrace && !self.at_end() {
            let Some(key) = self.expect_recover(G4TokenKind::Id, diagnostics) else {
                break;
            };
            let _ = self.expect_recover(G4TokenKind::Assign, diagnostics);
            let value = match self.peek_kind() {
                G4TokenKind::Id
                | G4TokenKind::StringLit
                | G4TokenKind::IntLit
                | G4TokenKind::Action => {
                    self.advance().text
                }
                _ => {
                    let tok = self.current().clone();
                    diagnostics.push(
                        Diagnostic::error("expected option value")
                            .at(tok.line, tok.col),
                    );
                    break;
                }
            };
            let _ = self.expect_recover(G4TokenKind::Semi, diagnostics);
            options.insert(key.text, value);
        }
        let _ = self.expect_recover(G4TokenKind::Rbrace, diagnostics);
    }

    fn parse_tokens_recover(
        &mut self,
        grammar: &mut Grammar,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<()> {
        self.expect_recover(G4TokenKind::Tokens, diagnostics)?;
        self.expect_recover(G4TokenKind::Lbrace, diagnostics)?;
        while self.peek_kind() != G4TokenKind::Rbrace && !self.at_end() {
            let id = self.expect_recover(G4TokenKind::Id, diagnostics)?;
            grammar.token_specs.push(id.text);
            let _ = self.match_kind(G4TokenKind::Comma);
        }
        self.expect_recover(G4TokenKind::Rbrace, diagnostics)?;
        Some(())
    }

    fn parse_channels_recover(
        &mut self,
        grammar: &mut Grammar,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<()> {
        self.expect_recover(G4TokenKind::Channels, diagnostics)?;
        self.expect_recover(G4TokenKind::Lbrace, diagnostics)?;
        while self.peek_kind() != G4TokenKind::Rbrace && !self.at_end() {
            let id = self.expect_recover(G4TokenKind::Id, diagnostics)?;
            grammar.channel_specs.push(id.text);
            let _ = self.match_kind(G4TokenKind::Comma);
        }
        self.expect_recover(G4TokenKind::Rbrace, diagnostics)?;
        Some(())
    }

    fn parse_import_recover(
        &mut self,
        grammar: &mut Grammar,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<()> {
        self.expect_recover(G4TokenKind::Import, diagnostics)?;
        loop {
            if let Some(tok) = self.expect_recover(G4TokenKind::Id, diagnostics) {
                if !grammar.imports.contains(&tok.text) {
                    grammar.imports.push(tok.text);
                }
            } else {
                return None;
            }
            if self.match_kind(G4TokenKind::Comma).is_none() {
                break;
            }
        }
        self.expect_recover(G4TokenKind::Semi, diagnostics)?;
        Some(())
    }

    fn parse_action_recover(
        &mut self,
        grammar: &mut Grammar,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<()> {
        self.expect_recover(G4TokenKind::At, diagnostics)?;
        // Scope names like `parser`/`lexer` in `@parser::members` lex as
        // keyword tokens, not Id — accept them alongside plain identifiers.
        let scope = if matches!(
            self.peek_kind(),
            G4TokenKind::Id | G4TokenKind::Parser | G4TokenKind::Lexer
        ) && self
            .tokens
            .get(self.pos + 1)
            .map(|t| t.kind)
            == Some(G4TokenKind::Colon)
        {
            let s = self.advance().text;
            self.advance();
            Some(s)
        } else {
            None
        };
        let name = self.expect_recover(G4TokenKind::Id, diagnostics)?.text;
        let content = self.expect_recover(G4TokenKind::Action, diagnostics)?.text;
        grammar.actions.push(GrammarAction {
            scope,
            name,
            content,
        });
        Some(())
    }

    fn parse_mode_recover(&mut self, diagnostics: &mut Vec<Diagnostic>) -> Option<String> {
        self.advance();
        let name = self.expect_recover(G4TokenKind::Id, diagnostics)?.text;
        self.expect_recover(G4TokenKind::Semi, diagnostics)?;
        Some(name)
    }

    fn parse_rule_recover(&mut self, diagnostics: &mut Vec<Diagnostic>) -> Option<Rule> {
        let mut modifiers = Vec::new();
        let mut is_fragment = false;

        while matches!(
            self.peek_kind(),
            G4TokenKind::Fragment
                | G4TokenKind::Protected
                | G4TokenKind::Public
                | G4TokenKind::Private
        ) {
            match self.peek_kind() {
                G4TokenKind::Fragment => {
                    self.advance();
                    is_fragment = true;
                    modifiers.push(RuleModifier::Fragment);
                }
                G4TokenKind::Protected => {
                    self.advance();
                    modifiers.push(RuleModifier::Protected);
                }
                G4TokenKind::Public => {
                    self.advance();
                    modifiers.push(RuleModifier::Public);
                }
                G4TokenKind::Private => {
                    self.advance();
                    modifiers.push(RuleModifier::Private);
                }
                _ => unreachable!(),
            }
        }

        let name_tok = self.expect_recover(G4TokenKind::Id, diagnostics)?;
        let name = name_tok.text;
        let is_lexer = is_fragment || name.chars().next().is_some_and(|c| c.is_uppercase());

        // ANTLR `argActionBlock`: action block directly after the rule name.
        if self.peek_kind() == G4TokenKind::Action {
            self.advance();
        }

        let mut return_type = None;
        let mut locals_decl = None;
        let mut throws = Vec::new();
        let mut rule_options = std::collections::HashMap::new();

        if !is_lexer {
            if self.match_kind(G4TokenKind::Lbrack).is_some() {
                match self.read_until_matching_bracket() {
                    Ok(content) => return_type = Some(content),
                    Err(e) => push_error_as_diagnostic(diagnostics, &e),
                }
                let _ = self.expect_recover(G4TokenKind::Rbrack, diagnostics);
            }

            if self.match_kind(G4TokenKind::Returns).is_some() {
                if self.expect_recover(G4TokenKind::Lbrack, diagnostics).is_none() {
                    return self.make_partial_rule(name, is_fragment, modifiers, return_type, locals_decl, throws);
                }
                match self.read_until_matching_bracket() {
                    Ok(content) => return_type = Some(content),
                    Err(e) => push_error_as_diagnostic(diagnostics, &e),
                }
                let _ = self.expect_recover(G4TokenKind::Rbrack, diagnostics);
            }

            if self.peek_kind() == G4TokenKind::Throws {
                self.advance();
                while let Some(t) = self.expect_recover(G4TokenKind::Id, diagnostics) {
                    throws.push(t.text);
                    if self.match_kind(G4TokenKind::Comma).is_none() {
                        break;
                    }
                }
            }

            if self.peek_kind() == G4TokenKind::Locals {
                self.advance();
                if self.expect_recover(G4TokenKind::Lbrack, diagnostics).is_none() {
                    return self.make_partial_rule(name, is_fragment, modifiers, return_type, locals_decl, throws);
                }
                match self.read_until_matching_bracket() {
                    Ok(content) => locals_decl = Some(content),
                    Err(e) => push_error_as_diagnostic(diagnostics, &e),
                }
                let _ = self.expect_recover(G4TokenKind::Rbrack, diagnostics);
            }
        }

        // ANTLR `rulePrequel*`: `options { ... }` and `@action { ... }`
        // in any order/repetition before the colon (the only clause
        // position for lexer rules).
        loop {
            match self.peek_kind() {
                G4TokenKind::Options => {
                    self.parse_options_block_recover(&mut rule_options, diagnostics);
                }
                G4TokenKind::At => {
                    self.advance();
                    if self.expect_recover(G4TokenKind::Id, diagnostics).is_none() {
                        break;
                    }
                    if self.expect_recover(G4TokenKind::Action, diagnostics).is_none() {
                        break;
                    }
                }
                _ => break,
            }
        }

        if self.expect_recover(G4TokenKind::Colon, diagnostics).is_none() {
            return self.make_partial_rule(name, is_fragment, modifiers, return_type, locals_decl, throws);
        }

        let alternatives = if is_lexer {
            match self.parse_lexer_alternatives() {
                Ok(alts) => alts,
                Err(e) => {
                    push_error_as_diagnostic(diagnostics, &e);
                    Vec::new()
                }
            }
        } else {
            match self.parse_parser_alternatives() {
                Ok(alts) => alts,
                Err(e) => {
                    push_error_as_diagnostic(diagnostics, &e);
                    Vec::new()
                }
            }
        };

        let mut commands = Vec::new();
        if self.match_kind(G4TokenKind::Rarrow).is_some() {
            loop {
                // `mode` lexes as a keyword but is also a valid lexer-command
                // name (`-> mode(X)`), so accept it alongside identifiers.
                let cmd_name = match self.peek_kind() {
                    G4TokenKind::Id | G4TokenKind::Mode => self.advance().text,
                    _ => {
                        let tok = self.current().clone();
                        diagnostics.push(
                            Diagnostic::error("Expected lexer command name")
                                .at(tok.line, tok.col),
                        );
                        break;
                    }
                };
                let arg = if self.match_kind(G4TokenKind::Lparen).is_some() {
                    // `channel(2)` numeric args alongside identifier args.
                    let arg = match self.peek_kind() {
                        G4TokenKind::Id | G4TokenKind::IntLit | G4TokenKind::StringLit => {
                            Some(self.advance().text)
                        }
                        _ => {
                            let tok = self.current().clone();
                            diagnostics.push(
                                Diagnostic::error("Expected lexer command argument")
                                    .at(tok.line, tok.col),
                            );
                            let _ = self.expect_recover(G4TokenKind::Rparen, diagnostics);
                            None
                        }
                    };
                    let _ = self.expect_recover(G4TokenKind::Rparen, diagnostics);
                    arg
                } else {
                    None
                };
                commands.push(LexerCommand::new(&cmd_name, arg));
                if self.match_kind(G4TokenKind::Comma).is_none() {
                    break;
                }
            }
        }

        let _ = self.expect_recover(G4TokenKind::Semi, diagnostics);
        self.skip_exception_group_recover(diagnostics);

        Some(Rule {
            name,
            is_fragment,
            modifiers,
            return_type,
            locals_decl,
            throws,
            alternatives,
            commands,
            options: rule_options,
            mode: None,
        })
    }

    /// Recover-mode `exceptionGroup` skip — best-effort, diagnostics on
    /// malformed `catch`/`finally` clauses but never fatal.
    fn skip_exception_group_recover(&mut self, diagnostics: &mut Vec<Diagnostic>) {
        loop {
            let next_is = |kind: G4TokenKind| {
                self.tokens.get(self.pos + 1).is_some_and(|t| t.kind == kind)
            };
            let is_catch = self.peek_kind() == G4TokenKind::Id
                && self.current().text == "catch"
                && (next_is(G4TokenKind::Lbrack) || next_is(G4TokenKind::Action));
            let is_finally = self.peek_kind() == G4TokenKind::Id
                && self.current().text == "finally"
                && next_is(G4TokenKind::Action);
            if !is_catch && !is_finally {
                break;
            }
            self.advance();
            if is_catch && self.match_kind(G4TokenKind::Lbrack).is_some() {
                let _ = self.expect_recover(G4TokenKind::BracketContent, diagnostics);
                let _ = self.expect_recover(G4TokenKind::Rbrack, diagnostics);
            }
            let _ = self.expect_recover(G4TokenKind::Action, diagnostics);
        }
    }

    fn make_partial_rule(
        &self,
        name: String,
        is_fragment: bool,
        modifiers: Vec<RuleModifier>,
        return_type: Option<String>,
        locals_decl: Option<String>,
        throws: Vec<String>,
    ) -> Option<Rule> {
        if name.is_empty() {
            None
        } else {
            Some(Rule {
                name,
                is_fragment,
                modifiers,
                return_type,
                locals_decl,
                throws,
                alternatives: Vec::new(),
                commands: Vec::new(),
                options: std::collections::HashMap::new(),
                mode: None,
            })
        }
    }
}
