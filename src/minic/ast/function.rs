use crate::arena::Id;
use crate::interner::NameId;
use crate::minic::ast::stmt::BlockId;
use crate::minic::ast::ty::TypeSyntax;
use crate::source::Span;

pub type FunctionId = Id<Function>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parameter {
    pub ty: TypeSyntax,
    pub name: NameId,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    pub return_type: TypeSyntax,
    pub name: NameId,
    pub params: Vec<Parameter>,
    pub body: BlockId,
    pub span: Span,
}
