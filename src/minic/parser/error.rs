use crate::{lexer::token::TokenKind, source::Span};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expected {
    Token(TokenKind),
    Statement,
    Expression,
    Type,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseErrorKind {
    UnexpectedToken {
        expected: Expected,
        found: Option<TokenKind>,
    },

    MissingToken {
        expected: TokenKind,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub kind: ParseErrorKind,
    pub span: Span,
}
