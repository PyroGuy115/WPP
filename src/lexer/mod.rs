use std::fmt;

pub mod token;

use self::token::{Keyword, LexedSource, Operator, Position, Span, Token, TokenKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    pub filename: String,
    pub message: String,
    pub span: Span,
    pub source_line: String,
    caret_prefix: String,
}

impl fmt::Display for LexError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            formatter,
            "{}:{}:{}: error: {}",
            self.filename, self.span.start.line, self.span.start.column, self.message
        )?;
        writeln!(formatter, "  {}", self.source_line)?;
        write!(formatter, "  {}^", self.caret_prefix)
    }
}

impl std::error::Error for LexError {}

/// Convert Wagner++ source text into tokens, including a final EOF token.
pub fn lex(source: &str) -> Result<Vec<Token>, LexError> {
    lex_named("<memory>", source).map(|file| file.tokens)
}

/// Lex source while retaining its filename with the returned token stream.
pub fn lex_named(filename: &str, source: &str) -> Result<LexedSource, LexError> {
    let tokens = Lexer::new(filename, source).tokenize()?;
    Ok(LexedSource {
        filename: filename.to_owned(),
        tokens,
    })
}

struct Lexer<'source> {
    filename: &'source str,
    source: &'source str,
    chars: Vec<char>,
    byte_offsets: Vec<usize>,
    cursor: usize,
    line: usize,
    column: usize,
    previous_was_cr: bool,
}

impl<'source> Lexer<'source> {
    fn new(filename: &'source str, source: &'source str) -> Self {
        let chars: Vec<char> = source.chars().collect();
        let mut byte_offsets: Vec<usize> =
            source.char_indices().map(|(offset, _)| offset).collect();
        byte_offsets.push(source.len());
        Self {
            filename,
            source,
            chars,
            byte_offsets,
            cursor: 0,
            line: 1,
            column: 1,
            previous_was_cr: false,
        }
    }

    fn tokenize(mut self) -> Result<Vec<Token>, LexError> {
        let mut tokens = Vec::new();
        loop {
            self.skip_trivia()?;
            let start = self.position();
            let Some(character) = self.peek() else {
                tokens.push(Token {
                    kind: TokenKind::EndOfFile,
                    span: Span { start, end: start },
                });
                return Ok(tokens);
            };

            let kind = if is_identifier_start(character) {
                self.scan_identifier()
            } else if character.is_ascii_digit()
                || (character == '.' && self.peek_next().is_some_and(|c| c.is_ascii_digit()))
            {
                self.scan_number()?
            } else {
                self.scan_punctuation_or_literal()?
            };
            tokens.push(Token {
                kind,
                span: Span {
                    start,
                    end: self.position(),
                },
            });
        }
    }

    fn position(&self) -> Position {
        Position {
            offset: self.byte_offsets[self.cursor],
            line: self.line,
            column: self.column,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.cursor).copied()
    }

    fn peek_next(&self) -> Option<char> {
        self.chars.get(self.cursor + 1).copied()
    }

    fn advance(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.cursor += 1;
        match character {
            '\r' => {
                self.line += 1;
                self.column = 1;
                self.previous_was_cr = true;
            }
            '\n' => {
                if !self.previous_was_cr {
                    self.line += 1;
                }
                self.column = 1;
                self.previous_was_cr = false;
            }
            _ => {
                self.column += 1;
                self.previous_was_cr = false;
            }
        }
        Some(character)
    }

    fn error(&self, start: Position, message: impl Into<String>) -> LexError {
        let source_prefix = &self.source[..start.offset];
        let line_start = source_prefix
            .char_indices()
            .filter(|(_, character)| matches!(*character, '\n' | '\r'))
            .map(|(offset, character)| offset + character.len_utf8())
            .last()
            .unwrap_or(0);
        let source_suffix = &self.source[start.offset..];
        let line_end = source_suffix
            .char_indices()
            .find(|(_, character)| matches!(*character, '\n' | '\r'))
            .map_or(self.source.len(), |(offset, _)| start.offset + offset);
        let source_line = self.source[line_start..line_end].to_owned();
        let caret_prefix = self.source[line_start..start.offset]
            .chars()
            .map(|character| if character == '\t' { '\t' } else { ' ' })
            .collect();
        LexError {
            filename: self.filename.to_owned(),
            message: message.into(),
            span: Span {
                start,
                end: self.position(),
            },
            source_line,
            caret_prefix,
        }
    }

    fn skip_trivia(&mut self) -> Result<(), LexError> {
        loop {
            match self.peek() {
                Some(character) if character.is_whitespace() => {
                    self.advance();
                }
                Some('/') if self.peek_next() == Some('/') => {
                    self.advance();
                    self.advance();
                    while !matches!(self.peek(), None | Some('\n' | '\r')) {
                        self.advance();
                    }
                }
                Some('/') if self.peek_next() == Some('*') => {
                    let start = self.position();
                    self.advance();
                    self.advance();
                    let mut closed = false;
                    while self.peek().is_some() {
                        if self.peek() == Some('*') && self.peek_next() == Some('/') {
                            self.advance();
                            self.advance();
                            closed = true;
                            break;
                        }
                        self.advance();
                    }
                    if !closed {
                        return Err(self.error(start, "unterminated block comment"));
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn scan_identifier(&mut self) -> TokenKind {
        let start = self.cursor;
        self.advance();
        while self.peek().is_some_and(is_identifier_continue) {
            self.advance();
        }
        let identifier = self.slice(start, self.cursor);
        match identifier {
            "true" => TokenKind::BooleanLiteral(true),
            "false" => TokenKind::BooleanLiteral(false),
            _ => match Keyword::from_identifier(identifier) {
                Some(keyword) => TokenKind::Keyword(keyword),
                None => TokenKind::Identifier(identifier.to_owned()),
            },
        }
    }

    fn scan_number(&mut self) -> Result<TokenKind, LexError> {
        let start_cursor = self.cursor;
        let start = self.position();
        let mut is_float = false;
        let mut radix = 10;

        if self.peek() == Some('.') {
            is_float = true;
            self.advance();
            self.scan_digit_run(10)?;
        } else if self.peek() == Some('0') && matches!(self.peek_next(), Some('x' | 'X')) {
            radix = 16;
            self.advance();
            self.advance();
            if !self.scan_digit_run(radix)? {
                return Err(self.error(start, "expected a hexadecimal digit after `0x`"));
            }
        } else if self.peek() == Some('0') && matches!(self.peek_next(), Some('b' | 'B')) {
            radix = 2;
            self.advance();
            self.advance();
            if !self.scan_digit_run(radix)? {
                return Err(self.error(start, "expected a binary digit after `0b`"));
            }
        } else {
            self.scan_digit_run(10)?;
            if self.peek() == Some('.') && self.peek_next() != Some('.') {
                is_float = true;
                self.advance();
                self.scan_digit_run(10)?;
            }
            if matches!(self.peek(), Some('e' | 'E')) {
                is_float = true;
                self.advance();
                if matches!(self.peek(), Some('+' | '-')) {
                    self.advance();
                }
                if !self.scan_digit_run(10)? {
                    return Err(self.error(start, "expected an exponent digit"));
                }
            }
        }

        if self.peek() == Some('.') {
            let next = self.peek_next();
            let third = self.chars.get(self.cursor + 2).copied();
            if radix != 10 && next.is_some_and(|character| character.is_ascii_digit()) {
                return Err(self.error(start, "floating-point literals must use decimal notation"));
            }
            if (is_float && next.is_some_and(|character| character.is_ascii_digit()))
                || (next == Some('.') && third.is_some_and(|character| character.is_ascii_digit()))
            {
                return Err(self.error(start, "multiple decimal points in numeric literal"));
            }
        }

        if radix != 10
            && self
                .peek()
                .is_some_and(|character| character.is_ascii_digit())
        {
            return Err(self.error(start, format!("digit is invalid in base {radix} literal")));
        }

        if self
            .peek()
            .is_some_and(|character| character.is_ascii_alphanumeric())
        {
            let suffix_start = self.cursor;
            while self
                .peek()
                .is_some_and(|character| character.is_ascii_alphabetic())
            {
                self.advance();
            }
            let suffix = self.slice(suffix_start, self.cursor);
            let suffix_is_valid = is_float && matches!(suffix, "f" | "F");
            if !suffix_is_valid {
                return Err(self.error(start, format!("invalid numeric suffix `{suffix}`")));
            }
            if self.peek().is_some_and(is_identifier_continue) {
                return Err(self.error(start, "invalid character after numeric suffix"));
            }
        }

        let literal = self.slice(start_cursor, self.cursor).to_owned();
        Ok(if is_float {
            TokenKind::FloatingLiteral(literal)
        } else {
            TokenKind::IntegerLiteral(literal)
        })
    }

    /// Consume digits and separators. Separators must sit between valid digits.
    fn scan_digit_run(&mut self, radix: u32) -> Result<bool, LexError> {
        let mut saw_digit = false;
        let mut previous_was_digit = false;
        loop {
            match self.peek() {
                Some(character) if character.to_digit(radix).is_some() => {
                    saw_digit = true;
                    previous_was_digit = true;
                    self.advance();
                }
                Some('_') => {
                    let separator = self.position();
                    self.advance();
                    if !previous_was_digit
                        || !self
                            .peek()
                            .is_some_and(|character| character.to_digit(radix).is_some())
                    {
                        return Err(
                            self.error(separator, "digit separators must appear between digits")
                        );
                    }
                    previous_was_digit = false;
                }
                _ => break,
            }
        }
        Ok(saw_digit)
    }

    fn scan_punctuation_or_literal(&mut self) -> Result<TokenKind, LexError> {
        let start = self.position();
        match self.peek().expect("called only when input remains") {
            '"' => self.scan_quoted('"').map(TokenKind::StringLiteral),
            '\'' => {
                let value = self.scan_quoted('\'')?;
                let mut characters = value.chars();
                match (characters.next(), characters.next()) {
                    (Some(character), None) => Ok(TokenKind::CharacterLiteral(character)),
                    _ => Err(self.error(
                        start,
                        "a character literal must contain exactly one character",
                    )),
                }
            }
            '(' => self.single(Operator::LeftParen),
            ')' => self.single(Operator::RightParen),
            '{' => self.single(Operator::LeftBrace),
            '}' => self.single(Operator::RightBrace),
            '[' => self.single(Operator::LeftBracket),
            ']' => self.single(Operator::RightBracket),
            ';' => self.single(Operator::Semicolon),
            ',' => self.single(Operator::Comma),
            '?' => self.single(Operator::Question),
            '~' => self.single(Operator::Tilde),
            ':' => {
                self.advance();
                if self.take_if(':') {
                    Ok(TokenKind::Operator(Operator::Scope))
                } else {
                    Ok(TokenKind::Operator(Operator::Colon))
                }
            }
            '.' => {
                self.advance();
                if self.peek() == Some('.') && self.peek_next() == Some('.') {
                    self.advance();
                    self.advance();
                    Ok(TokenKind::Operator(Operator::Ellipsis))
                } else {
                    Ok(TokenKind::Operator(Operator::Dot))
                }
            }
            '+' => {
                self.scan_one_or_two(Operator::PlusEqual, '+', Operator::PlusPlus, Operator::Plus)
            }
            '-' => {
                self.advance();
                let operator = if self.take_if('=') {
                    Operator::MinusEqual
                } else if self.take_if('-') {
                    Operator::MinusMinus
                } else if self.take_if('>') {
                    Operator::Arrow
                } else {
                    Operator::Minus
                };
                Ok(TokenKind::Operator(operator))
            }
            '*' => self.scan_equal_variant(Operator::Star, Operator::StarEqual),
            '/' => self.scan_equal_variant(Operator::Slash, Operator::SlashEqual),
            '%' => self.scan_equal_variant(Operator::Percent, Operator::PercentEqual),
            '^' => self.scan_equal_variant(Operator::Caret, Operator::CaretEqual),
            '&' => {
                self.advance();
                let operator = if self.take_if('&') {
                    Operator::AmpersandAmpersand
                } else if self.take_if('=') {
                    Operator::AmpersandEqual
                } else {
                    Operator::Ampersand
                };
                Ok(TokenKind::Operator(operator))
            }
            '|' => {
                self.advance();
                let operator = if self.take_if('|') {
                    Operator::PipePipe
                } else if self.take_if('=') {
                    Operator::PipeEqual
                } else {
                    Operator::Pipe
                };
                Ok(TokenKind::Operator(operator))
            }
            '=' => self.scan_equal_variant(Operator::Equal, Operator::EqualEqual),
            '!' => self.scan_equal_variant(Operator::Bang, Operator::BangEqual),
            '<' => {
                self.advance();
                let operator = if self.take_if('<') {
                    if self.take_if('=') {
                        Operator::ShiftLeftEqual
                    } else {
                        Operator::ShiftLeft
                    }
                } else if self.take_if('=') {
                    Operator::LessEqual
                } else {
                    Operator::Less
                };
                Ok(TokenKind::Operator(operator))
            }
            '>' => {
                self.advance();
                let operator = if self.take_if('>') {
                    if self.take_if('=') {
                        Operator::ShiftRightEqual
                    } else {
                        Operator::ShiftRight
                    }
                } else if self.take_if('=') {
                    Operator::GreaterEqual
                } else {
                    Operator::Greater
                };
                Ok(TokenKind::Operator(operator))
            }
            character => {
                self.advance();
                Err(self.error(
                    start,
                    format!("unexpected character `{}`", character.escape_default()),
                ))
            }
        }
    }

    fn scan_quoted(&mut self, delimiter: char) -> Result<String, LexError> {
        let start = self.position();
        self.advance();
        let mut value = String::new();
        loop {
            match self.peek() {
                None => return Err(self.error(start, "unterminated literal")),
                Some(character) if character == delimiter => {
                    self.advance();
                    return Ok(value);
                }
                Some('\n' | '\r') => return Err(self.error(start, "newline in literal")),
                Some('\\') => {
                    self.advance();
                    let escape_start = self.position();
                    let Some(escaped) = self.advance() else {
                        return Err(self.error(start, "unterminated escape sequence"));
                    };
                    value.push(match escaped {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        '0' => '\0',
                        '\\' => '\\',
                        '"' => '"',
                        '\'' => '\'',
                        other => {
                            return Err(self.error(
                                escape_start,
                                format!("unsupported escape sequence `\\{other}`"),
                            ))
                        }
                    });
                }
                Some(character) => {
                    value.push(character);
                    self.advance();
                }
            }
        }
    }

    fn scan_equal_variant(
        &mut self,
        plain: Operator,
        equal: Operator,
    ) -> Result<TokenKind, LexError> {
        self.advance();
        let operator = if self.take_if('=') { equal } else { plain };
        Ok(TokenKind::Operator(operator))
    }

    fn scan_one_or_two(
        &mut self,
        equal_operator: Operator,
        second: char,
        doubled_operator: Operator,
        plain_operator: Operator,
    ) -> Result<TokenKind, LexError> {
        self.advance();
        let operator = if self.take_if('=') {
            equal_operator
        } else if self.take_if(second) {
            doubled_operator
        } else {
            plain_operator
        };
        Ok(TokenKind::Operator(operator))
    }

    fn single(&mut self, operator: Operator) -> Result<TokenKind, LexError> {
        self.advance();
        Ok(TokenKind::Operator(operator))
    }

    fn take_if(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn slice(&self, start_character: usize, end_character: usize) -> &str {
        &self.source[self.byte_offsets[start_character]..self.byte_offsets[end_character]]
    }
}

fn is_identifier_start(character: char) -> bool {
    character == '_' || character.is_ascii_alphabetic()
}

fn is_identifier_continue(character: char) -> bool {
    character == '_' || character.is_ascii_alphanumeric()
}

#[cfg(test)]
mod tests {
    use super::{lex, lex_named};
    use crate::lexer::token::{Keyword, Operator, TokenKind};

    fn kinds(source: &str) -> Vec<TokenKind> {
        lex(source)
            .expect("source should lex")
            .into_iter()
            .map(|token| token.kind)
            .collect()
    }

    #[test]
    fn recognizes_wagner_keywords_and_cpp_operators() {
        let tokens = kinds("int main() { return 0; }");
        assert_eq!(tokens[0], TokenKind::Keyword(Keyword::Int));
        assert_eq!(tokens[1], TokenKind::Identifier("main".into()));
        assert_eq!(tokens[2], TokenKind::Operator(Operator::LeftParen));
        assert_eq!(tokens[5], TokenKind::Keyword(Keyword::Return));
        assert_eq!(tokens.last(), Some(&TokenKind::EndOfFile));
    }

    #[test]
    fn recognizes_every_wagner_keyword() {
        let spellings = [
            "formation",
            "front",
            "otherwise",
            "hold",
            "march",
            "rally",
            "advance",
            "muster",
            "return",
            "constant",
            "expose",
            "conceal",
            "namespace",
            "enum",
            "interface",
            "unsafe",
            "nullptr",
        ];
        let tokens = kinds(&spellings.join(" "));
        for (token, spelling) in tokens.iter().zip(spellings) {
            let TokenKind::Keyword(keyword) = token else {
                panic!("expected `{spelling}` to be a keyword, got {token:?}");
            };
            assert_eq!(keyword.spelling(), spelling);
        }
    }

    #[test]
    fn recognizes_initial_and_fixed_width_type_keywords() {
        let spellings = [
            "void", "bool", "char", "byte", "int", "i8", "i16", "i32", "i64", "u8", "u16", "u32",
            "u64", "usize", "float", "double", "string", "this",
        ];
        let tokens = kinds(&spellings.join(" "));
        for (token, spelling) in tokens.iter().zip(spellings) {
            let TokenKind::Keyword(keyword) = token else {
                panic!("expected `{spelling}` to be a keyword, got {token:?}");
            };
            assert_eq!(keyword.spelling(), spelling);
        }
    }

    #[test]
    fn old_function_return_and_stream_words_are_not_new_syntax_keywords() {
        let tokens = kinds("command withdraw signal listen accord const public");
        for (token, word) in tokens.iter().zip([
            "command", "withdraw", "signal", "listen", "accord", "const", "public",
        ]) {
            assert_eq!(token, &TokenKind::Identifier(word.to_owned()));
        }
    }

    #[test]
    fn distinguishes_boolean_literals_from_keywords() {
        assert_eq!(
            kinds("true false"),
            vec![
                TokenKind::BooleanLiteral(true),
                TokenKind::BooleanLiteral(false),
                TokenKind::EndOfFile,
            ]
        );
    }

    #[test]
    fn keeps_standard_library_names_as_identifiers() {
        let tokens = kinds("endline utilities");
        assert_eq!(tokens[0], TokenKind::Identifier("endline".into()));
        assert_eq!(tokens[1], TokenKind::Identifier("utilities".into()));
    }

    #[test]
    fn lexes_numbers_strings_and_character_escapes() {
        let tokens = kinds("0xff 0b101 1_000 .25 1. 1.5e-2 19.99f \"line\\n\" '\\t'");
        assert_eq!(tokens[0], TokenKind::IntegerLiteral("0xff".into()));
        assert_eq!(tokens[1], TokenKind::IntegerLiteral("0b101".into()));
        assert_eq!(tokens[2], TokenKind::IntegerLiteral("1_000".into()));
        assert_eq!(tokens[3], TokenKind::FloatingLiteral(".25".into()));
        assert_eq!(tokens[4], TokenKind::FloatingLiteral("1.".into()));
        assert_eq!(tokens[5], TokenKind::FloatingLiteral("1.5e-2".into()));
        assert_eq!(tokens[6], TokenKind::FloatingLiteral("19.99f".into()));
        assert_eq!(tokens[7], TokenKind::StringLiteral("line\n".into()));
        assert_eq!(tokens[8], TokenKind::CharacterLiteral('\t'));
    }

    #[test]
    fn decodes_all_supported_string_and_character_escapes() {
        let tokens = kinds("\"\\\\ \\\" \\' \\n \\r \\t \\0\" '\\'' 'é'");
        assert_eq!(
            tokens[0],
            TokenKind::StringLiteral("\\ \" ' \n \r \t \0".into())
        );
        assert_eq!(tokens[1], TokenKind::CharacterLiteral('\''));
        assert_eq!(tokens[2], TokenKind::CharacterLiteral('é'));
    }

    #[test]
    fn skips_line_and_block_comments() {
        let tokens = kinds("// note\nint /* block\n comment */ answer = 42;");
        assert_eq!(tokens[0], TokenKind::Keyword(Keyword::Int));
        assert_eq!(tokens[1], TokenKind::Identifier("answer".into()));
        assert_eq!(tokens[2], TokenKind::Operator(Operator::Equal));
    }

    #[test]
    fn recognizes_every_delimiter_and_operator_spelling() {
        let operators = [
            Operator::LeftParen,
            Operator::RightParen,
            Operator::LeftBrace,
            Operator::RightBrace,
            Operator::LeftBracket,
            Operator::RightBracket,
            Operator::Semicolon,
            Operator::Comma,
            Operator::Dot,
            Operator::Ellipsis,
            Operator::Colon,
            Operator::Scope,
            Operator::Question,
            Operator::Plus,
            Operator::Minus,
            Operator::Star,
            Operator::Slash,
            Operator::Percent,
            Operator::PlusPlus,
            Operator::MinusMinus,
            Operator::Equal,
            Operator::EqualEqual,
            Operator::Bang,
            Operator::BangEqual,
            Operator::Less,
            Operator::LessEqual,
            Operator::Greater,
            Operator::GreaterEqual,
            Operator::Ampersand,
            Operator::Pipe,
            Operator::Caret,
            Operator::Tilde,
            Operator::AmpersandAmpersand,
            Operator::PipePipe,
            Operator::ShiftLeft,
            Operator::ShiftRight,
            Operator::PlusEqual,
            Operator::MinusEqual,
            Operator::StarEqual,
            Operator::SlashEqual,
            Operator::PercentEqual,
            Operator::AmpersandEqual,
            Operator::PipeEqual,
            Operator::CaretEqual,
            Operator::ShiftLeftEqual,
            Operator::ShiftRightEqual,
            Operator::Arrow,
        ];
        for operator in operators {
            assert_eq!(
                kinds(operator.spelling())[0],
                TokenKind::Operator(operator),
                "operator spelling `{}`",
                operator.spelling()
            );
        }
    }

    #[test]
    fn reports_malformed_literals_and_comments() {
        assert!(lex("\"unfinished")
            .unwrap_err()
            .message
            .contains("unterminated"));
        assert!(lex("/* unfinished")
            .unwrap_err()
            .message
            .contains("unterminated"));
        assert!(lex("0b102").unwrap_err().message.contains("base 2"));
        assert!(lex("'ab'").unwrap_err().message.contains("exactly one"));
        assert!(lex("42u").unwrap_err().message.contains("numeric suffix"));
        for (source, expected) in [
            ("0x", "hexadecimal digit"),
            ("0xG", "hexadecimal digit"),
            ("0b", "binary digit"),
            ("0b2", "binary digit"),
            ("1e", "exponent digit"),
            ("1e+", "exponent digit"),
            ("1__2", "digit separators"),
            ("1_", "digit separators"),
            ("1.2.3", "multiple decimal points"),
            ("1..2", "multiple decimal points"),
            ("0x1.2", "decimal notation"),
            ("1f", "numeric suffix"),
            ("1.0f2", "after numeric suffix"),
        ] {
            assert!(
                lex(source).unwrap_err().message.contains(expected),
                "`{source}` should report `{expected}`"
            );
        }
    }

    #[test]
    fn reports_invalid_characters_escapes_and_character_literals() {
        assert!(lex("@")
            .unwrap_err()
            .message
            .contains("unexpected character"));
        let nul_error = lex("\0").unwrap_err();
        assert!(nul_error.message.contains("unexpected character"));
        assert!(!nul_error.message.contains('\0'));
        assert!(lex("\"bad\\q\"")
            .unwrap_err()
            .message
            .contains("unsupported escape"));
        assert!(lex("\"line\nbreak\"")
            .unwrap_err()
            .message
            .contains("newline in literal"));
        assert!(lex("''")
            .unwrap_err()
            .message
            .contains("exactly one character"));
        assert!(lex("'\n'")
            .unwrap_err()
            .message
            .contains("newline in literal"));
        assert!(lex("'a").unwrap_err().message.contains("unterminated"));
    }

    #[test]
    fn retains_filename_and_renders_a_source_diagnostic() {
        let file = lex_named("src/demo.wpp", "int value;\n@").unwrap_err();
        assert_eq!(file.filename, "src/demo.wpp");
        assert_eq!(file.span.start.line, 2);
        assert_eq!(file.span.start.column, 1);
        assert_eq!(file.source_line, "@");
        let rendered = file.to_string();
        assert!(rendered.contains("src/demo.wpp:2:1: error:"));
        assert!(rendered.contains("  @\n  ^"));
    }

    #[test]
    fn keeps_the_filename_with_successful_token_streams() {
        let file = lex_named("examples/hello.wpp", "true").expect("source should lex");
        assert_eq!(file.filename, "examples/hello.wpp");
        assert_eq!(file.tokens[0].kind, TokenKind::BooleanLiteral(true));
    }

    #[test]
    fn preserves_dots_when_the_input_is_not_an_ellipsis() {
        let tokens = kinds(".. ...");
        assert_eq!(tokens[0], TokenKind::Operator(Operator::Dot));
        assert_eq!(tokens[1], TokenKind::Operator(Operator::Dot));
        assert_eq!(tokens[2], TokenKind::Operator(Operator::Ellipsis));
    }

    #[test]
    fn tracks_utf8_byte_offsets_and_source_columns() {
        let tokens = lex("\"é\"\nwithdraw 1;").expect("source should lex");
        assert_eq!(tokens[1].span.start.line, 2);
        assert_eq!(tokens[1].span.start.column, 1);
        assert_eq!(tokens[1].span.start.offset, "\"é\"\n".len());
    }

    #[test]
    fn tracks_lf_crlf_and_cr_line_endings() {
        for newline in ["\n", "\r\n", "\r"] {
            let source = format!("int value;{newline}@");
            let error = lex_named("newlines.wpp", &source).unwrap_err();
            assert_eq!(error.span.start.line, 2, "newline {newline:?}");
            assert_eq!(error.span.start.column, 1, "newline {newline:?}");
            assert_eq!(error.source_line, "@", "newline {newline:?}");
        }

        let tokens = kinds("// comment\rint value;");
        assert_eq!(tokens[0], TokenKind::Keyword(Keyword::Int));
    }
}
