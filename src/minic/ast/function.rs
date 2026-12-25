use crate::arena::Id;
use crate::interner::NameId;
use crate::minic::ast::Ident;
use crate::minic::ast::stmt::BlockId;
use crate::minic::ast::ty::TypeSyntax;
use crate::source::Span;

pub type FunctionId = Id<Function>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parameter {
    pub ty: TypeSyntax,
    pub ident: Ident,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    pub return_type: TypeSyntax,
    pub ident: Ident,
    pub params: Vec<Parameter>,
    pub body: BlockId,
    pub span: Span,
}
