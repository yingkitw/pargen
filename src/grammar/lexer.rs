#[derive(Debug, Clone, Copy, PartialEq)]
pub enum G4TokenKind {
    Grammar,
    Lexer,
    Parser,
    Fragment,
    Protected,
    Public,
    Private,
    Returns,
    Locals,
    Throws,
    Options,
    Tokens,
    Channels,
    Import,
    Mode,

    Id,
    StringLit,
    IntLit,

    Colon,
    Semi,
    Comma,
    Dot,
    DotDot,
    Assign,
    PlusAssign,
    Question,
    Star,
    Plus,
    Tilde,
    Pipe,
    Rarrow,
    Lparen,
    Rparen,
    Lbrace,
    Rbrace,
    Lbrack,
    Rbrack,
    Hash,
    At,
    Bang,
    Dollar,
    Caret,

    Action,
    BracketContent,
    /// `<k = v, ...>` element/predicate options (e.g. `<assoc = right>`).
    ElementOptions,

    Eof,
}

impl std::fmt::Display for G4TokenKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            G4TokenKind::Grammar => write!(f, "'grammar'"),
            G4TokenKind::Lexer => write!(f, "'lexer'"),
            G4TokenKind::Parser => write!(f, "'parser'"),
            G4TokenKind::Fragment => write!(f, "'fragment'"),
            G4TokenKind::Protected => write!(f, "'protected'"),
            G4TokenKind::Public => write!(f, "'public'"),
            G4TokenKind::Private => write!(f, "'private'"),
            G4TokenKind::Returns => write!(f, "'returns'"),
            G4TokenKind::Locals => write!(f, "'locals'"),
            G4TokenKind::Throws => write!(f, "'throws'"),
            G4TokenKind::Options => write!(f, "'options'"),
            G4TokenKind::Tokens => write!(f, "'tokens'"),
            G4TokenKind::Channels => write!(f, "'channels'"),
            G4TokenKind::Import => write!(f, "'import'"),
            G4TokenKind::Mode => write!(f, "'mode'"),
            G4TokenKind::Id => write!(f, "identifier"),
            G4TokenKind::StringLit => write!(f, "string literal"),
            G4TokenKind::IntLit => write!(f, "integer literal"),
            G4TokenKind::Colon => write!(f, "':'"),
            G4TokenKind::Semi => write!(f, "';'"),
            G4TokenKind::Comma => write!(f, "','"),
            G4TokenKind::Dot => write!(f, "'.'"),
            G4TokenKind::DotDot => write!(f, "'..'"),
            G4TokenKind::Assign => write!(f, "'='"),
            G4TokenKind::PlusAssign => write!(f, "'+='"),
            G4TokenKind::Question => write!(f, "'?'"),
            G4TokenKind::Star => write!(f, "'*'"),
            G4TokenKind::Plus => write!(f, "'+'"),
            G4TokenKind::Tilde => write!(f, "'~'"),
            G4TokenKind::Pipe => write!(f, "'|'"),
            G4TokenKind::Rarrow => write!(f, "'->'"),
            G4TokenKind::Lparen => write!(f, "'('"),
            G4TokenKind::Rparen => write!(f, "')'"),
            G4TokenKind::Lbrace => write!(f, "'{{'"),
            G4TokenKind::Rbrace => write!(f, "'}}'"),
            G4TokenKind::Lbrack => write!(f, "'['"),
            G4TokenKind::Rbrack => write!(f, "']'"),
            G4TokenKind::Hash => write!(f, "'#'"),
            G4TokenKind::At => write!(f, "'@'"),
            G4TokenKind::Bang => write!(f, "'!'"),
            G4TokenKind::Dollar => write!(f, "'$'"),
            G4TokenKind::Caret => write!(f, "'^'"),
            G4TokenKind::Action => write!(f, "action"),
            G4TokenKind::BracketContent => write!(f, "bracket content"),
            G4TokenKind::ElementOptions => write!(f, "element options"),
            G4TokenKind::Eof => write!(f, "EOF"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct G4Token {
    pub kind: G4TokenKind,
    pub text: String,
    pub line: usize,
    pub col: usize,
    pub offset: usize,
}

impl G4Token {
    pub fn new(kind: G4TokenKind, text: &str, line: usize, col: usize, offset: usize) -> Self {
        Self {
            kind,
            text: text.to_string(),
            line,
            col,
            offset,
        }
    }

    pub fn eof(line: usize, col: usize, offset: usize) -> Self {
        Self {
            kind: G4TokenKind::Eof,
            text: String::new(),
            line,
            col,
            offset,
        }
    }
}

static KEYWORDS: &[(&str, G4TokenKind)] = &[
    ("grammar", G4TokenKind::Grammar),
    ("lexer", G4TokenKind::Lexer),
    ("parser", G4TokenKind::Parser),
    ("fragment", G4TokenKind::Fragment),
    ("protected", G4TokenKind::Protected),
    ("public", G4TokenKind::Public),
    ("private", G4TokenKind::Private),
    ("returns", G4TokenKind::Returns),
    ("locals", G4TokenKind::Locals),
    ("throws", G4TokenKind::Throws),
    ("options", G4TokenKind::Options),
    ("tokens", G4TokenKind::Tokens),
    ("channels", G4TokenKind::Channels),
    ("import", G4TokenKind::Import),
    ("mode", G4TokenKind::Mode),
];

pub struct G4Lexer {
    input: Vec<char>,
    pos: usize,
    line: usize,
    col: usize,
    tokens: Vec<G4Token>,
    /// `options {}`/`tokens {}`/`channels {}` block nesting — `;` inside
    /// these is not a rule boundary.
    decl_depth: usize,
    /// True between a rule/header `;` and the next rule's `:` — the window
    /// where a rule-name `Id` can appear.
    expecting_rule_name: bool,
    /// First `Id` seen while `expecting_rule_name` — the rule name.
    rule_name_candidate: Option<String>,
    /// Set by `@` while expecting a rule name (grammar-level `@x::y`
    /// actions); cleared by the action's `{...}` block.
    suppress_name_until_action: bool,
    /// Whether the rule whose `:` was most recently committed is a lexer
    /// rule (uppercase name) — decides `[` bracket scanning.
    cur_is_lexer_rule: bool,
}

impl G4Lexer {
    pub fn new(input: &str) -> Self {
        Self {
            input: input.chars().collect(),
            pos: 0,
            line: 1,
            col: 1,
            tokens: Vec::new(),
            decl_depth: 0,
            expecting_rule_name: true,
            rule_name_candidate: None,
            suppress_name_until_action: false,
            cur_is_lexer_rule: false,
        }
    }

    /// Track rule context so `[` brackets can be scanned correctly:
    /// ANTLR char sets in lexer rules are FLAT (`[` inside is a literal
    /// member, e.g. `[\]\\[]`), while parser-rule brackets — rule args
    /// `r[a, b]`, `returns [T x]`, `catch [E e]` — may nest (`int[]`).
    fn observe_token(&mut self, tok: &G4Token) {
        match tok.kind {
            G4TokenKind::Lbrace => self.decl_depth += 1,
            G4TokenKind::Rbrace => self.decl_depth = self.decl_depth.saturating_sub(1),
            G4TokenKind::At if self.expecting_rule_name => {
                self.suppress_name_until_action = true;
            }
            G4TokenKind::Action => self.suppress_name_until_action = false,
            G4TokenKind::Id
                if self.expecting_rule_name
                    && self.decl_depth == 0
                    && !self.suppress_name_until_action
                    && self.rule_name_candidate.is_none()
                    // `catch`/`finally` are reserved in ANTLR and only
                    // appear in post-rule exception groups — never names.
                    && tok.text != "catch"
                    && tok.text != "finally" =>
            {
                self.rule_name_candidate = Some(tok.text.clone());
            }
            G4TokenKind::Colon => {
                if let Some(name) = self.rule_name_candidate.take() {
                    self.cur_is_lexer_rule = name
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_uppercase());
                    self.expecting_rule_name = false;
                }
            }
            G4TokenKind::Semi if self.decl_depth == 0 => {
                self.expecting_rule_name = true;
                self.rule_name_candidate = None;
            }
            _ => {}
        }
    }

    fn push_tok(&mut self, tok: G4Token) {
        self.observe_token(&tok);
        self.tokens.push(tok);
    }

    /// Whether the `[` being scanned belongs to a parser-rule bracket
    /// (nested scan) or a lexer char set (flat scan).
    fn brackets_nest(&self) -> bool {
        match &self.rule_name_candidate {
            // Spec zone (`returns`/`locals`/`options` before `:`): the
            // pending name's case tells us the rule type.
            Some(name) => !name.chars().next().is_some_and(|c| c.is_uppercase()),
            None => !self.cur_is_lexer_rule,
        }
    }

    pub fn tokenize(mut self) -> crate::core::Result<Vec<G4Token>> {
        while self.pos < self.input.len() {
            self.skip_whitespace_and_comments()?;
            if self.pos >= self.input.len() {
                break;
            }

            let c = self.input[self.pos];
            let offset = self.pos;
            let line = self.line;
            let col = self.col;

            if c == '\'' {
                let tok = self.read_string_literal()?;
                self.push_tok(tok);
            } else if c == '{' {
                let tok = self.read_open_brace(offset, line, col)?;
                self.push_tok(tok);
            } else if c == '<' {
                let tok = self.read_element_options(offset, line, col)?;
                self.push_tok(tok);
            } else if c == '[' {
                self.read_bracket_tokens();
            } else if c.is_ascii_digit() {
                let tok = self.read_number(offset, line, col);
                self.push_tok(tok);
            } else if c.is_alphabetic() || c == '_' {
                let tok = self.read_identifier(offset, line, col);
                self.push_tok(tok);
            } else {
                let tok = self.read_symbol(offset, line, col)?;
                self.push_tok(tok);
            }
        }

        self.tokens.push(G4Token::eof(self.line, self.col, self.pos));
        Ok(self.tokens)
    }

    /// Tokenize with error recovery. Instead of bailing on the first error,
    /// collects diagnostics into the returned `Vec<Diagnostic>` and continues
    /// tokenizing. Unterminated strings / actions / comments emit an EOF
    /// after recording a diagnostic; unexpected characters are skipped.
    pub fn tokenize_recover(mut self) -> (Vec<G4Token>, Vec<crate::core::Diagnostic>) {
        let mut diagnostics: Vec<crate::core::Diagnostic> = Vec::new();

        while self.pos < self.input.len() {
            if let Err(e) = self.skip_whitespace_and_comments() {
                if let Some(d) = diagnostic_from_error(&e) {
                    diagnostics.push(d);
                }
                if self.pos >= self.input.len() {
                    break;
                }
            }
            if self.pos >= self.input.len() {
                break;
            }

            let c = self.input[self.pos];
            let offset = self.pos;
            let line = self.line;
            let col = self.col;

            if c == '\'' {
                match self.read_string_literal() {
                    Ok(tok) => self.push_tok(tok),
                    Err(e) => {
                        if let Some(d) = diagnostic_from_error(&e) {
                            diagnostics.push(d);
                        }
                        self.recover_to_eof();
                    }
                }
            } else if c == '{' {
                match self.read_open_brace(offset, line, col) {
                    Ok(tok) => self.push_tok(tok),
                    Err(e) => {
                        if let Some(d) = diagnostic_from_error(&e) {
                            diagnostics.push(d);
                        }
                        self.recover_to_eof();
                    }
                }
            } else if c == '<' {
                match self.read_element_options(offset, line, col) {
                    Ok(tok) => self.push_tok(tok),
                    Err(e) => {
                        if let Some(d) = diagnostic_from_error(&e) {
                            diagnostics.push(d);
                        }
                        self.recover_to_eof();
                    }
                }
            } else if c == '[' {
                self.read_bracket_tokens();
            } else if c.is_ascii_digit() {
                let tok = self.read_number(offset, line, col);
                self.push_tok(tok);
            } else if c.is_alphabetic() || c == '_' {
                let tok = self.read_identifier(offset, line, col);
                self.push_tok(tok);
            } else {
                match self.read_symbol(offset, line, col) {
                    Ok(tok) => self.push_tok(tok),
                    Err(e) => {
                        if let Some(d) = diagnostic_from_error(&e) {
                            diagnostics.push(d);
                        }
                        if self.pos < self.input.len() {
                            self.advance();
                        }
                    }
                }
            }
        }

        self.tokens.push(G4Token::eof(self.line, self.col, self.pos));
        (self.tokens, diagnostics)
    }

    fn recover_to_eof(&mut self) {
        while self.pos < self.input.len() {
            self.advance();
        }
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.input.get(self.pos + offset).copied()
    }

    fn advance(&mut self) -> Option<char> {
        if self.pos < self.input.len() {
            let c = self.input[self.pos];
            self.pos += 1;
            if c == '\n' {
                self.line += 1;
                self.col = 1;
            } else {
                self.col += 1;
            }
            Some(c)
        } else {
            None
        }
    }

    fn skip_whitespace_and_comments(&mut self) -> crate::core::Result<()> {
        while self.pos < self.input.len() {
            let c = self.input[self.pos];
            if c.is_whitespace() {
                self.advance();
            } else if c == '/' && self.peek_at(1) == Some('/') {
                while self.pos < self.input.len() && self.input[self.pos] != '\n' {
                    self.advance();
                }
            } else if c == '/' && self.peek_at(1) == Some('*') {
                // ANTLR .g4 comments do NOT nest: the comment ends at the
                // first `*/`, matching ANTLR4Lexer's `'/*' .*? '*/'`.
                self.advance();
                self.advance();
                let mut closed = false;
                while self.pos < self.input.len() {
                    if self.input[self.pos] == '*' && self.peek_at(1) == Some('/') {
                        self.advance();
                        self.advance();
                        closed = true;
                        break;
                    }
                    self.advance();
                }
                if !closed {
                    return Err(crate::core::Error::lexer(self.line, self.col, "Unterminated block comment"));
                }
            } else {
                break;
            }
        }
        Ok(())
    }

    fn read_string_literal(&mut self) -> crate::core::Result<G4Token> {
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
    fn read_open_brace(&mut self, offset: usize, line: usize, col: usize) -> crate::core::Result<G4Token> {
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
    fn read_bracket_tokens(&mut self) {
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

    fn read_action_block(&mut self, offset: usize, line: usize, col: usize) -> crate::core::Result<G4Token> {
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
    fn read_element_options(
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
    fn read_bracket_content(&mut self, nest: bool) -> String {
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

    fn read_number(&mut self, offset: usize, line: usize, col: usize) -> G4Token {
        let mut text = String::new();
        while self.pos < self.input.len() && self.input[self.pos].is_ascii_digit() {
            text.push(self.input[self.pos]);
            self.advance();
        }
        G4Token::new(G4TokenKind::IntLit, &text, line, col, offset)
    }

    fn read_identifier(&mut self, offset: usize, line: usize, col: usize) -> G4Token {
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

    fn read_symbol(&mut self, offset: usize, line: usize, col: usize) -> crate::core::Result<G4Token> {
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

fn diagnostic_from_error(err: &crate::core::Error) -> Option<crate::core::Diagnostic> {
    use crate::core::Diagnostic;
    match err {
        crate::core::Error::Lexer { location, message } => Some(
            Diagnostic::error(message.clone()).with_location(location.clone())
        ),
        crate::core::Error::Parser { location, message } => Some(
            Diagnostic::error(message.clone()).with_location(location.clone())
        ),
        _ => Some(Diagnostic::error(err.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token_kinds(source: &str) -> Vec<G4TokenKind> {
        let lexer = G4Lexer::new(source);
        let tokens = lexer.tokenize().unwrap();
        tokens.into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn test_empty_input() {
        let kinds = token_kinds("");
        assert_eq!(kinds, vec![G4TokenKind::Eof]);
    }

    #[test]
    fn test_simple_grammar_header() {
        let kinds = token_kinds("grammar Calc;");
        assert_eq!(kinds, vec![
            G4TokenKind::Grammar,
            G4TokenKind::Id,
            G4TokenKind::Semi,
            G4TokenKind::Eof,
        ]);
    }

    #[test]
    fn test_lexer_grammar_header() {
        let kinds = token_kinds("lexer grammar MyLexer;");
        assert_eq!(kinds, vec![
            G4TokenKind::Lexer,
            G4TokenKind::Grammar,
            G4TokenKind::Id,
            G4TokenKind::Semi,
            G4TokenKind::Eof,
        ]);
    }

    #[test]
    fn test_parser_grammar_header() {
        let kinds = token_kinds("parser grammar MyParser;");
        assert_eq!(kinds, vec![
            G4TokenKind::Parser,
            G4TokenKind::Grammar,
            G4TokenKind::Id,
            G4TokenKind::Semi,
            G4TokenKind::Eof,
        ]);
    }

    #[test]
    fn test_rule_definition() {
        let kinds = token_kinds("expr: term '+' term;");
        assert_eq!(kinds, vec![
            G4TokenKind::Id,
            G4TokenKind::Colon,
            G4TokenKind::Id,
            G4TokenKind::StringLit,
            G4TokenKind::Id,
            G4TokenKind::Semi,
            G4TokenKind::Eof,
        ]);
    }

    #[test]
    fn test_string_literal() {
        let lexer = G4Lexer::new("'hello'");
        let tokens = lexer.tokenize().unwrap();
        assert_eq!(tokens.len(), 2);
        assert_eq!(tokens[0].kind, G4TokenKind::StringLit);
        assert_eq!(tokens[0].text, "hello");
    }

    #[test]
    fn test_escaped_string_literal() {
        let lexer = G4Lexer::new("'hello\\nworld'");
        let tokens = lexer.tokenize().unwrap();
        assert_eq!(tokens[0].kind, G4TokenKind::StringLit);
        assert_eq!(tokens[0].text, "hello\nworld");
    }

    #[test]
    fn test_escaped_quote_in_string() {
        let lexer = G4Lexer::new("'it''s'");
        let tokens = lexer.tokenize().unwrap();
        assert_eq!(tokens[0].text, "it's");
    }

    #[test]
    fn test_character_class() {
        let lexer = G4Lexer::new("[a-zA-Z0-9]");
        let tokens = lexer.tokenize().unwrap();
        assert_eq!(tokens.len(), 4);
        assert_eq!(tokens[0].kind, G4TokenKind::Lbrack);
        assert_eq!(tokens[1].kind, G4TokenKind::BracketContent);
        assert_eq!(tokens[1].text, "a-zA-Z0-9");
        assert_eq!(tokens[2].kind, G4TokenKind::Rbrack);
        assert_eq!(tokens[3].kind, G4TokenKind::Eof);
    }

    #[test]
    fn test_charset_with_whitespace() {
        let lexer = G4Lexer::new("[ \\t\\r\\n]");
        let tokens = lexer.tokenize().unwrap();
        assert_eq!(tokens[1].kind, G4TokenKind::BracketContent);
    }

    #[test]
    fn test_bracket_content_preserves_arbitrary_chars() {
        // Sets may contain quotes, slashes, parens, etc. — the lexer must
        // not try to classify the content; the parser decides by position.
        let lexer = G4Lexer::new(r#"["\\/bfnrt]"#);
        let tokens = lexer.tokenize().unwrap();
        assert_eq!(tokens[0].kind, G4TokenKind::Lbrack);
        assert_eq!(tokens[1].kind, G4TokenKind::BracketContent);
        assert_eq!(tokens[1].text, r#""\\/bfnrt"#);
        assert_eq!(tokens[2].kind, G4TokenKind::Rbrack);
    }

    #[test]
    fn test_brace_after_options_is_lbrace_not_action() {
        let lexer = G4Lexer::new("options { caseSensitive = true; }");
        let tokens = lexer.tokenize().unwrap();
        assert_eq!(tokens[1].kind, G4TokenKind::Lbrace);
        assert_eq!(tokens[tokens.len() - 2].kind, G4TokenKind::Rbrace);
    }

    #[test]
    fn test_brace_after_header_name_is_action() {
        let lexer = G4Lexer::new("@header { package foo; }");
        let tokens = lexer.tokenize().unwrap();
        assert_eq!(tokens[2].kind, G4TokenKind::Action);
    }

    #[test]
    fn test_brace_after_tokens_and_channels_keywords() {
        for kw in ["tokens", "channels"] {
            let source = format!("{} {{ A, B }}", kw);
            let tokens = G4Lexer::new(&source).tokenize().unwrap();
            assert_eq!(tokens[1].kind, G4TokenKind::Lbrace, "{}", kw);
        }
    }

    #[test]
    fn test_number_literal() {
        let lexer = G4Lexer::new("42");
        let tokens = lexer.tokenize().unwrap();
        assert_eq!(tokens[0].kind, G4TokenKind::IntLit);
        assert_eq!(tokens[0].text, "42");
    }

    #[test]
    fn test_symbols() {
        let kinds = token_kinds("; : , . .. = += ? * + ~ | -> ( ) # @ ! $ ^");
        assert_eq!(kinds, vec![
            G4TokenKind::Semi,
            G4TokenKind::Colon,
            G4TokenKind::Comma,
            G4TokenKind::Dot,
            G4TokenKind::DotDot,
            G4TokenKind::Assign,
            G4TokenKind::PlusAssign,
            G4TokenKind::Question,
            G4TokenKind::Star,
            G4TokenKind::Plus,
            G4TokenKind::Tilde,
            G4TokenKind::Pipe,
            G4TokenKind::Rarrow,
            G4TokenKind::Lparen,
            G4TokenKind::Rparen,
            G4TokenKind::Hash,
            G4TokenKind::At,
            G4TokenKind::Bang,
            G4TokenKind::Dollar,
            G4TokenKind::Caret,
            G4TokenKind::Eof,
        ]);
    }

    #[test]
    fn test_keywords() {
        let kinds = token_kinds(
            "grammar lexer parser fragment protected public private returns locals throws options tokens channels import mode"
        );
        assert_eq!(kinds, vec![
            G4TokenKind::Grammar,
            G4TokenKind::Lexer,
            G4TokenKind::Parser,
            G4TokenKind::Fragment,
            G4TokenKind::Protected,
            G4TokenKind::Public,
            G4TokenKind::Private,
            G4TokenKind::Returns,
            G4TokenKind::Locals,
            G4TokenKind::Throws,
            G4TokenKind::Options,
            G4TokenKind::Tokens,
            G4TokenKind::Channels,
            G4TokenKind::Import,
            G4TokenKind::Mode,
            G4TokenKind::Eof,
        ]);
    }

    #[test]
    fn test_line_comment() {
        let kinds = token_kinds("grammar Test; // this is a comment");
        assert_eq!(kinds, vec![
            G4TokenKind::Grammar,
            G4TokenKind::Id,
            G4TokenKind::Semi,
            G4TokenKind::Eof,
        ]);
    }

    #[test]
    fn test_block_comment() {
        let kinds = token_kinds("grammar /* comment */ Test;");
        assert_eq!(kinds, vec![
            G4TokenKind::Grammar,
            G4TokenKind::Id,
            G4TokenKind::Semi,
            G4TokenKind::Eof,
        ]);
    }

    #[test]
    fn test_block_comment_does_not_nest() {
        // ANTLR .g4 comments end at the first `*/`; a `/*` inside is just text.
        // `outer */` after the close becomes stray tokens (invalid here), so
        // test the clean case: two sequential comments.
        let kinds = token_kinds("grammar /* outer /* inner */ Test;");
        assert_eq!(kinds, vec![
            G4TokenKind::Grammar,
            G4TokenKind::Id,
            G4TokenKind::Semi,
            G4TokenKind::Eof,
        ]);
    }

    #[test]
    fn test_unterminated_string() {
        let lexer = G4Lexer::new("'hello");
        assert!(lexer.tokenize().is_err());
    }

    #[test]
    fn test_unterminated_block_comment() {
        let lexer = G4Lexer::new("grammar /* unterminated");
        assert!(lexer.tokenize().is_err());
    }

    #[test]
    fn test_unexpected_character() {
        let lexer = G4Lexer::new("grammar Test; %");
        assert!(lexer.tokenize().is_err());
    }

    #[test]
    fn test_lexer_command_arrow() {
        let kinds = token_kinds("-> skip");
        assert_eq!(kinds, vec![
            G4TokenKind::Rarrow,
            G4TokenKind::Id,
            G4TokenKind::Eof,
        ]);
    }

    #[test]
    fn test_action_block() {
        let lexer = G4Lexer::new("{ x + y }");
        let tokens = lexer.tokenize().unwrap();
        assert_eq!(tokens.len(), 2);
        assert_eq!(tokens[0].kind, G4TokenKind::Action);
        assert_eq!(tokens[0].text, "x + y");
    }

    #[test]
    fn test_nested_action_block() {
        let lexer = G4Lexer::new("{ if (x) { y } }");
        let tokens = lexer.tokenize().unwrap();
        assert_eq!(tokens[0].kind, G4TokenKind::Action);
        assert_eq!(tokens[0].text, "if (x) { y }");
    }

    #[test]
    fn test_token_location() {
        let lexer = G4Lexer::new("grammar\nTest;");
        let tokens = lexer.tokenize().unwrap();
        assert_eq!(tokens[0].line, 1);
        assert_eq!(tokens[0].col, 1);
        assert_eq!(tokens[1].line, 2);
        assert_eq!(tokens[1].col, 1);
    }

    use proptest::prelude::*;

    proptest! {
        #[test]
        fn prop_lexer_never_panics(input in "[a-zA-Z0-9_;:|*+?(){}\\[\\]\\.\\->=,!@#$%^&~'\" \\t\\n\\r]*") {
            let lexer = G4Lexer::new(&input);
            let _ = lexer.tokenize(); // must not panic
        }

        #[test]
        fn prop_whitespace_only_yields_eof(input in "[ \\t\\n\\r]+") {
            let lexer = G4Lexer::new(&input);
            let tokens = lexer.tokenize().unwrap();
            assert_eq!(tokens.len(), 1);
            assert_eq!(tokens[0].kind, G4TokenKind::Eof);
        }

        #[test]
        fn prop_comment_only_yields_eof(comment in "//[a-zA-Z0-9_ ]*\\n") {
            let lexer = G4Lexer::new(&comment);
            let tokens = lexer.tokenize().unwrap();
            assert_eq!(tokens.len(), 1);
            assert_eq!(tokens[0].kind, G4TokenKind::Eof);
        }

        #[test]
        fn prop_grammar_header_tokens(name in "[a-zA-Z][a-zA-Z0-9_]*") {
            let source = format!("grammar {};", name);
            let lexer = G4Lexer::new(&source);
            let tokens = lexer.tokenize().unwrap();
            assert_eq!(tokens.len(), 4);
            assert_eq!(tokens[0].kind, G4TokenKind::Grammar);
            assert_eq!(tokens[1].kind, G4TokenKind::Id);
            assert_eq!(tokens[1].text, name);
            assert_eq!(tokens[2].kind, G4TokenKind::Semi);
            assert_eq!(tokens[3].kind, G4TokenKind::Eof);
        }
    }

    #[test]
    fn test_recover_skips_unexpected_char() {
        let (tokens, diags) = G4Lexer::new("grammar Test; %").tokenize_recover();
        assert!(!diags.is_empty(), "expected at least one diagnostic for '%'");
        assert_eq!(
            tokens.last().unwrap().kind,
            G4TokenKind::Eof,
            "tokenization should finish with EOF"
        );
    }

    #[test]
    fn test_recover_collects_multiple_diagnostics() {
        let (tokens, diags) = G4Lexer::new("grammar Test; % & \\").tokenize_recover();
        assert!(
            diags.len() >= 2,
            "expected 2+ diagnostics, got {} ({:?})",
            diags.len(),
            diags
        );
        assert_eq!(tokens.last().unwrap().kind, G4TokenKind::Eof);
    }

    #[test]
    fn test_recover_unterminated_string_records_diagnostic() {
        let (_tokens, diags) = G4Lexer::new("grammar Test; 'oops").tokenize_recover();
        assert!(
            diags.iter().any(|d| d.message.contains("string")),
            "expected string diagnostic, got {:?}",
            diags
        );
    }

    #[test]
    fn test_recover_clean_input_has_no_diagnostics() {
        let (_tokens, diags) = G4Lexer::new("grammar Test; start: EOF;").tokenize_recover();
        assert!(diags.is_empty(), "expected no diagnostics, got {:?}", diags);
    }

    // --- string literal escapes -----------------------------------------

    fn string_literals(source: &str) -> Vec<String> {
        G4Lexer::new(source)
            .tokenize()
            .unwrap()
            .into_iter()
            .filter(|t| t.kind == G4TokenKind::StringLit)
            .map(|t| t.text)
            .collect()
    }

    #[test]
    fn test_string_literal_escape_decoding() {
        let texts = string_literals(r"grammar T; A: 'a\nb' 'c\td' 'e\rf';");
        assert_eq!(texts, vec!["a\nb".to_string(), "c\td".to_string(), "e\rf".to_string()]);
    }

    #[test]
    fn test_string_literal_quote_escapes_and_doubling() {
        // \' and \" decode; '' is ANTLR's doubled-quote escape.
        let texts = string_literals(r#"grammar T; A: 'it\'s' 'say \"hi\"' 'it''s';"#);
        assert_eq!(
            texts,
            vec![
                "it's".to_string(),
                "say \"hi\"".to_string(),
                "it's".to_string()
            ]
        );
    }

    #[test]
    fn test_string_literal_unicode_escapes() {
        let texts = string_literals(r"grammar T; A: 'A' 'B';");
        assert_eq!(texts, vec!["A".to_string(), "B".to_string()]);
        let texts = string_literals(r"grammar T; A: '\q';");
        assert_eq!(texts, vec!["q".to_string()]); // unknown escape → literal char
    }

    #[test]
    fn test_string_literal_unterminated_is_error() {
        let result = G4Lexer::new("grammar T; A: 'abc\n;").tokenize();
        assert!(result.is_err());
    }

    // --- action blocks ----------------------------------------------------

    fn action_texts(source: &str) -> Vec<String> {
        G4Lexer::new(source)
            .tokenize()
            .unwrap()
            .into_iter()
            .filter(|t| t.kind == G4TokenKind::Action)
            .map(|t| t.text)
            .collect()
    }

    #[test]
    fn test_action_block_nested_braces_and_strings() {
        // Inner braces must not terminate the block; quotes inside strings
        // must not either.
        let texts = action_texts(r#"grammar T; s: 'a' {if (x) { y('a}b'); } f("c}d"); };"#);
        assert_eq!(texts.len(), 1);
        assert!(texts[0].contains("if (x)"));
        assert!(texts[0].contains("y('a}b')"));
    }

    #[test]
    fn test_action_block_comments_and_escapes() {
        // /* */ comments and \-escaped quotes inside strings are preserved.
        let texts = action_texts(r#"grammar T; s: 'a' { /* note } tricky */ f('x\'y'); };"#);
        assert_eq!(texts.len(), 1);
        assert!(texts[0].contains("/* note } tricky */"));
        assert!(texts[0].contains("'x\\'y'"));
    }

    #[test]
    fn test_action_block_unterminated_is_error() {
        let result = G4Lexer::new("grammar T; s: 'a' { foo(").tokenize();
        assert!(result.is_err());
    }

    // --- bracket content ---------------------------------------------------

    #[test]
    fn test_bracket_content_nested_and_escaped() {
        let tokens = G4Lexer::new("grammar T; s returns [int[3] x] : 'a';")
            .tokenize()
            .unwrap();
        let content = tokens
            .iter()
            .find(|t| t.kind == G4TokenKind::BracketContent)
            .expect("expected BracketContent token");
        assert_eq!(content.text, "int[3] x");

        // \] inside brackets must not terminate the scan.
        let tokens = G4Lexer::new(r"grammar T; s returns [a\]b] : 'x';")
            .tokenize()
            .unwrap();
        let content = tokens
            .iter()
            .find(|t| t.kind == G4TokenKind::BracketContent)
            .unwrap();
        assert_eq!(content.text, r"a\]b");
    }

    #[test]
    fn test_lexer_charset_with_literal_lbrack_is_flat() {
        // In a lexer rule, `[` inside `[...]` is a literal member, not
        // nesting — the set ends at the first unescaped `]`.
        let tokens = G4Lexer::new(r"lexer grammar L; A: [\]\\[];")
            .tokenize()
            .unwrap();
        let content = tokens
            .iter()
            .find(|t| t.kind == G4TokenKind::BracketContent)
            .unwrap();
        assert_eq!(content.text, r"\]\\[");
    }

    #[test]
    fn test_parser_rule_brackets_still_nest() {
        // Parser-rule brackets (args/returns/locals/catch) keep nesting so
        // array types like `int[]` scan correctly.
        let tokens = G4Lexer::new("grammar T; s returns [int[] x] : r[int[3] y]; r[ int z ]: 'a';")
            .tokenize()
            .unwrap();
        let contents: Vec<_> = tokens
            .iter()
            .filter(|t| t.kind == G4TokenKind::BracketContent)
            .map(|t| t.text.as_str())
            .collect();
        assert_eq!(contents, vec!["int[] x", "int[3] y", " int z "]);
    }

    // --- misc tokens ---------------------------------------------------------

    #[test]
    fn test_number_and_double_char_operators() {
        let kinds = token_kinds("options { x = 42; } a == b .. c -> d");
        assert!(kinds.contains(&G4TokenKind::IntLit));
        // `==` lexes as a single Assign token (text keeps the first char).
        let toks = G4Lexer::new("a == b").tokenize().unwrap();
        let assigns: Vec<_> = toks.iter().filter(|t| t.kind == G4TokenKind::Assign).collect();
        assert_eq!(assigns.len(), 1);
    }

    #[test]
    fn test_recover_unexpected_character_skipped() {
        // A stray backtick is not a valid symbol → diagnostic + skip.
        let (tokens, diags) = G4Lexer::new("grammar T; ` s: 'a';").tokenize_recover();
        assert!(!diags.is_empty());
        assert!(tokens.iter().any(|t| t.kind == G4TokenKind::Semi));
    }
}
