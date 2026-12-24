use std::ops::Bound;

use crate::{
    lexer::token::TokenKind,
    minic::{
        ast::{BinaryOp, UnaryOp},
        parser::TokenSet,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub(super) enum Precedence {
    Assignment = 1,
    LogicalOr,
    LogicalAnd,
    Equality,
    Comparison,
    Additive,
    Multiplicative,
    Prefix,
    Postfix,
}

impl Precedence {
    const fn power(self) -> u8 {
        self as u8
    }

    pub(super) fn satisfies(self, bound: Bound<Self>) -> bool {
        match bound {
            Bound::Included(min) => self >= min,
            Bound::Excluded(min) => self > min,
            Bound::Unbounded => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Associativity {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InfixKind {
    Binary(BinaryOp),
    Assign,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct InfixOp {
    pub(super) kind: InfixKind,
    precedence: Precedence,
    associativity: Associativity,
}

impl InfixOp {
    pub(super) const fn binding_power(self) -> (Precedence, Bound<Precedence>) {
        let p = self.precedence;

        let right = match self.associativity {
            Associativity::Left => Bound::Excluded(p),
            Associativity::Right => Bound::Included(p),
        };

        (p, right)
    }
    const fn left(kind: InfixKind, precedence: Precedence) -> Self {
        Self {
            kind,
            precedence,
            associativity: Associativity::Left,
        }
    }

    const fn right(kind: InfixKind, precedence: Precedence) -> Self {
        Self {
            kind,
            precedence,
            associativity: Associativity::Right,
        }
    }

    pub(super) const fn from_token(kind: TokenKind) -> Option<Self> {
        use InfixKind::Binary;
        use Precedence as P;
        use TokenKind::*;

        let op = match kind {
            Assign => Self::right(InfixKind::Assign, P::Assignment),

            Or => Self::left(Binary(BinaryOp::Or), P::LogicalOr),

            And => Self::left(Binary(BinaryOp::And), P::LogicalAnd),

            Equal => Self::left(Binary(BinaryOp::Eq), P::Equality),
            NotEqual => Self::left(Binary(BinaryOp::Ne), P::Equality),

            Less => Self::left(Binary(BinaryOp::Lt), P::Comparison),
            LessEqual => Self::left(Binary(BinaryOp::Le), P::Comparison),
            Greater => Self::left(Binary(BinaryOp::Gt), P::Comparison),
            GreaterEqual => Self::left(Binary(BinaryOp::Ge), P::Comparison),

            Plus => Self::left(Binary(BinaryOp::Add), P::Additive),
            Minus => Self::left(Binary(BinaryOp::Sub), P::Additive),

            Star => Self::left(Binary(BinaryOp::Mul), P::Multiplicative),
            Slash => Self::left(Binary(BinaryOp::Div), P::Multiplicative),
            Percent => Self::left(Binary(BinaryOp::Rem), P::Multiplicative),

            _ => return None,
        };

        Some(op)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PrefixOp {
    pub(super) kind: UnaryOp,
    precedence: Precedence,
}

impl PrefixOp {
    pub(super) const START: TokenSet = {
        let mut set = TokenSet::empty();
        let mut i = 0;

        while i < TokenKind::COUNT {
            let kind = TokenKind::ALL[i];

            if Self::from_token(kind).is_some() {
                set = set.with(kind);
            }

            i += 1;
        }

        set
    };
    pub(super) const fn from_token(kind: TokenKind) -> Option<Self> {
        use TokenKind::*;

        let kind = match kind {
            Plus => UnaryOp::Pos,
            Minus => UnaryOp::Neg,
            Not => UnaryOp::Not,

            _ => return None,
        };

        Some(Self {
            kind,
            precedence: Precedence::Prefix,
        })
    }
    pub(super) const fn right_binding_power(self) -> Bound<Precedence> {
        Bound::Included(self.precedence)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PostfixKind {
    Call,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PostfixOp {
    pub(super) kind: PostfixKind,
    precedence: Precedence,
}

impl PostfixOp {
    pub(super) const fn from_token(kind: TokenKind) -> Option<Self> {
        let kind = match kind {
            TokenKind::LeftParen => PostfixKind::Call,

            _ => return None,
        };

        Some(Self {
            kind,
            precedence: Precedence::Postfix,
        })
    }

    pub(super) const fn left_binding_power(self) -> Precedence {
        self.precedence
    }
}
