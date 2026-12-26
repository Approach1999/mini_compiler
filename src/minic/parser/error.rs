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
    /// 对应分析表中可选的多个终结符，None 表示输入结束。
    UnexpectedOneOf {
        expected: Vec<Option<TokenKind>>,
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
