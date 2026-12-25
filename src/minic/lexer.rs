use crate::lexer::rule::LexerRule;
use crate::lexer::token::Token;
use crate::lexer::token::TokenKind;
use crate::lexer::{Lexer, LexerBuildError, LexerError, LexerRunner};
use crate::regex::parser::ParseError;
use crate::source::Span;

pub struct MiniCLexer {
    inner: Lexer,
}

pub struct MiniCLexerRunner<'a> {
    inner: LexerRunner<'a>,
    source: &'a str,
}

#[derive(Debug)]
pub enum MiniCLexerBuildError {
    Parse(ParseError),
    Build(LexerBuildError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MiniCLexerError {
    Lexical(LexerError),
    InvalidNumber { span: Span },
    UnterminatedBlockComment { span: Span },
}

impl MiniCLexerError {
    pub fn span(&self) -> Span {
        match self {
            Self::InvalidNumber { span } | Self::UnterminatedBlockComment { span } => *span,

            Self::Lexical(error) => error.span(),
        }
    }
}

fn lexer_rules() -> Result<Vec<LexerRule>, ParseError> {
    use TokenKind::*;

    let specs = [
        // Identifiers and literals
        (Identifier, r"[a-zA-Z_][a-zA-Z0-9_]*", false),
        (Integer, r"[0-9]+", false),
        (Float, r"[0-9]+\.[0-9]+", false),
        (Float, r"[0-9]+(\.[0-9]+)?[eE][+\-]?[0-9]+", false),
        // 同长度时优先选前面的合法规则，非法数字则整体报错。
        (
            InvalidNumber,
            r"([0-9]+(\.[0-9]*)?|\.[0-9]+)([eE][+\-]?)?[a-zA-Z0-9_.]*",
            false,
        ),
        // Arithmetic operators
        (Plus, r"\+", false),
        (Minus, "-", false),
        (Star, r"\*", false),
        (Slash, "/", false),
        (Percent, "%", false),
        // Comparison operators
        (Equal, "==", false),
        (NotEqual, "!=", false),
        (Less, "<", false),
        (LessEqual, "<=", false),
        (Greater, ">", false),
        (GreaterEqual, ">=", false),
        // Logical operators
        (And, "&&", false),
        (Or, r"\|\|", false),
        (Not, "!", false),
        // Assignment operator
        (Assign, "=", false),
        // Delimiters
        (LeftBrace, "{", false),
        (RightBrace, "}", false),
        (LeftParen, r"\(", false),
        (RightParen, r"\)", false),
        (LeftBracket, r"\[", false),
        (RightBracket, r"\]", false),
        (Semicolon, ";", false),
        (Comma, ",", false),
        // Trivia
        (Whitespace, r"[ \t\r\n]+", true),
        // Comment annotation
        (LineCommentStart, "//", false),
        (BlockCommentStart, r"/\*", false),
    ];

    specs
        .into_iter()
        .map(|(kind, pattern, skip)| LexerRule::new(kind, pattern, skip))
        .collect()
}

impl MiniCLexer {
    pub fn new() -> Result<Self, MiniCLexerBuildError> {
        let rules = lexer_rules().map_err(MiniCLexerBuildError::Parse)?;

        let inner = Lexer::new(&rules).map_err(MiniCLexerBuildError::Build)?;

        Ok(Self { inner })
    }

    pub fn runner<'a>(&'a self, source: &'a str) -> MiniCLexerRunner<'a> {
        MiniCLexerRunner {
            inner: self.inner.runner(source),
            source,
        }
    }
}

impl MiniCLexerRunner<'_> {
    fn skip_line_comment(&mut self) {
        let start = self.inner.cursor();
        let remaining = &self.source[start..];

        let end = match remaining.find('\n') {
            Some(offset) => start + offset,
            None => self.source.len(),
        };

        self.inner
            .advance_to(end)
            .expect("invalid line comment boundary");
    }

    fn skip_block_comment(&mut self, start: usize) -> Result<(), MiniCLexerError> {
        let cursor = self.inner.cursor();
        let remaining = &self.source[cursor..];

        match remaining.find("*/") {
            Some(offset) => {
                let end = cursor + offset + "*/".len();

                self.inner
                    .advance_to(end)
                    .expect("invalid block comment boundary");

                Ok(())
            }

            None => {
                let end = self.source.len();
                let span = Span { start, end };

                self.inner
                    .advance_to(end)
                    .expect("invalid block comment boundary");

                Err(MiniCLexerError::UnterminatedBlockComment { span })
            }
        }
    }
}

impl Iterator for MiniCLexerRunner<'_> {
    type Item = Result<Token, MiniCLexerError>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let mut token = match self.inner.next()? {
                Ok(token) => token,
                Err(error) => {
                    return Some(Err(MiniCLexerError::Lexical(error)));
                }
            };

            match token.kind {
                TokenKind::Identifier => {
                    let lexeme = &self.source[token.span.start..token.span.end];

                    token.kind = classify_identifier(lexeme);
                }

                TokenKind::InvalidNumber => {
                    return Some(Err(MiniCLexerError::InvalidNumber { span: token.span }));
                }

                TokenKind::LineCommentStart => {
                    self.skip_line_comment();
                    continue;
                }

                TokenKind::BlockCommentStart => {
                    if let Err(error) = self.skip_block_comment(token.span.start) {
                        return Some(Err(error));
                    }

                    continue;
                }

                _ => {}
            }

            return Some(Ok(token));
        }
    }
}

impl std::iter::FusedIterator for MiniCLexerRunner<'_> {}

fn classify_identifier(lexeme: &str) -> TokenKind {
    use TokenKind::*;

    match lexeme {
        "int" => KeywordInt,
        "void" => KeywordVoid,
        "if" => KeywordIf,
        "else" => KeywordElse,
        "while" => KeywordWhile,
        "return" => KeywordReturn,
        _ => Identifier,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;

    #[test]
    fn test_minic_lexer_build() {
        let rules = lexer_rules().unwrap();

        assert_eq!(rules.len(), 31);

        assert!(Lexer::new(&rules).is_ok());
    }

    fn tokenize(source: &str) -> Vec<TokenKind> {
        let lexer = MiniCLexer::new().unwrap();

        lexer
            .runner(source)
            .map(|result| result.unwrap().kind)
            .collect()
    }

    #[test]
    fn test_keywords() {
        use TokenKind::*;

        assert_eq!(
            tokenize("int void if else while return"),
            vec![
                KeywordInt,
                KeywordVoid,
                KeywordIf,
                KeywordElse,
                KeywordWhile,
                KeywordReturn,
            ]
        );
    }

    #[test]
    fn test_keyword_boundaries() {
        use TokenKind::*;

        assert_eq!(
            tokenize("int integer int1 _int Int return_value"),
            vec![
                KeywordInt, Identifier, Identifier, Identifier, Identifier, Identifier,
            ]
        );
    }

    #[test]
    fn test_arithmetic_operators() {
        use TokenKind::*;

        assert_eq!(
            tokenize("+ - * / %"),
            vec![Plus, Minus, Star, Slash, Percent]
        );
    }

    #[test]
    fn test_comparison_and_logical_operators() {
        use TokenKind::*;

        assert_eq!(
            tokenize("= == != < <= > >= && || !"),
            vec![
                Assign,
                Equal,
                NotEqual,
                Less,
                LessEqual,
                Greater,
                GreaterEqual,
                And,
                Or,
                Not,
            ]
        );
    }

    #[test]
    fn test_delimiters() {
        use TokenKind::*;

        assert_eq!(
            tokenize("{}()[];,"),
            vec![
                LeftBrace,
                RightBrace,
                LeftParen,
                RightParen,
                LeftBracket,
                RightBracket,
                Semicolon,
                Comma,
            ]
        );
    }

    #[test]
    fn test_negative_integer() {
        use TokenKind::*;

        assert_eq!(
            tokenize("-123 a-456 a*-789"),
            vec![
                Minus, Integer, Identifier, Minus, Integer, Identifier, Star, Minus, Integer,
            ]
        );
    }

    #[test]
    fn test_float_literals() {
        let lexer = MiniCLexer::new().unwrap();

        for source in ["0.0", "12.34", "1e3", "2E+10", "3e-2", "6.02E23", "1.2e-03"] {
            let mut runner = lexer.runner(source);
            let token = runner.next().unwrap().unwrap();
            assert_eq!(token.kind, TokenKind::Float, "{source}");
            assert_eq!(&source[token.span.start..token.span.end], source);
            assert_eq!(runner.next(), None);
        }
    }

    #[test]
    fn test_float_operator_boundaries() {
        use TokenKind::*;

        assert_eq!(
            tokenize("-1.5e-2+3E+4-5*e10"),
            vec![Minus, Float, Plus, Float, Minus, Integer, Star, Identifier]
        );
    }

    #[test]
    fn test_invalid_number() {
        let lexer = MiniCLexer::new().unwrap();

        for source in [
            "123abc",
            "123f",
            "12_34",
            "0xff",
            "123abc456",
            ".5",
            "1.",
            "1.e2",
            "1.2.3",
            "1e",
            "1E+",
            "1.2e-",
            "1e2.3",
            "1e2e3",
            "1.2f",
            "3E-2abc",
        ] {
            let mut runner = lexer.runner(source);

            assert_eq!(
                runner.next(),
                Some(Err(MiniCLexerError::InvalidNumber {
                    span: Span {
                        start: 0,
                        end: source.len(),
                    },
                }))
            );

            assert_eq!(runner.next(), None);
        }
    }

    #[test]
    fn test_incomplete_exponent_recovery() {
        let lexer = MiniCLexer::new().unwrap();
        let mut runner = lexer.runner("1.2e-;42");

        assert_eq!(
            runner.next(),
            Some(Err(MiniCLexerError::InvalidNumber {
                span: Span { start: 0, end: 5 },
            }))
        );
        assert_eq!(runner.next().unwrap().unwrap().kind, TokenKind::Semicolon);
        assert_eq!(runner.next().unwrap().unwrap().kind, TokenKind::Integer);
        assert_eq!(runner.next(), None);
    }

    #[test]
    fn test_invalid_number_recovery() {
        let lexer = MiniCLexer::new().unwrap();
        let mut runner = lexer.runner("123abc + 456");

        assert_eq!(
            runner.next(),
            Some(Err(MiniCLexerError::InvalidNumber {
                span: Span { start: 0, end: 6 },
            }))
        );

        assert_eq!(runner.next().unwrap().unwrap().kind, TokenKind::Plus);

        let integer = runner.next().unwrap().unwrap();

        assert_eq!(integer.kind, TokenKind::Integer);
        assert_eq!(integer.span, Span { start: 9, end: 12 });

        assert_eq!(runner.next(), None);
    }

    #[test]
    fn test_underlying_error_recovery() {
        let lexer = MiniCLexer::new().unwrap();
        let mut runner = lexer.runner("int @x");

        assert_eq!(runner.next().unwrap().unwrap().kind, TokenKind::KeywordInt);

        assert_eq!(
            runner.next(),
            Some(Err(MiniCLexerError::Lexical(LexerError::UnexpectedChar {
                ch: '@',
                span: Span { start: 4, end: 5 },
            })))
        );

        assert_eq!(runner.next().unwrap().unwrap().kind, TokenKind::Identifier);

        assert_eq!(runner.next(), None);
    }

    #[test]
    fn test_minic_fused_iterator() {
        fn assert_fused<I: std::iter::FusedIterator>(_: &I) {}

        let lexer = MiniCLexer::new().unwrap();
        let mut runner = lexer.runner(" \t\r\n ");

        assert_fused(&runner);

        for _ in 0..5 {
            assert_eq!(runner.next(), None);
        }
    }

    // ==========================================
    // Comment scanning
    // ==========================================

    #[test]
    fn test_line_comment() {
        use TokenKind::*;

        assert_eq!(
            tokenize("int // hello\nx;"),
            vec![KeywordInt, Identifier, Semicolon]
        );
    }

    #[test]
    fn test_line_comment_at_eof() {
        assert_eq!(tokenize("int // hello"), vec![TokenKind::KeywordInt]);

        assert!(tokenize("// hello").is_empty());
        assert!(tokenize("//").is_empty());
    }

    #[test]
    fn test_empty_line_comment() {
        assert_eq!(tokenize("//\nint"), vec![TokenKind::KeywordInt]);
    }

    #[test]
    fn test_block_comment() {
        use TokenKind::*;

        assert_eq!(
            tokenize("int /* hello */ x;"),
            vec![KeywordInt, Identifier, Semicolon]
        );
    }

    #[test]
    fn test_multiline_block_comment() {
        use TokenKind::*;

        assert_eq!(
            tokenize("int /* first\nsecond\nthird */ x;"),
            vec![KeywordInt, Identifier, Semicolon]
        );
    }

    #[test]
    fn test_empty_block_comment() {
        assert_eq!(tokenize("/**/int/**/"), vec![TokenKind::KeywordInt]);

        assert!(tokenize("/**/").is_empty());
    }

    #[test]
    fn test_consecutive_comments() {
        assert_eq!(
            tokenize("/**/ /* hello */ // world\n/**/int"),
            vec![TokenKind::KeywordInt]
        );
    }

    #[test]
    fn test_comment_markers_inside_comments() {
        use TokenKind::*;

        assert_eq!(tokenize("/* // hello */ int"), vec![KeywordInt]);

        assert_eq!(tokenize("// /* hello */\nint"), vec![KeywordInt]);
    }

    #[test]
    fn test_block_comment_first_terminator() {
        use TokenKind::*;

        // Block comments are not nested.
        assert_eq!(tokenize("/* outer /* inner */ int"), vec![KeywordInt]);

        assert_eq!(tokenize("/****/int"), vec![KeywordInt]);
    }

    #[test]
    fn test_slash_disambiguation() {
        use TokenKind::*;

        assert_eq!(
            tokenize("a/b/* comment *//c"),
            vec![Identifier, Slash, Identifier, Slash, Identifier,]
        );
    }

    #[test]
    fn test_unicode_comment_spans() {
        let lexer = MiniCLexer::new().unwrap();
        let source = "/*你好*/int";

        let tokens: Vec<Token> = lexer.runner(source).collect::<Result<_, _>>().unwrap();

        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].kind, TokenKind::KeywordInt);
        assert_eq!(tokens[0].span, Span { start: 10, end: 13 });

        assert_eq!(&source[tokens[0].span.start..tokens[0].span.end], "int");
    }

    #[test]
    fn test_invalid_characters_inside_comments() {
        assert_eq!(
            tokenize("/* @#$你好 123abc */ int"),
            vec![TokenKind::KeywordInt]
        );

        assert_eq!(
            tokenize("// @#$你好 123abc\nint"),
            vec![TokenKind::KeywordInt]
        );
    }

    #[test]
    fn test_unterminated_block_comment() {
        let lexer = MiniCLexer::new().unwrap();

        for source in ["/*", "/*/", "/* hello", "/*你好"] {
            let mut runner = lexer.runner(source);

            assert_eq!(
                runner.next(),
                Some(Err(MiniCLexerError::UnterminatedBlockComment {
                    span: Span {
                        start: 0,
                        end: source.len(),
                    },
                }))
            );

            // The invalid comment is consumed exactly once.
            assert_eq!(runner.next(), None);
            assert_eq!(runner.next(), None);
        }
    }

    #[test]
    fn test_unterminated_comment_nonzero_offset() {
        let lexer = MiniCLexer::new().unwrap();
        let source = "int /* hello 123 return";
        let mut runner = lexer.runner(source);

        assert_eq!(runner.next().unwrap().unwrap().kind, TokenKind::KeywordInt);

        assert_eq!(
            runner.next(),
            Some(Err(MiniCLexerError::UnterminatedBlockComment {
                span: Span {
                    start: 4,
                    end: source.len(),
                },
            }))
        );

        assert_eq!(runner.next(), None);
    }

    #[test]
    fn test_comment_does_not_join_tokens() {
        use TokenKind::*;

        assert_eq!(
            tokenize("in/**/t 123/**/456"),
            vec![Identifier, Identifier, Integer, Integer,]
        );
    }

    #[test]
    fn test_many_consecutive_comments() {
        let lexer = MiniCLexer::new().unwrap();

        let mut source = "/**/".repeat(10_000);
        source.push_str("int");

        let mut runner = lexer.runner(&source);

        let token = runner.next().unwrap().unwrap();

        assert_eq!(token.kind, TokenKind::KeywordInt);
        assert_eq!(
            token.span,
            Span {
                start: 40_000,
                end: 40_003,
            }
        );

        assert_eq!(runner.next(), None);
    }
}
