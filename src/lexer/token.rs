use crate::source::Span;

macro_rules! define_token_kinds {
    ($($kind:ident),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum TokenKind {
            $($kind,)+
        }

        impl TokenKind {
            pub const ALL: &'static [Self] = &[
                $(Self::$kind,)+
            ];

            pub const COUNT: usize = Self::ALL.len();

            pub const fn index(self) -> usize {
                self as usize
            }

            pub const fn from_index(index: usize) -> Option<Self> {
                if index < Self::COUNT {
                    Some(Self::ALL[index])
                } else {
                    None
                }
            }
        }
    };
}

define_token_kinds! {
    // Keywords
    KeywordInt,
    KeywordVoid,
    KeywordIf,
    KeywordElse,
    KeywordWhile,
    KeywordReturn,

    // Identifiers and literals
    Identifier,
    Integer,
    Float,
    InvalidNumber,

    // Arithmetic operators
    Plus,
    Minus,
    Star,
    Slash,
    Percent,

    // Comparison operators
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,

    // Logical operators
    And,
    Or,
    Not,

    // Assignment operator
    Assign,

    // Delimiters
    LeftBrace,
    RightBrace,
    LeftParen,
    RightParen,
    LeftBracket,
    RightBracket,
    Semicolon,
    Comma,

    // Trivia
    Whitespace,

    // Comment annotation
    LineCommentStart,
    BlockCommentStart,

    // 占位Token，避免解析时出现级联错误
    Error,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    pub fn synthetic(kind: TokenKind, position: usize) -> Self {
        Self {
            kind,
            span: Span::empty(position),
        }
    }

    pub const fn is_synthetic(&self) -> bool {
        self.span.is_empty()
    }
}
