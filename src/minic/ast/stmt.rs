use crate::arena::Id;
use crate::interner::NameId;
use crate::minic::ast::Ident;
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
pub struct VarDeclarator {
    pub ident: Ident,
    pub initializer: Option<ExprId>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfBranch {
    pub condition: ExprId,
    pub body: BlockId,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StmtKind {
    VarDecl {
        ty: TypeSyntax,
        declarators: Vec<VarDeclarator>,
    },

    Expr(ExprId),

    If {
        branches: Vec<IfBranch>,
        else_branch: Option<BlockId>,
    },

    While {
        condition: ExprId,
        body: BlockId,
    },

    Return(Option<ExprId>),

    Block(BlockId),

    Empty,

    Error,
}
