//! Per-token scanners for `.g4` input: string literals, brace/bracket
//! disambiguation, action blocks, element options, numbers,
//! identifiers, and symbol tokens. Split from `lexer.rs` — the
//! `tokenize`/`tokenize_recover` drivers stay in the parent module.

use super::{G4Lexer, G4Token, G4TokenKind, KEYWORDS};

impl G4Lexer {
    pub(super) fn read_string_literal(&mut self) -> crate::core::Result<G4Token> {
        let offset = self.pos;
        let line = self.line;
        let col = self.col;
        self.advance();
        let mut text = String::new();
        while self.pos < self.input.len() {
            match self.input[self.pos] {
                '\'' => {
                    if self.peek_at(1) == Some('\'') {
                        text.push('\'');
                        self.advance();
                        self.advance();
                    } else {
                        self.advance();
                        return Ok(G4Token::new(G4TokenKind::StringLit, &text, line, col, offset));
                    }
                }
                '\\' => {
                    self.advance();
                    if self.pos < self.input.len() {
                        let c = self.input[self.pos];
                        match c {
                            'n' => text.push('\n'),
                            'r' => text.push('\r'),
                            't' => text.push('\t'),
                            'b' => text.push('\u{8}'),
                            'f' => text.push('\u{c}'),
                            '\\' => text.push('\\'),
                            '\'' => text.push('\''),
                            '"' => text.push('"'),
                            'u' | 'U' => {
                                let digits = if c == 'u' { 4 } else { 8 };
                                self.advance(); // consume 'u'/'U'
                                let mut value: u32 = 0;
                                let mut ok = true;
                                for _ in 0..digits {
                                    match self.input.get(self.pos).and_then(|h| h.to_digit(16)) {
                                        Some(d) => {
                                            value = value * 16 + d;
                                            self.advance();
                                        }
                                        None => {
                                            ok = false;
                                            break;
                                        }
                                    }
                                }
                                if ok {
                                    if let Some(ch) = char::from_u32(value) {
                                        text.push(ch);
                                    }
                                } else {
                                    text.push(c);
                                }
                            }
                            _ => text.push(c),
                        }
                        if !matches!(c, 'u' | 'U') {
                            self.advance();
                        }
                    }
                }
                '\n' => {
                    return Err(crate::core::Error::lexer(line, col, "Unterminated string literal"));
                }
                c => {
                    text.push(c);
                    self.advance();
                }
            }
        }
        Err(crate::core::Error::lexer(line, col, "Unterminated string literal"))
    }

    /// Decide whether `{` opens an action block (`{ ... }` embedded code)
    /// or a grammar declaration block (`options { ... }`, `tokens { ... }`,
    /// `channels { ... }`). A `{` immediately following one of those three
    /// keywords is a declaration block — its contents are ordinary
    /// identifiers, `=`, `;`, `,` tokens, not action text.
    pub(super) fn read_open_brace(&mut self, offset: usize, line: usize, col: usize) -> crate::core::Result<G4Token> {
        let after_decl_keyword = self.tokens.last().map(|t| {
            matches!(
                t.kind,
                G4TokenKind::Options | G4TokenKind::Tokens | G4TokenKind::Channels
            )
        }).unwrap_or(false);
        if after_decl_keyword {
            self.advance();
            Ok(G4Token::new(G4TokenKind::Lbrace, "{", line, col, offset))
        } else {
            self.read_action_block(offset, line, col)
        }
    }

    /// Emit `[` + raw bracket content + `]` as three tokens. The parser
    /// decides by position whether the content is a lexer charset
    /// (`[a-z]`, `[ \t]`, `[^x]`) or a declaration block
    /// (`returns [int x]`, `locals [int n = 0]`), so the lexer stays
    /// context-free and never has to guess.
    pub(super) fn read_bracket_tokens(&mut self) {
        let offset = self.pos;
        let line = self.line;
        let col = self.col;
        self.advance(); // consume '['
        self.tokens.push(G4Token::new(G4TokenKind::Lbrack, "[", line, col, offset));

        let content_offset = self.pos;
        let content_line = self.line;
        let content_col = self.col;
        let nest = self.brackets_nest();
        let content = self.read_bracket_content(nest);
        self.tokens.push(G4Token::new(
            G4TokenKind::BracketContent,
            &content,
            content_line,
            content_col,
            content_offset,
        ));

        // self.pos is just past the closing ']' (or EOF on unterminated input)
        let end_offset = self.pos.saturating_sub(1);
        self.tokens.push(G4Token::new(
            G4TokenKind::Rbrack,
            "]",
            self.line,
            self.col.saturating_sub(1),
            end_offset,
        ));
    }

    pub(super) fn read_action_block(&mut self, offset: usize, line: usize, col: usize) -> crate::core::Result<G4Token> {
        let mut depth = 0;
        let mut content = String::new();
        while self.pos < self.input.len() {
            let c = self.input[self.pos];
            match c {
                '{' => {
                    depth += 1;
                    if depth > 1 {
                        content.push(c);
                    }
                    self.advance();
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        self.advance();
                        return Ok(G4Token::new(G4TokenKind::Action, content.trim(), line, col, offset));
                    }
                    content.push(c);
                    self.advance();
                }
                '\'' => {
                    content.push('\'');
                    self.advance();
                    while self.pos < self.input.len() && self.input[self.pos] != '\'' {
                        if self.input[self.pos] == '\\' {
                            content.push(self.input[self.pos]);
                            self.advance();
                            if self.pos < self.input.len() {
                                content.push(self.input[self.pos]);
                                self.advance();
                            }
                        } else {
                            content.push(self.input[self.pos]);
                            self.advance();
                        }
                    }
                    if self.pos < self.input.len() {
                        content.push('\'');
                        self.advance();
                    }
                }
                '"' => {
                    content.push('"');
                    self.advance();
                    while self.pos < self.input.len() && self.input[self.pos] != '"' {
                        if self.input[self.pos] == '\\' {
                            content.push(self.input[self.pos]);
                            self.advance();
                            if self.pos < self.input.len() {
                                content.push(self.input[self.pos]);
                                self.advance();
                            }
                        } else {
                            content.push(self.input[self.pos]);
                            self.advance();
                        }
                    }
                    if self.pos < self.input.len() {
                        content.push('"');
                        self.advance();
                    }
                }
                '/' if self.peek_at(1) == Some('/') => {
                    // `//` line comment inside an action block — consume to
                    // end of line so quotes/braces in the comment text can't
                    // corrupt the brace/string scan.
                    content.push('/');
                    self.advance();
                    content.push('/');
                    self.advance();
                    while self.pos < self.input.len() && self.input[self.pos] != '\n' {
                        content.push(self.input[self.pos]);
                        self.advance();
                    }
                }
                '/' if self.peek_at(1) == Some('*') => {
                    content.push('/');
                    self.advance();
                    content.push('*');
                    self.advance();
                    while self.pos < self.input.len() {
                        if self.input[self.pos] == '*' && self.peek_at(1) == Some('/') {
                            content.push('*');
                            self.advance();
                            content.push('/');
                            self.advance();
                            break;
                        }
                        content.push(self.input[self.pos]);
                        self.advance();
                    }
                }
                _ => {
                    content.push(c);
                    self.advance();
                }
            }
        }
        Err(crate::core::Error::lexer(line, col, "Unterminated action block"))
    }

    /// Read a `<k = v, ...>` element/predicate-options block (e.g.
    /// `<assoc = right>`). `'...'` string values may contain `>` — the
    /// scan is quote-aware so it does not stop early.
    pub(super) fn read_element_options(
        &mut self,
        offset: usize,
        line: usize,
        col: usize,
    ) -> crate::core::Result<G4Token> {
        self.advance(); // consume '<'
        let mut content = String::new();
        while self.pos < self.input.len() {
            let c = self.input[self.pos];
            if c == '>' {
                self.advance();
                return Ok(G4Token::new(
                    G4TokenKind::ElementOptions,
                    content.trim(),
                    line,
                    col,
                    offset,
                ));
            }
            if c == '\'' {
                // Copy the string literal verbatim, honoring \' escapes
                // and '' doubling, so a '>' inside it can't end the scan.
                content.push(c);
                self.advance();
                while self.pos < self.input.len() {
                    let sc = self.input[self.pos];
                    content.push(sc);
                    self.advance();
                    if sc == '\\' && self.pos < self.input.len() {
                        content.push(self.input[self.pos]);
                        self.advance();
                    } else if sc == '\'' {
                        if self.peek_at(1) == Some('\'') {
                            content.push('\'');
                            self.advance();
                        } else {
                            break;
                        }
                    }
                }
                continue;
            }
            content.push(c);
            self.advance();
        }
        Err(crate::core::Error::lexer(
            line,
            col,
            "Unterminated element options",
        ))
    }

    /// `nest` selects the scan mode: parser-rule brackets (rule args,
    /// `returns`/`locals`/`catch` specs) may contain nested `[...]`
    /// (e.g. `int[]`), while lexer char sets are flat — a `[` inside is
    /// a literal member (e.g. `[\]\\[]`).
    pub(super) fn read_bracket_content(&mut self, nest: bool) -> String {
        let mut content = String::new();
        let mut depth = 1;
        while self.pos < self.input.len() && depth > 0 {
            let c = self.input[self.pos];
            match c {
                '\\' => {
                    // Keep escape pairs together so an escaped `\]` or `\\`
                    // cannot terminate or corrupt the bracket scan.
                    content.push(c);
                    self.advance();
                    if self.pos < self.input.len() {
                        content.push(self.input[self.pos]);
                        self.advance();
                    }
                }
                '[' if nest => {
                    depth += 1;
                    content.push(c);
                    self.advance();
                }
                ']' => {
                    depth -= 1;
                    if depth > 0 {
                        content.push(c);
                    }
                    self.advance();
                }
                _ => {
                    content.push(c);
                    self.advance();
                }
            }
        }
        content
    }

    pub(super) fn read_number(&mut self, offset: usize, line: usize, col: usize) -> G4Token {
        let mut text = String::new();
        while self.pos < self.input.len() && self.input[self.pos].is_ascii_digit() {
            text.push(self.input[self.pos]);
            self.advance();
        }
        G4Token::new(G4TokenKind::IntLit, &text, line, col, offset)
    }

    pub(super) fn read_identifier(&mut self, offset: usize, line: usize, col: usize) -> G4Token {
        let mut text = String::new();
        while self.pos < self.input.len() {
            let c = self.input[self.pos];
            if c.is_alphanumeric() || c == '_' {
                text.push(c);
                self.advance();
            } else {
                break;
            }
        }
        let kind = KEYWORDS
            .iter()
            .find(|(kw, _)| *kw == text)
            .map(|(_, kind)| *kind)
            .unwrap_or(G4TokenKind::Id);
        G4Token::new(kind, &text, line, col, offset)
    }

    pub(super) fn read_symbol(&mut self, offset: usize, line: usize, col: usize) -> crate::core::Result<G4Token> {
        let c = self.input[self.pos];
        let kind = match c {
            ':' => {
                if self.peek_at(1) == Some(':') {
                    self.advance();
                    G4TokenKind::Colon
                } else {
                    G4TokenKind::Colon
                }
            }
            ';' => G4TokenKind::Semi,
            ',' => G4TokenKind::Comma,
            '.' => {
                if self.peek_at(1) == Some('.') {
                    self.advance();
                    G4TokenKind::DotDot
                } else {
                    G4TokenKind::Dot
                }
            }
            '=' => {
                if self.peek_at(1) == Some('=') {
                    self.advance();
                    G4TokenKind::Assign
                } else {
                    G4TokenKind::Assign
                }
            }
            '+' => {
                if self.peek_at(1) == Some('=') {
                    self.advance();
                    G4TokenKind::PlusAssign
                } else {
                    G4TokenKind::Plus
                }
            }
            '?' => G4TokenKind::Question,
            '*' => G4TokenKind::Star,
            '~' => G4TokenKind::Tilde,
            '|' => G4TokenKind::Pipe,
            '(' => G4TokenKind::Lparen,
            ')' => G4TokenKind::Rparen,
            '}' => G4TokenKind::Rbrace,
            '#' => G4TokenKind::Hash,
            '@' => G4TokenKind::At,
            '!' => G4TokenKind::Bang,
            '$' => G4TokenKind::Dollar,
            '^' => G4TokenKind::Caret,
            '>' => G4TokenKind::Rbrack,
            '-'
                if self.peek_at(1) == Some('>') => {
                    self.advance();
                    G4TokenKind::Rarrow
                }
            _ => {
                return Err(crate::core::Error::lexer(self.line, self.col, format!("Unexpected character '{}'", c)));
            }
        };
        self.advance();
        Ok(G4Token::new(kind, &c.to_string(), line, col, offset))
    }
}
