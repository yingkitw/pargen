use crate::core::{Diagnostic, DiagnosticSeverity, Error};
use crate::grammar::ast::*;
use crate::grammar::lexer::{G4Token, G4TokenKind};

pub struct G4Parser {
    tokens: Vec<G4Token>,
    pos: usize,
}

impl G4Parser {
    pub fn new(tokens: Vec<G4Token>) -> Self {
        Self {
            tokens,
            pos: 0,
        }
    }

    pub fn parse(mut self) -> crate::core::Result<Grammar> {
        let grammar = self.parse_grammar()?;
        if !self.at_end() {
            let tok = self.current();
            return Err(Error::parser(
                tok.line, tok.col,
                format!("Unexpected token {:?} ('{}'), expected end of input", tok.kind, tok.text)
            ));
        }
        Ok(grammar)
    }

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

    fn current(&self) -> &G4Token {
        self.tokens.get(self.pos).unwrap_or_else(|| {
            self.tokens.last().expect("token stream always ends with EOF")
        })
    }

    fn peek_kind(&self) -> G4TokenKind {
        self.current().kind
    }

    fn at_end(&self) -> bool {
        self.peek_kind() == G4TokenKind::Eof
    }

    fn advance(&mut self) -> G4Token {
        let tok = self.current().clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        tok
    }

    fn expect(&mut self, kind: G4TokenKind) -> crate::core::Result<G4Token> {
        if self.peek_kind() == kind {
            Ok(self.advance())
        } else {
            let tok = self.current();
            Err(Error::parser(
                tok.line, tok.col,
                format!("Expected {} but found {:?} ('{}')", kind, tok.kind, tok.text)
            ))
        }
    }

    fn match_kind(&mut self, kind: G4TokenKind) -> Option<G4Token> {
        if self.peek_kind() == kind {
            Some(self.advance())
        } else {
            None
        }
    }

    fn parse_grammar(&mut self) -> crate::core::Result<Grammar> {
        let mut kind = GrammarKind::Combined;
        if self.peek_kind() == G4TokenKind::Lexer {
            self.advance();
            kind = GrammarKind::Lexer;
        } else if self.peek_kind() == G4TokenKind::Parser {
            self.advance();
            kind = GrammarKind::Parser;
        }

        self.expect(G4TokenKind::Grammar)?;
        let name_tok = self.expect(G4TokenKind::Id)?;
        let name = name_tok.text;
        self.expect(G4TokenKind::Semi)?;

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
                    self.parse_options(&mut grammar)?;
                }
                G4TokenKind::Tokens => {
                    self.parse_tokens(&mut grammar)?;
                }
                G4TokenKind::Channels => {
                    self.parse_channels(&mut grammar)?;
                }
                G4TokenKind::Import => {
                    self.parse_import(&mut grammar)?;
                }
                G4TokenKind::At => {
                    self.parse_action(&mut grammar)?;
                }
                G4TokenKind::Mode => {
                    current_mode = Some(self.parse_mode(&mut grammar)?);
                }
                _ => {
                    let mut rule = self.parse_rule()?;
                    rule.mode = current_mode.clone();
                    grammar.rules.push(rule);
                }
            }
        }

        Ok(grammar)
    }

    #[cfg(test)]
    fn test_parse(source: &str) -> crate::core::Result<Grammar> {
        let lexer = super::lexer::G4Lexer::new(source);
        let tokens = lexer.tokenize()?;
        Self::new(tokens).parse()
    }

    fn parse_options(&mut self, grammar: &mut Grammar) -> crate::core::Result<()> {
        self.parse_options_into(&mut grammar.options)
    }

    /// Shared `options { k = v; ... }` block parser used for both
    /// grammar-level and rule-level options specs.
    fn parse_options_into(
        &mut self,
        options: &mut std::collections::HashMap<String, String>,
    ) -> crate::core::Result<()> {
        self.expect(G4TokenKind::Options)?;
        self.expect(G4TokenKind::Lbrace)?;
        while self.peek_kind() != G4TokenKind::Rbrace && !self.at_end() {
            let key = self.expect(G4TokenKind::Id)?.text;
            self.expect(G4TokenKind::Assign)?;
            let value = match self.peek_kind() {
                G4TokenKind::Id => self.advance().text,
                G4TokenKind::StringLit => self.advance().text,
                G4TokenKind::IntLit => self.advance().text,
                // `key = { ... }` action-block option values (e.g.
                // `contextSuperClass`) — the `{...}` lexes as Action here.
                G4TokenKind::Action => self.advance().text,
                _ => {
                    let tok = self.current();
                    return Err(Error::parser(
                        tok.line, tok.col,
                        "Expected option value"
                    ))
                }
            };
            self.expect(G4TokenKind::Semi)?;
            options.insert(key, value);
        }
        self.expect(G4TokenKind::Rbrace)?;
        Ok(())
    }

    fn parse_tokens(&mut self, grammar: &mut Grammar) -> crate::core::Result<()> {
        self.expect(G4TokenKind::Tokens)?;
        self.expect(G4TokenKind::Lbrace)?;
        while self.peek_kind() != G4TokenKind::Rbrace && !self.at_end() {
            let id = self.expect(G4TokenKind::Id)?.text;
            grammar.token_specs.push(id);
            let _ = self.match_kind(G4TokenKind::Comma);
        }
        self.expect(G4TokenKind::Rbrace)?;
        Ok(())
    }

    fn parse_channels(&mut self, grammar: &mut Grammar) -> crate::core::Result<()> {
        self.expect(G4TokenKind::Channels)?;
        self.expect(G4TokenKind::Lbrace)?;
        while self.peek_kind() != G4TokenKind::Rbrace && !self.at_end() {
            let id = self.expect(G4TokenKind::Id)?.text;
            grammar.channel_specs.push(id);
            let _ = self.match_kind(G4TokenKind::Comma);
        }
        self.expect(G4TokenKind::Rbrace)?;
        Ok(())
    }

    fn parse_import(&mut self, grammar: &mut Grammar) -> crate::core::Result<()> {
        self.expect(G4TokenKind::Import)?;
        loop {
            let name = self.expect(G4TokenKind::Id)?.text;
            if !grammar.imports.contains(&name) {
                grammar.imports.push(name);
            }
            if self.match_kind(G4TokenKind::Comma).is_none() {
                break;
            }
        }
        self.expect(G4TokenKind::Semi)?;
        Ok(())
    }

    fn parse_action(&mut self, grammar: &mut Grammar) -> crate::core::Result<()> {
        self.expect(G4TokenKind::At)?;
        // `parser`/`lexer` in `@parser::members` lex as keyword tokens.
        let scope = if matches!(
            self.peek_kind(),
            G4TokenKind::Id | G4TokenKind::Parser | G4TokenKind::Lexer
        ) && self.tokens.get(self.pos + 1).map(|t| t.kind) == Some(G4TokenKind::Colon)
        {
            let s = self.advance().text;
            self.advance();
            Some(s)
        } else {
            None
        };
        let name = self.expect(G4TokenKind::Id)?.text;
        let content = self.expect(G4TokenKind::Action)?.text;
        grammar.actions.push(GrammarAction {
            scope,
            name,
            content,
        });
        Ok(())
    }

    fn parse_mode(&mut self, _grammar: &mut Grammar) -> crate::core::Result<String> {
        self.advance();
        let name = self.expect(G4TokenKind::Id)?.text;
        self.expect(G4TokenKind::Semi)?;
        Ok(name)
    }

    fn parse_rule(&mut self) -> crate::core::Result<Rule> {
        let mut modifiers = Vec::new();
        let mut is_fragment = false;

        while matches!(
            self.peek_kind(),
            G4TokenKind::Fragment | G4TokenKind::Protected | G4TokenKind::Public | G4TokenKind::Private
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

        let name = self.expect(G4TokenKind::Id)?.text;
        let is_lexer = is_fragment || name.chars().next().is_some_and(|c| c.is_uppercase());

        // ANTLR `argActionBlock`: an action block may directly follow the
        // rule name (`r {init} : ...`).
        if self.peek_kind() == G4TokenKind::Action {
            self.advance();
        }

        let mut return_type = None;
        let mut locals_decl = None;
        let mut throws = Vec::new();
        let mut rule_options = std::collections::HashMap::new();

        if !is_lexer {
            if self.match_kind(G4TokenKind::Lbrack).is_some() {
                let content = self.read_until_matching_bracket()?;
                return_type = Some(content);
                self.expect(G4TokenKind::Rbrack)?;
            }

            if self.match_kind(G4TokenKind::Returns).is_some() {
                self.expect(G4TokenKind::Lbrack)?;
                let content = self.read_until_matching_bracket()?;
                return_type = Some(content);
                self.expect(G4TokenKind::Rbrack)?;
            }

            if self.peek_kind() == G4TokenKind::Throws {
                self.advance();
                loop {
                    throws.push(self.expect(G4TokenKind::Id)?.text);
                    if self.match_kind(G4TokenKind::Comma).is_none() {
                        break;
                    }
                }
            }

            if self.peek_kind() == G4TokenKind::Locals {
                self.advance();
                self.expect(G4TokenKind::Lbrack)?;
                let content = self.read_until_matching_bracket()?;
                locals_decl = Some(content);
                self.expect(G4TokenKind::Rbrack)?;
            }
        }

        // ANTLR `rulePrequel*`: `options { ... }` and `@action { ... }`
        // may appear in any order and repetition before the colon. For
        // lexer rules this is the only clause position (`optionsSpec?`).
        loop {
            match self.peek_kind() {
                G4TokenKind::Options => self.parse_options_into(&mut rule_options)?,
                G4TokenKind::At => {
                    self.advance();
                    self.expect(G4TokenKind::Id)?;
                    self.expect(G4TokenKind::Action)?;
                }
                _ => break,
            }
        }

        self.expect(G4TokenKind::Colon)?;

        let alternatives = if is_lexer {
            self.parse_lexer_alternatives()?
        } else {
            self.parse_parser_alternatives()?
        };

        let mut commands = Vec::new();
        if self.match_kind(G4TokenKind::Rarrow).is_some() {
            loop {
                // `mode` lexes as a keyword but is also a valid lexer-command
                // name (`-> mode(X)`), so accept it alongside identifiers.
                let cmd_name = match self.peek_kind() {
                    G4TokenKind::Id | G4TokenKind::Mode => self.advance().text,
                    _ => {
                        return Err(Error::parser(
                            self.current().line,
                            self.current().col,
                            "Expected lexer command name",
                        ))
                    }
                };
                let arg = if self.match_kind(G4TokenKind::Lparen).is_some() {
                    // `channel(2)` uses a numeric arg; `type(X)`/`mode(X)`
                    // use identifiers. Accept all three permissively.
                    let arg = match self.peek_kind() {
                        G4TokenKind::Id | G4TokenKind::IntLit | G4TokenKind::StringLit => {
                            self.advance().text
                        }
                        _ => {
                            let tok = self.current();
                            return Err(Error::parser(
                                tok.line, tok.col,
                                "Expected lexer command argument",
                            ));
                        }
                    };
                    self.expect(G4TokenKind::Rparen)?;
                    Some(arg)
                } else {
                    None
                };
                commands.push(LexerCommand::new(&cmd_name, arg));
                if self.match_kind(G4TokenKind::Comma).is_none() {
                    break;
                }
            }
        }

        self.expect(G4TokenKind::Semi)?;
        self.skip_exception_group()?;

        Ok(Rule {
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

    /// ANTLR `exceptionGroup`: `catch [Type e] { ... }` handlers and a
    /// trailing `finally { ... }` may follow a rule's `;`. `catch` and
    /// `finally` are plain identifiers here — they are distinguished
    /// from same-named rules by what follows (`[`/`{` vs `:`).
    fn skip_exception_group(&mut self) -> crate::core::Result<()> {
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
            if is_catch {
                self.advance(); // `catch`
                if self.match_kind(G4TokenKind::Lbrack).is_some() {
                    let _ = self.expect(G4TokenKind::BracketContent)?;
                    self.expect(G4TokenKind::Rbrack)?;
                }
                self.expect(G4TokenKind::Action)?;
            } else if is_finally {
                self.advance(); // `finally`
                self.expect(G4TokenKind::Action)?;
            } else {
                break;
            }
        }
        Ok(())
    }

    fn read_until_matching_bracket(&mut self) -> crate::core::Result<String> {
        let mut content = String::new();
        let mut depth = 0;
        while !self.at_end() {
            match self.peek_kind() {
                G4TokenKind::Lbrack => {
                    depth += 1;
                    content.push_str(&self.advance().text);
                }
                G4TokenKind::Rbrack => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                    content.push_str(&self.advance().text);
                }
                _ => {
                    content.push_str(&self.advance().text);
                }
            }
        }
        Ok(content.trim().to_string())
    }

    fn parse_lexer_alternatives(&mut self) -> crate::core::Result<Vec<Alternative>> {
        let mut alts = Vec::new();
        alts.push(self.parse_lexer_alternative()?);
        while self.match_kind(G4TokenKind::Pipe).is_some() {
            alts.push(self.parse_lexer_alternative()?);
        }
        Ok(alts)
    }

    fn parse_lexer_alternative(&mut self) -> crate::core::Result<Alternative> {
        let mut elements = Vec::new();
        while !self.at_end() && !matches!(self.peek_kind(), G4TokenKind::Pipe | G4TokenKind::Semi | G4TokenKind::Rarrow) {
            // `<k = v>` element options are precedence/disambiguation
            // hints — skip them wherever they appear in the alternative.
            if self.peek_kind() == G4TokenKind::ElementOptions {
                self.advance();
                continue;
            }
            // Embedded actions `{ ... }` and predicates `{ ... }?` are
            // host-language hooks — skip them (consuming a trailing `?`)
            // rather than treating them as matchable elements.
            if self.peek_kind() == G4TokenKind::Action {
                self.advance();
                let _ = self.match_kind(G4TokenKind::Question);
                continue;
            }
            if let Some(elem) = self.parse_lexer_element()? {
                elements.push(elem);
            } else {
                break;
            }
        }
        Ok(Alternative::new(elements))
    }

    /// Parse the operand of a `~` set-complement. In lexer rules the
    /// operand is a set: `[...]`, `'lit'`, `(set)`; we also accept `.`
    /// and rule/token references permissively. `~[...]` flips the inner
    /// charset's `negated` flag (complement of a set is still a set);
    /// everything else is wrapped in `ElementKind::Not`.
    fn parse_set_operand(&mut self, parser_ctx: bool) -> crate::core::Result<Option<ElementKind>> {
        match self.peek_kind() {
            G4TokenKind::Lbrack => {
                self.advance();
                let content = self.expect(G4TokenKind::BracketContent)?.text;
                let mut cs = self.parse_charset_content(&content)?;
                cs.negated = !cs.negated;
                self.expect(G4TokenKind::Rbrack)?;
                Ok(Some(ElementKind::CharSet(cs)))
            }
            G4TokenKind::StringLit => {
                let tok = self.advance();
                Ok(Some(ElementKind::Not(Box::new(ElementKind::StringLiteral(tok.text)))))
            }
            G4TokenKind::Lparen => {
                self.advance();
                let alts = if parser_ctx {
                    self.parse_parser_alternatives()?
                } else {
                    self.parse_lexer_alternatives()?
                };
                self.expect(G4TokenKind::Rparen)?;
                Ok(Some(ElementKind::Not(Box::new(ElementKind::Group(AltBlock::new(alts))))))
            }
            G4TokenKind::Dot => {
                self.advance();
                Ok(Some(ElementKind::Not(Box::new(ElementKind::Dot))))
            }
            G4TokenKind::Id => {
                let tok = self.advance();
                let kind = if tok.text.chars().next().is_some_and(|c| c.is_uppercase()) {
                    ElementKind::TokenRef(tok.text)
                } else {
                    ElementKind::RuleRef(tok.text)
                };
                Ok(Some(ElementKind::Not(Box::new(kind))))
            }
            _ => Ok(None),
        }
    }

    fn parse_lexer_element(&mut self) -> crate::core::Result<Option<Element>> {
        let kind = match self.peek_kind() {
            G4TokenKind::StringLit => {
                let tok = self.advance();
                if self.match_kind(G4TokenKind::DotDot).is_some() {
                    let end = self.expect(G4TokenKind::StringLit)?.text;
                    Some(ElementKind::Range(tok.text, end))
                } else {
                    Some(ElementKind::StringLiteral(tok.text))
                }
            }
            G4TokenKind::Dot => {
                self.advance();
                Some(ElementKind::Dot)
            }
            G4TokenKind::Tilde => {
                self.advance();
                match self.parse_set_operand(false)? {
                    Some(k) => Some(k),
                    None => {
                        let tok = self.current();
                        return Err(Error::parser(tok.line, tok.col, "Expected set after '~'"));
                    }
                }
            }
            G4TokenKind::Lbrack => {
                self.advance();
                let content = self.expect(G4TokenKind::BracketContent)?.text;
                let cs = self.parse_charset_content(&content)?;
                self.expect(G4TokenKind::Rbrack)?;
                Some(ElementKind::CharSet(cs))
            }
            G4TokenKind::Lparen => {
                self.advance();
                let alts = self.parse_lexer_alternatives()?;
                self.expect(G4TokenKind::Rparen)?;
                let block = AltBlock::new(alts);
                let kind = self.parse_block_suffix(block)?;
                return Ok(Some(Element::new(kind)));
            }
            G4TokenKind::Id => {
                let tok = self.advance();
                let k = if tok.text.chars().next().is_some_and(|c| c.is_uppercase()) {
                    ElementKind::TokenRef(tok.text)
                } else {
                    ElementKind::RuleRef(tok.text)
                };
                Some(k)
            }
            _ => return Ok(None),
        };
        let kind = self.parse_suffix(kind.unwrap())?;
        Ok(Some(Element::new(kind)))
    }

    fn parse_suffix(&mut self, kind: ElementKind) -> crate::core::Result<ElementKind> {
        match self.peek_kind() {
            G4TokenKind::Question => {
                self.advance();
                // `??` — reluctant optional; the second `?` is a modifier,
                // not a separate element.
                let _greedy = self.match_kind(G4TokenKind::Question);
                let block = AltBlock::single(Alternative::new(vec![Element::new(kind)]));
                Ok(ElementKind::Optional(block))
            }
            G4TokenKind::Star => {
                self.advance();
                let _greedy = self.match_kind(G4TokenKind::Question);
                let block = AltBlock::single(Alternative::new(vec![Element::new(kind)]));
                Ok(ElementKind::ZeroOrMore(block))
            }
            G4TokenKind::Plus => {
                self.advance();
                let _greedy = self.match_kind(G4TokenKind::Question);
                let block = AltBlock::single(Alternative::new(vec![Element::new(kind)]));
                Ok(ElementKind::OneOrMore(block))
            }
            _ => Ok(kind),
        }
    }

    fn parse_block_suffix(&mut self, block: AltBlock) -> crate::core::Result<ElementKind> {
        match self.peek_kind() {
            G4TokenKind::Question => {
                self.advance();
                let _greedy = self.match_kind(G4TokenKind::Question);
                Ok(ElementKind::Optional(block))
            }
            G4TokenKind::Star => {
                self.advance();
                let _greedy = self.match_kind(G4TokenKind::Question);
                Ok(ElementKind::ZeroOrMore(block))
            }
            G4TokenKind::Plus => {
                self.advance();
                let _greedy = self.match_kind(G4TokenKind::Question);
                Ok(ElementKind::OneOrMore(block))
            }
            _ => Ok(ElementKind::Group(block)),
        }
    }

    /// Parse the raw text between `[` and `]` into a `CharSetDef`.
    /// Handles ANTLR4 set syntax: single chars, `a-z` ranges, `\n \r \t
    /// \b \f \\ \' \" \- \[ \] \^ \~` escapes, `\uXXXX` / `\UXXXXXXXX`
    /// codepoints, `\p{...}` / `\P{...}` Unicode properties (stored in
    /// `properties`; matching is deferred — see ARCHITECTURE.md), and a
    /// leading `~` or `^` negation marker.
    fn parse_charset_content(&self, content: &str) -> crate::core::Result<CharSetDef> {
        let chars: Vec<char> = content.chars().collect();
        let n = chars.len();
        let mut i = 0;

        let mut ranges = Vec::new();
        let mut properties = Vec::new();
        let mut negated = false;

        // A leading `~`/`^` negates the set. Whitespace is NOT skipped
        // anywhere: a literal space inside `[...]` is a set member in
        // ANTLR (`[ \t]` = space + tab).
        if i < n && (chars[i] == '~' || chars[i] == '^') {
            negated = true;
            i += 1;
        }

        while i < n {
            // Whitespace is NOT skipped: a literal space inside `[...]`
            // is a set member in ANTLR (`[ \t]` = space + tab).

            // Unicode property: \p{...} or \P{...}
            if chars[i] == '\\' && i + 1 < n && (chars[i + 1] == 'p' || chars[i + 1] == 'P') {
                if i + 2 < n && chars[i + 2] == '{' {
                    let mut j = i + 3;
                    let mut name = String::new();
                    while j < n && chars[j] != '}' {
                        name.push(chars[j]);
                        j += 1;
                    }
                    if j < n {
                        properties.push(format!("\\{}{{{}}}", chars[i + 1], name));
                        i = j + 1;
                        continue;
                    }
                }
                // Malformed \p — treat 'p' as a literal char.
                ranges.push(CharRange::single('p'));
                i += 2;
                continue;
            }

            let (ch, next) = charset_char(&chars, i);
            // Range? `ch '-' end` — but a trailing '-' (nothing after it)
            // is a literal dash, not a range operator.
            if next < n && chars[next] == '-' && next + 1 < n {
                let (end_ch, next2) = charset_char(&chars, next + 1);
                ranges.push(CharRange::range(ch, end_ch));
                i = next2;
            } else {
                ranges.push(CharRange::single(ch));
                i = next;
            }
        }

        let mut cs = CharSetDef::new(ranges, negated);
        cs.properties = properties;
        Ok(cs)
    }

    fn parse_parser_alternatives(&mut self) -> crate::core::Result<Vec<Alternative>> {
        let mut alts = Vec::new();
        alts.push(self.parse_parser_alternative()?);
        while self.match_kind(G4TokenKind::Pipe).is_some() {
            alts.push(self.parse_parser_alternative()?);
        }
        Ok(alts)
    }

    fn parse_parser_alternative(&mut self) -> crate::core::Result<Alternative> {
        let mut elements = Vec::new();
        while !self.at_end()
            && !matches!(
                self.peek_kind(),
                G4TokenKind::Pipe | G4TokenKind::Semi | G4TokenKind::Rparen
            )
        {
            // `<k = v>` element/predicate options — skip (hints only).
            if self.peek_kind() == G4TokenKind::ElementOptions {
                self.advance();
                continue;
            }
            if let Some(elem) = self.parse_parser_element()? {
                elements.push(elem);
            } else {
                break;
            }
        }
        let mut alt = Alternative::new(elements);
        if self.match_kind(G4TokenKind::Hash).is_some() {
            alt.label = Some(self.expect(G4TokenKind::Id)?.text);
        }
        Ok(alt)
    }

    fn parse_parser_element(&mut self) -> crate::core::Result<Option<Element>> {
        let mut label = None;
        if self.peek_kind() == G4TokenKind::Id {
            let next = self.tokens.get(self.pos + 1);
            if next.is_some_and(|t| {
                t.kind == G4TokenKind::Assign || t.kind == G4TokenKind::PlusAssign
            }) {
                label = Some(self.advance().text);
                self.advance();
            }
        }

        // Atom kinds get ANTLR quantifier suffixes (`?`, `*`, `+`, and the
        // reluctant `??`, `*?`, `+?` forms) — e.g. `ruleRef?`, `TOKEN*`,
        // `'lit'+`. Groups handle their own suffix inside the Lparen arm.
        let kind = match self.peek_kind() {
            G4TokenKind::Id => {
                let tok = self.advance();
                let is_rule = !tok
                    .text
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_uppercase());
                // Rule-invocation arguments `rulename[arg1, arg2]` —
                // consumed and discarded (codegen does not lower them).
                if is_rule && self.peek_kind() == G4TokenKind::Lbrack {
                    self.advance();
                    let _ = self.match_kind(G4TokenKind::BracketContent);
                    let _ = self.expect(G4TokenKind::Rbrack);
                }
                if is_rule {
                    ElementKind::RuleRef(tok.text)
                } else {
                    ElementKind::TokenRef(tok.text)
                }
            }
            G4TokenKind::StringLit => {
                let tok = self.advance();
                ElementKind::StringLiteral(tok.text)
            }
            G4TokenKind::Dot => {
                self.advance();
                ElementKind::Dot
            }
            G4TokenKind::Tilde => {
                self.advance();
                match self.parse_set_operand(true)? {
                    Some(k) => k,
                    None => {
                        let tok = self.current();
                        return Err(Error::parser(tok.line, tok.col, "Expected set after '~'"));
                    }
                }
            }
            G4TokenKind::Lparen => {
                self.advance();
                let alts = self.parse_parser_alternatives()?;
                self.expect(G4TokenKind::Rparen)?;
                let block = AltBlock::new(alts);
                let kind = self.parse_block_suffix(block)?;
                return Ok(Some(Element { kind, label }));
            }
            G4TokenKind::Action => {
                let tok = self.advance();
                if self.match_kind(G4TokenKind::Question).is_some() {
                    return Ok(Some(Element::new(ElementKind::Predicate(tok.text))));
                } else {
                    return Ok(Some(Element::new(ElementKind::Action(tok.text))));
                }
            }
            G4TokenKind::Lbrace => {
                self.advance();
                return Ok(None);
            }
            _ => return Ok(None),
        };
        let kind = self.parse_suffix(kind)?;
        Ok(Some(Element { kind, label }))
    }
}

/// Read one character (with ANTLR4 escape handling) from a charset's
/// raw content starting at index `i`. Returns the decoded char and the
/// index of the next unconsumed char. Unknown escapes decode to the
/// escaped char itself, matching ANTLR's permissive behavior.
fn charset_char(chars: &[char], i: usize) -> (char, usize) {
    let c = chars[i];
    if c != '\\' || i + 1 >= chars.len() {
        return (c, i + 1);
    }
    let e = chars[i + 1];
    let simple = match e {
        'n' => Some('\n'),
        'r' => Some('\r'),
        't' => Some('\t'),
        'b' => Some('\u{8}'),
        'f' => Some('\u{c}'),
        '\\' => Some('\\'),
        '\'' => Some('\''),
        '"' => Some('"'),
        '-' => Some('-'),
        '[' => Some('['),
        ']' => Some(']'),
        '^' => Some('^'),
        '~' => Some('~'),
        _ => None,
    };
    if let Some(ch) = simple {
        return (ch, i + 2);
    }
    if e == 'u' || e == 'U' {
        let digits = if e == 'u' { 4 } else { 8 };
        let start = i + 2;
        if start + digits <= chars.len() {
            let mut value: u32 = 0;
            let mut ok = true;
            for k in 0..digits {
                match chars[start + k].to_digit(16) {
                    Some(d) => value = value * 16 + d,
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok
                && let Some(ch) = char::from_u32(value) {
                    return (ch, start + digits);
                }
        }
    }
    (e, i + 2)
}

fn push_error_as_diagnostic(diagnostics: &mut Vec<Diagnostic>, err: &Error) {
    match err {
        Error::Lexer { location, message } => {
            diagnostics.push(Diagnostic {
                severity: DiagnosticSeverity::Error,
                message: message.clone(),
                location: Some(location.clone()),
                note: None,
            });
        }
        Error::Parser { location, message } => {
            diagnostics.push(Diagnostic {
                severity: DiagnosticSeverity::Error,
                message: message.clone(),
                location: Some(location.clone()),
                note: None,
            });
        }
        other => {
            diagnostics.push(Diagnostic::error(other.to_string()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_empty_fails() {
        let result = G4Parser::test_parse("");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_simple_grammar() {
        let grammar = G4Parser::test_parse("grammar Calc;").unwrap();
        assert_eq!(grammar.name, "Calc");
        assert_eq!(grammar.kind, GrammarKind::Combined);
        assert!(grammar.rules.is_empty());
    }

    #[test]
    fn test_parse_lexer_grammar() {
        let grammar = G4Parser::test_parse("lexer grammar MyLexer;").unwrap();
        assert_eq!(grammar.name, "MyLexer");
        assert_eq!(grammar.kind, GrammarKind::Lexer);
    }

    #[test]
    fn test_parse_parser_grammar() {
        let grammar = G4Parser::test_parse("parser grammar MyParser;").unwrap();
        assert_eq!(grammar.name, "MyParser");
        assert_eq!(grammar.kind, GrammarKind::Parser);
    }

    #[test]
    fn test_parse_single_rule() {
        let grammar = G4Parser::test_parse("grammar Test; start: EOF;").unwrap();
        assert_eq!(grammar.rules.len(), 1);
        assert_eq!(grammar.rules[0].name, "start");
    }

    #[test]
    fn test_parse_multiple_rules() {
        let source = r#"grammar Test;
expr: term '+' term;
term: factor;
factor: NUMBER;
NUMBER: [0-9]+;
"#;
        let grammar = G4Parser::test_parse(source).unwrap();
        assert_eq!(grammar.rules.len(), 4);
        assert_eq!(grammar.rules[0].name, "expr");
        assert_eq!(grammar.rules[1].name, "term");
        assert_eq!(grammar.rules[2].name, "factor");
        assert_eq!(grammar.rules[3].name, "NUMBER");
    }

    #[test]
    fn test_parse_lexer_rule_with_charset() {
        let grammar = G4Parser::test_parse("grammar Test; DIGIT: [0-9];").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.name, "DIGIT");
        assert!(rule.is_lexer_rule());
        assert_eq!(rule.alternatives.len(), 1);
    }

    #[test]
    fn test_parse_rule_with_alternatives() {
        let grammar = G4Parser::test_parse("grammar Test; value: NUMBER | STRING;").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.alternatives.len(), 2);
    }

    #[test]
    fn test_parse_rule_with_optional() {
        let grammar = G4Parser::test_parse("grammar Test; decl: type ID ('=' expr)?;").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.alternatives.len(), 1);
        assert_eq!(rule.alternatives[0].elements.len(), 3);
    }

    #[test]
    fn test_parse_rule_with_star() {
        let grammar = G4Parser::test_parse("grammar Test; list: (item)*;").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.alternatives.len(), 1);
        assert!(matches!(rule.alternatives[0].elements[0].kind, ElementKind::ZeroOrMore(_)));
    }

    #[test]
    fn test_parse_rule_with_plus() {
        let grammar = G4Parser::test_parse("grammar Test; list: (item)+;").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.alternatives.len(), 1);
        assert!(matches!(rule.alternatives[0].elements[0].kind, ElementKind::OneOrMore(_)));
    }

    #[test]
    fn test_parse_rule_with_group() {
        let grammar = G4Parser::test_parse("grammar Test; expr: term (('+'|'-') term)*;").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.alternatives.len(), 1);
        assert_eq!(rule.alternatives[0].elements.len(), 2);
    }

    #[test]
    fn test_parse_fragment_rule() {
        let grammar = G4Parser::test_parse("grammar Test; fragment DIGIT: [0-9];").unwrap();
        let rule = &grammar.rules[0];
        assert!(rule.is_fragment);
        assert!(rule.is_lexer_rule());
    }

    #[test]
    fn test_parse_rule_with_skip_command() {
        let grammar = G4Parser::test_parse("grammar Test; WS: [ \\t\\n]+ -> skip;").unwrap();
        let rule = &grammar.rules[0];
        assert!(rule.is_skip());
    }

    #[test]
    fn test_parse_rule_with_channel_command() {
        let grammar = G4Parser::test_parse("grammar Test; COMMENT: '//' ~[\\n]* -> channel(HIDDEN);").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.channel(), Some("HIDDEN"));
    }

    #[test]
    fn test_parse_import() {
        let grammar = G4Parser::test_parse("grammar Test; import CommonLexer; start: EOF;").unwrap();
        assert_eq!(grammar.name, "Test");
    }

    #[test]
    fn test_parse_named_action() {
        let grammar = G4Parser::test_parse(r#"grammar Test;
@header { package foo; }
start: EOF;
"#).unwrap();
        assert_eq!(grammar.actions.len(), 1);
        assert_eq!(grammar.actions[0].name, "header");
        assert_eq!(grammar.actions[0].content, "package foo;");
    }

    #[test]
    fn test_parse_labeled_element() {
        let grammar = G4Parser::test_parse("grammar Test; expr: left=term '+' right=term;").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.alternatives[0].elements[0].label, Some("left".to_string()));
        assert_eq!(rule.alternatives[0].elements[2].label, Some("right".to_string()));
    }

    #[test]
    fn test_parse_list_label() {
        let grammar = G4Parser::test_parse("grammar Test; args: arg+=ID (',' arg+=ID)*;").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.alternatives[0].elements[0].label, Some("arg".to_string()));
    }

    #[test]
    fn test_parse_alternative_label() {
        let grammar = G4Parser::test_parse("grammar Test; expr: term #add | factor #mul;").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.alternatives[0].label, Some("add".to_string()));
        assert_eq!(rule.alternatives[1].label, Some("mul".to_string()));
    }

    #[test]
    fn test_parse_rule_with_returns() {
        let grammar = G4Parser::test_parse("grammar Test; expr returns [int value]: term;").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.return_type, Some("int value".to_string()));
    }

    #[test]
    fn test_parse_rule_with_locals() {
        let grammar = G4Parser::test_parse("grammar Test; expr locals [int count = 0]: term;").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.locals_decl, Some("int count = 0".to_string()));
    }

    #[test]
    fn test_parse_not_predicate() {
        let grammar = G4Parser::test_parse("grammar Test; expr: ~'(' term;").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.alternatives[0].elements.len(), 2);
    }

    #[test]
    fn test_parse_predicate() {
        let grammar = G4Parser::test_parse("grammar Test; expr: { $a > 0 }? term;").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.alternatives[0].elements.len(), 2);
        assert!(matches!(rule.alternatives[0].elements[0].kind, ElementKind::Predicate(_)));
    }

    #[test]
    fn test_unexpected_token_error() {
        let result = G4Parser::test_parse("grammar Test start");
        assert!(result.is_err());
    }

    #[test]
    fn test_trailing_tokens_error() {
        let result = G4Parser::test_parse("grammar Test; start: EOF; extra");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_dot_wildcard() {
        let grammar = G4Parser::test_parse("grammar Test; ANY: . ;").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.alternatives[0].elements.len(), 1);
        assert!(matches!(rule.alternatives[0].elements[0].kind, ElementKind::Dot));
    }

    #[test]
    fn test_parse_greedy_optional() {
        let grammar = G4Parser::test_parse("grammar Test; opt: (item)??;").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.alternatives.len(), 1);
        assert!(matches!(rule.alternatives[0].elements[0].kind, ElementKind::Optional(_)));
    }

    #[test]
    fn test_parse_greedy_star() {
        let grammar = G4Parser::test_parse("grammar Test; list: (item)*?;").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.alternatives.len(), 1);
        assert!(matches!(rule.alternatives[0].elements[0].kind, ElementKind::ZeroOrMore(_)));
    }

    fn recover_parse(source: &str) -> (Option<Grammar>, Vec<Diagnostic>) {
        let lexer = crate::grammar::G4Lexer::new(source);
        let (tokens, _lexer_diags) = lexer.tokenize_recover();
        G4Parser::new(tokens).parse_recover()
    }

    #[test]
    fn test_recover_clean_grammar_has_no_diagnostics() {
        let (grammar, diags) = recover_parse("grammar Test; start: EOF;");
        assert!(grammar.is_some());
        assert!(diags.is_empty(), "expected no diagnostics, got {:?}", diags);
    }

    #[test]
    fn test_recover_missing_colon_collects_diagnostic() {
        let (grammar, diags) = recover_parse("grammar Test; start EOF;");
        assert!(!diags.is_empty(), "expected at least one diagnostic");
        let has_colon = diags.iter().any(|d| d.message.contains("':'"));
        assert!(has_colon, "expected ':' diagnostic, got {:?}", diags);
        assert!(grammar.is_some(), "grammar should still be recoverable");
    }

    #[test]
    fn test_recover_multiple_bad_rules_collect_multiple_diagnostics() {
        let source = "grammar Test; a EOF; b : EOF; c @@@ EOF;";
        let (grammar, diags) = recover_parse(source);
        assert!(diags.len() >= 2, "expected multiple diagnostics, got {:?}", diags);
        assert!(grammar.is_some(), "grammar should still be recoverable");
    }

    #[test]
    fn test_recover_unrecoverable_header_returns_none() {
        let (grammar, diags) = recover_parse("totally not a grammar");
        assert!(grammar.is_none() || !diags.is_empty());
    }

    #[test]
    fn test_recover_partial_rule_has_empty_alternatives() {
        let (grammar, diags) = recover_parse("grammar Test; good: EOF; bad EOF;");
        let g = grammar.expect("grammar should be Some");
        let bad_rule = g.rules.iter().find(|r| r.name == "bad");
        assert!(bad_rule.is_some(), "bad rule should still be present");
        assert!(bad_rule.unwrap().alternatives.is_empty());
        assert!(!diags.is_empty());
    }

    #[test]
    fn test_parse_default_mode_rules_have_no_mode() {
        let grammar = G4Parser::test_parse("grammar Test; ID: [a-z]+;").unwrap();
        assert_eq!(grammar.rules.len(), 1);
        assert_eq!(grammar.rules[0].mode, None);
    }

    #[test]
    fn test_parse_mode_assigns_rules_to_named_mode() {
        let source = "grammar Test; mode STR; STR_CHAR: ~'\"';";
        let grammar = G4Parser::test_parse(source).unwrap();
        assert_eq!(grammar.rules.len(), 1);
        assert_eq!(grammar.rules[0].name, "STR_CHAR");
        assert_eq!(grammar.rules[0].mode.as_deref(), Some("STR"));
    }

    #[test]
    fn test_parse_mode_switches_between_modes() {
        let source = r#"
            grammar Test;
            A: 'a';
            mode M1;
            B: 'b';
            mode M2;
            C: 'c';
            D: 'd';
        "#;
        let grammar = G4Parser::test_parse(source).unwrap();
        let modes: Vec<(&str, Option<&str>)> = grammar
            .rules
            .iter()
            .map(|r| (r.name.as_str(), r.mode.as_deref()))
            .collect();
        assert_eq!(modes, vec![
            ("A", None),
            ("B", Some("M1")),
            ("C", Some("M2")),
            ("D", Some("M2")),
        ]);
    }

    #[test]
    fn test_parse_multiple_modes_collect_lexically() {
        let source = r#"
            grammar Test;
            mode ALPHA;
            ALPHA_CHAR: [a-z];
            mode DIGIT;
            DIGIT_CHAR: [0-9];
        "#;
        let grammar = G4Parser::test_parse(source).unwrap();
        let modes = grammar.lexer_modes();
        assert!(modes.contains(&"DEFAULT_MODE".to_string()));
        assert!(modes.contains(&"ALPHA".to_string()));
        assert!(modes.contains(&"DIGIT".to_string()));
    }

    #[test]
    fn test_parse_mode_recovery_pushes_partial_rules() {
        let source = r#"
            grammar Test;
            mode A;
            good: 'g';
            bad EOF;
        "#;
        let (grammar, diags) = recover_parse(source);
        let g = grammar.expect("grammar should be Some");
        let good = g.rules.iter().find(|r| r.name == "good").unwrap();
        assert_eq!(good.mode.as_deref(), Some("A"));
        let bad = g.rules.iter().find(|r| r.name == "bad").unwrap();
        assert_eq!(bad.mode.as_deref(), Some("A"));
        assert!(!diags.is_empty());
    }

    // --- ANTLR4 compatibility (real-grammar syntax) ---------------------

    #[test]
    fn test_parse_char_range() {
        let grammar = G4Parser::test_parse("grammar Test; A: 'a'..'z';").unwrap();
        let kind = &grammar.rules[0].alternatives[0].elements[0].kind;
        assert!(matches!(kind, ElementKind::Range(s, e) if s == "a" && e == "z"));
    }

    #[test]
    fn test_parse_set_complement_bracket() {
        // ~[...] is set complement — represented as a negated CharSet.
        let grammar = G4Parser::test_parse(r#"grammar Test; A: ~[\n\r];"#).unwrap();
        let kind = &grammar.rules[0].alternatives[0].elements[0].kind;
        match kind {
            ElementKind::CharSet(cs) => {
                assert!(cs.negated);
                assert_eq!(cs.ranges.len(), 2);
            }
            other => panic!("expected negated CharSet, got {:?}", other),
        }
    }

    #[test]
    fn test_parse_set_complement_literal() {
        let grammar = G4Parser::test_parse("grammar Test; A: ~'x';").unwrap();
        let kind = &grammar.rules[0].alternatives[0].elements[0].kind;
        assert!(matches!(kind, ElementKind::Not(inner) if matches!(**inner, ElementKind::StringLiteral(_))));
    }

    #[test]
    fn test_parse_set_complement_group() {
        let grammar = G4Parser::test_parse("grammar Test; A: ~('a' | 'b');").unwrap();
        let kind = &grammar.rules[0].alternatives[0].elements[0].kind;
        assert!(matches!(kind, ElementKind::Not(inner) if matches!(**inner, ElementKind::Group(_))));
    }

    #[test]
    fn test_parse_double_negated_set() {
        // ~[^x] — complement of an already-negated set is positive.
        let grammar = G4Parser::test_parse(r#"grammar Test; A: ~[^x];"#).unwrap();
        let kind = &grammar.rules[0].alternatives[0].elements[0].kind;
        match kind {
            ElementKind::CharSet(cs) => assert!(!cs.negated),
            other => panic!("expected CharSet, got {:?}", other),
        }
    }

    #[test]
    fn test_parse_charset_with_quotes_and_slashes() {
        // Real ANTLR sets contain arbitrary punctuation.
        let grammar = G4Parser::test_parse(r#"grammar Test; A: ["\\/bfnrt];"#).unwrap();
        let kind = &grammar.rules[0].alternatives[0].elements[0].kind;
        assert!(matches!(kind, ElementKind::CharSet(_)));
    }

    #[test]
    fn test_parse_charset_unicode_property() {
        let grammar = G4Parser::test_parse(r#"grammar Test; A: [\p{Zs} \t];"#).unwrap();
        let kind = &grammar.rules[0].alternatives[0].elements[0].kind;
        match kind {
            ElementKind::CharSet(cs) => {
                assert_eq!(cs.properties, vec!["\\p{Zs}".to_string()]);
                assert_eq!(cs.ranges.len(), 2); // space + \t
            }
            other => panic!("expected CharSet, got {:?}", other),
        }
    }

    #[test]
    fn test_parse_charset_hex_escape() {
        let grammar = G4Parser::test_parse(r#"grammar Test; A: [\u0041-\u005A];"#).unwrap();
        let kind = &grammar.rules[0].alternatives[0].elements[0].kind;
        match kind {
            ElementKind::CharSet(cs) => {
                assert_eq!(cs.ranges.len(), 1);
                assert_eq!(cs.ranges[0].start, 'A');
                assert_eq!(cs.ranges[0].end, 'Z');
            }
            other => panic!("expected CharSet, got {:?}", other),
        }
    }

    #[test]
    fn test_parse_options_tokens_channels_blocks() {
        let source = r#"
            grammar Test;
            options { caseSensitive = true; tokenVocab = TestLexer; }
            tokens { INDENT, DEDENT }
            channels { HIDDEN, ERROR }
            start: EOF;
        "#;
        let grammar = G4Parser::test_parse(source).unwrap();
        assert_eq!(grammar.options.get("caseSensitive").map(String::as_str), Some("true"));
        assert_eq!(grammar.token_specs, vec!["INDENT", "DEDENT"]);
        assert_eq!(grammar.channel_specs, vec!["HIDDEN", "ERROR"]);
    }

    #[test]
    fn test_parse_parser_rule_ref_suffixes() {
        // Quantifiers on rule/token references — the most common real-world
        // parser-rule construct.
        let grammar = G4Parser::test_parse("grammar Test; e: a? B* c+ 'x'?;").unwrap();
        let els = &grammar.rules[0].alternatives[0].elements;
        assert!(matches!(els[0].kind, ElementKind::Optional(_)));
        assert!(matches!(els[1].kind, ElementKind::ZeroOrMore(_)));
        assert!(matches!(els[2].kind, ElementKind::OneOrMore(_)));
        assert!(matches!(els[3].kind, ElementKind::Optional(_)));
    }

    #[test]
    fn test_parse_reluctant_suffixes() {
        let grammar = G4Parser::test_parse("grammar Test; e: (a | b)*? c+? d??;").unwrap();
        let els = &grammar.rules[0].alternatives[0].elements;
        assert!(matches!(els[0].kind, ElementKind::ZeroOrMore(_)));
        assert!(matches!(els[1].kind, ElementKind::OneOrMore(_)));
        assert!(matches!(els[2].kind, ElementKind::Optional(_)));
    }

    #[test]
    fn test_parse_lexer_reluctant_suffix() {
        let grammar = G4Parser::test_parse(r#"grammar Test; A: ~[\n]*? '\\' '\r'? '\n';"#).unwrap();
        let els = &grammar.rules[0].alternatives[0].elements;
        assert!(matches!(els[0].kind, ElementKind::ZeroOrMore(_)));
        assert!(matches!(els[2].kind, ElementKind::Optional(_)));
    }

    #[test]
    fn test_parse_mode_lexer_command() {
        // `mode` is a keyword but also a valid command name.
        let grammar = G4Parser::test_parse("grammar Test; A: '#' -> mode(M), skip;").unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.commands.len(), 2);
        assert_eq!(rule.commands[0].name, "mode");
        assert_eq!(rule.commands[0].arg.as_deref(), Some("M"));
        assert_eq!(rule.commands[1].name, "skip");
    }

    #[test]
    fn test_parse_lexer_embedded_actions_and_predicates() {
        // `{...}?` validating predicates and `{...}` actions inside lexer
        // alternatives are skipped, not parsed as elements.
        let source = r#"
            grammar Test;
            NEWLINE: ({this.atStartOfInput()}? SPACES | ('\r'? '\n')) {this.onNewLine();};
        "#;
        let grammar = G4Parser::test_parse(source).unwrap();
        let rule = &grammar.rules[0];
        assert_eq!(rule.name, "NEWLINE");
        // Group element + nothing else — actions/predicates skipped.
        assert_eq!(rule.alternatives[0].elements.len(), 1);
    }

    #[test]
    fn test_parse_string_unicode_escape() {
        let grammar = G4Parser::test_parse(r#"grammar Test; A: 'A';"#).unwrap();
        let kind = &grammar.rules[0].alternatives[0].elements[0].kind;
        assert!(matches!(kind, ElementKind::StringLiteral(s) if s == "A"));
    }

    // --- charset_char escape decoding ---------------------------------

    #[test]
    fn test_charset_char_simple_escapes() {
        let cases: &[(&[char], char)] = &[
            (&['\\', 'n'], '\n'),
            (&['\\', 'r'], '\r'),
            (&['\\', 't'], '\t'),
            (&['\\', 'b'], '\u{8}'),
            (&['\\', 'f'], '\u{c}'),
            (&['\\', '\\'], '\\'),
            (&['\\', '\''], '\''),
            (&['\\', '"'], '"'),
            (&['\\', '-'], '-'),
            (&['\\', '['], '['),
            (&['\\', ']'], ']'),
            (&['\\', '^'], '^'),
            (&['\\', '~'], '~'),
        ];
        for (input, expected) in cases {
            let (ch, next) = charset_char(input, 0);
            assert_eq!(ch, *expected, "input {input:?}");
            assert_eq!(next, 2, "input {input:?}");
        }
    }

    #[test]
    fn test_charset_char_plain_and_unknown_escape() {
        assert_eq!(charset_char(&['a'], 0), ('a', 1));
        // Unknown escapes decode to the escaped char itself (ANTLR-permissive).
        assert_eq!(charset_char(&['\\', 'q'], 0), ('q', 2));
        // Lone trailing backslash is literal.
        assert_eq!(charset_char(&['\\'], 0), ('\\', 1));
    }

    #[test]
    fn test_charset_char_unicode_escapes() {
        assert_eq!(charset_char(&['\\', 'u', '0', '0', '4', '1'], 0), ('A', 6));
        assert_eq!(
            charset_char(&['\\', 'U', '0', '0', '0', '1', 'F', '6', '0', '0'], 0),
            ('\u{1F600}', 10)
        );
        // Invalid hex falls back to the escape letter itself.
        assert_eq!(charset_char(&['\\', 'u', 'Z', 'Z', 'Z', 'Z'], 0), ('u', 2));
        // Truncated \u escape falls back too.
        assert_eq!(charset_char(&['\\', 'u', '0', '0'], 0), ('u', 2));
    }

    // --- rule modifiers and clauses ------------------------------------

    #[test]
    fn test_parse_rule_modifiers() {
        let grammar = G4Parser::test_parse(
            "grammar T; public s: A; private fragment A: 'a'; protected fragment B: 'b';",
        )
        .unwrap();
        let s = grammar.find_rule("s").unwrap();
        assert!(s.modifiers.contains(&RuleModifier::Public));
        let a = grammar.find_rule("A").unwrap();
        assert!(a.is_fragment);
        assert!(a.modifiers.contains(&RuleModifier::Private));
        assert!(a.modifiers.contains(&RuleModifier::Fragment));
        let b = grammar.find_rule("B").unwrap();
        assert!(b.modifiers.contains(&RuleModifier::Protected));
    }

    #[test]
    fn test_parse_rule_returns_throws_locals() {
        let grammar = G4Parser::test_parse(
            "grammar T; s returns [int x] throws E1, E2 locals [int i] : 'a';",
        )
        .unwrap();
        let rule = grammar.find_rule("s").unwrap();
        assert_eq!(rule.return_type.as_deref(), Some("int x"));
        assert_eq!(rule.throws, vec!["E1".to_string(), "E2".to_string()]);
        assert_eq!(rule.locals_decl.as_deref(), Some("int i"));
    }

    #[test]
    fn test_parse_rule_embedded_action() {
        let grammar = G4Parser::test_parse(
            "grammar T; s @init {setup();} : 'a';",
        )
        .unwrap();
        let rule = grammar.find_rule("s").unwrap();
        assert_eq!(rule.alternatives.len(), 1);
    }

    // --- grammar-level blocks ------------------------------------------

    #[test]
    fn test_parse_tokens_channels_import_blocks() {
        let grammar = G4Parser::test_parse(
            "grammar T;\ntokens { X, Y }\nchannels { HIDDEN, ERROR }\nimport A, B;\ns: 'a';",
        )
        .unwrap();
        assert_eq!(grammar.token_specs, vec!["X".to_string(), "Y".to_string()]);
        assert_eq!(
            grammar.channel_specs,
            vec!["HIDDEN".to_string(), "ERROR".to_string()]
        );
        assert_eq!(grammar.imports, vec!["A".to_string(), "B".to_string()]);
    }

    #[test]
    fn test_parse_grammar_actions_with_scope() {
        let grammar = G4Parser::test_parse(
            "grammar T;\n@parser::members {int x;}\n@header {#include <stdio.h>}\ns: 'a';",
        )
        .unwrap();
        assert_eq!(grammar.actions.len(), 2);
        assert_eq!(grammar.actions[0].scope.as_deref(), Some("parser"));
        assert_eq!(grammar.actions[0].name, "members");
        assert_eq!(grammar.actions[1].scope, None);
        assert_eq!(grammar.actions[1].name, "header");
        assert!(grammar.actions[1].content.contains("stdio.h"));
    }

    // --- error paths ----------------------------------------------------

    #[test]
    fn test_parse_trailing_input_is_error() {
        // Lines 21-25: non-EOF token after the grammar → hard parse error.
        let result = G4Parser::test_parse("grammar T; s: 'a'; garbage !!!");
        assert!(result.is_err());
    }

    #[test]
    fn test_recover_malformed_lexer_command() {
        // `->` followed by a non-name exercises the "Expected lexer command
        // name" diagnostic path.
        let (grammar, diags) = recover_parse("grammar T; A: 'a' -> 123;");
        assert!(grammar.is_some());
        assert!(diags.iter().any(|d| d.message.contains("lexer command")));
    }

    #[test]
    fn test_recover_rule_missing_colon() {
        // `s 'a';` — no colon → make_partial_rule path.
        let (grammar, diags) = recover_parse("grammar T; s 'a'; t: 'b';");
        let g = grammar.expect("grammar should recover");
        assert!(g.find_rule("t").is_some());
        assert!(!diags.is_empty());
    }
}
