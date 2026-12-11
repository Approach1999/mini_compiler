use crate::arena::Id;
use crate::interner::NameId;
use crate::minic::ast::expr::{Expr, ExprId};
use crate::minic::ast::ty::TypeSyntax;
use crate::source::Span;

pub type StmtId = Id<Stmt>;
pub type BlockId = Id<Block>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub statements: Vec<StmtId>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StmtKind {
    VarDecl {
        ty: TypeSyntax,
        name: NameId,
        initializer: Option<ExprId>,
    },

    Expr(ExprId),

    If {
        condition: ExprId,
        then_branch: StmtId,
        else_branch: Option<StmtId>,
    },

    While {
        condition: ExprId,
        body: StmtId,
    },

    Return(Option<ExprId>),

    Block(BlockId),

    Empty,
}
