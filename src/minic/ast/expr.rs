use crate::arena::Id;
use crate::interner::NameId;
use crate::minic::ast::ty::{BinaryOp, UnaryOp};
use crate::source::Span;

pub type ExprId = Id<Expr>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LiteralKind {
    Integer,
    Float,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExprKind {
    Literal(LiteralKind),

    Identifier(NameId),

    Unary {
        op: UnaryOp,
        operand: ExprId,
    },

    Binary {
        op: BinaryOp,
        lhs: ExprId,
        rhs: ExprId,
    },

    Assign {
        target: ExprId,
        value: ExprId,
    },

    Call {
        callee: ExprId,
        args: Vec<ExprId>,
    },

    Error,
}
