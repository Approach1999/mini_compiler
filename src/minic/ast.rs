pub mod expr;
pub mod function;
pub mod stmt;
mod tree;
pub mod ty;

pub use expr::*;
pub use function::*;
pub use stmt::*;
pub use ty::*;

use crate::{arena::Arena, interner::NameId, source::Span};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub functions: Vec<FunctionId>,
}

pub struct Ast {
    root: Program,
    functions: Arena<Function>,
    blocks: Arena<Block>,
    statements: Arena<Stmt>,
    expressions: Arena<Expr>,
}

impl Ast {
    pub fn new() -> Self {
        Self {
            root: Program {
                functions: Vec::new(),
            },
            functions: Arena::new(),
            blocks: Arena::new(),
            statements: Arena::new(),
            expressions: Arena::new(),
        }
    }

    // Allocation

    pub fn alloc_expr(&mut self, expr: Expr) -> ExprId {
        self.expressions.alloc(expr)
    }

    pub fn alloc_stmt(&mut self, stmt: Stmt) -> StmtId {
        self.statements.alloc(stmt)
    }

    pub fn alloc_block(&mut self, block: Block) -> BlockId {
        self.blocks.alloc(block)
    }

    pub fn alloc_function(&mut self, function: Function) -> FunctionId {
        self.functions.alloc(function)
    }

    // Access

    pub fn expr(&self, id: ExprId) -> &Expr {
        &self.expressions[id]
    }

    pub fn stmt(&self, id: StmtId) -> &Stmt {
        &self.statements[id]
    }

    pub fn block(&self, id: BlockId) -> &Block {
        &self.blocks[id]
    }

    pub fn function(&self, id: FunctionId) -> &Function {
        &self.functions[id]
    }

    pub fn program(&self) -> &Program {
        &self.root
    }

    pub fn add_top_level_function(&mut self, id: FunctionId) {
        assert!(
            self.functions.get(id).is_some(),
            "invalid top-level function ID: {id:?}"
        );

        self.root.functions.push(id);
    }
}

impl Default for Ast {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ident {
    pub name: NameId,
    pub span: Span,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interner::StringInterner;
    use crate::source::Span;

    #[test]
    fn test_ast_new() {
        let ast = Ast::new();

        assert!(ast.program().functions.is_empty());
        assert!(ast.functions.is_empty());
        assert!(ast.blocks.is_empty());
        assert!(ast.statements.is_empty());
        assert!(ast.expressions.is_empty());
    }

    #[test]
    fn test_ast_default() {
        let ast = Ast::default();

        assert!(ast.program().functions.is_empty());
    }

    #[test]
    fn test_ast_binary_expression() {
        // 2 + 3
        let mut ast = Ast::new();

        let lhs = ast.alloc_expr(Expr {
            kind: ExprKind::Literal(LiteralKind::Integer),
            span: Span { start: 0, end: 1 },
        });

        let rhs = ast.alloc_expr(Expr {
            kind: ExprKind::Literal(LiteralKind::Integer),
            span: Span { start: 4, end: 5 },
        });

        let root = ast.alloc_expr(Expr {
            kind: ExprKind::Binary {
                op: BinaryOp::Add,
                lhs,
                rhs,
            },
            span: Span { start: 0, end: 5 },
        });

        assert_eq!(
            ast.expr(root).kind,
            ExprKind::Binary {
                op: BinaryOp::Add,
                lhs,
                rhs,
            }
        );
    }

    #[test]
    fn test_ast_complete_program() {
        let source = "int main() { return 0; }";

        let mut ast = Ast::new();
        let mut names = StringInterner::new();

        let name = names.intern("main");

        let expr = ast.alloc_expr(Expr {
            kind: ExprKind::Literal(LiteralKind::Integer),
            span: Span { start: 20, end: 21 },
        });

        let stmt = ast.alloc_stmt(Stmt {
            kind: StmtKind::Return(Some(expr)),
            span: Span { start: 13, end: 22 },
        });

        let block = ast.alloc_block(Block {
            statements: vec![stmt],
            span: Span { start: 11, end: 24 },
        });

        let function = ast.alloc_function(Function {
            return_type: TypeSyntax {
                kind: TypeKind::Int,
                span: Span { start: 0, end: 3 },
            },
            ident: Ident {
                name,
                span: Span { start: 4, end: 8 },
            },
            params: Vec::new(),
            body: block,
            span: Span {
                start: 0,
                end: source.len(),
            },
        });

        // Allocation does not modify the program root.
        assert!(ast.program().functions.is_empty());

        ast.add_top_level_function(function);

        assert_eq!(ast.program().functions, vec![function]);

        let function = ast.function(ast.program().functions[0]);

        assert_eq!(names.resolve(function.ident.name), "main");

        let block = ast.block(function.body);
        let stmt = ast.stmt(block.statements[0]);

        match stmt.kind {
            StmtKind::Return(Some(id)) => {
                let expr = ast.expr(id);

                assert_eq!(expr.kind, ExprKind::Literal(LiteralKind::Integer));

                assert_eq!(&source[expr.span.start..expr.span.end], "0");
            }
            _ => panic!("expected return statement"),
        }
    }
}
