use super::{Ast, BlockId, ExprId, ExprKind, Function, StmtId, StmtKind, TypeKind};
use crate::interner::StringInterner;
use std::fmt::{Display, Write};

impl Ast {
    /// 从程序根节点遍历可达的 AST，包括错误恢复时留下的占位节点。
    /// source 和 names 应来自同一次解析。
    pub fn format_tree(&self, source: &str, names: &StringInterner) -> String {
        let mut tree = TreePrinter {
            ast: self,
            source,
            names,
            prefix: String::new(),
            out: String::from("Program\n"),
        };
        let functions = &self.program().functions;
        for (i, &id) in functions.iter().enumerate() {
            tree.function(self.function(id), i + 1 == functions.len());
        }
        tree.out
    }
}

struct TreePrinter<'a> {
    ast: &'a Ast,
    source: &'a str,
    names: &'a StringInterner,
    prefix: String,
    out: String,
}

impl TreePrinter<'_> {
    fn line(&mut self, last: bool, label: impl Display) {
        let branch = if last { "└── " } else { "├── " };
        writeln!(self.out, "{}{branch}{label}", self.prefix).unwrap();
    }

    fn node(&mut self, last: bool, label: impl Display, children: impl FnOnce(&mut Self)) {
        self.line(last, label);
        let len = self.prefix.len();
        self.prefix.push_str(if last { "    " } else { "│   " });
        children(self);
        self.prefix.truncate(len);
    }

    fn function(&mut self, function: &Function, last: bool) {
        let name = self.names.resolve(function.ident.name);
        let ty = type_name(function.return_type.kind);
        self.node(last, format_args!("Function: {name} -> {ty}"), |tree| {
            for param in &function.params {
                let name = tree.names.resolve(param.ident.name);
                let ty = type_name(param.ty.kind);
                tree.line(false, format_args!("Param: {ty} {name}"));
            }
            tree.block(function.body, true);
        });
    }

    fn block(&mut self, id: BlockId, last: bool) {
        let statements = &self.ast.block(id).statements;
        self.node(last, "Block", |tree| {
            for (i, &stmt) in statements.iter().enumerate() {
                tree.stmt(stmt, i + 1 == statements.len());
            }
        });
    }

    fn stmt(&mut self, id: StmtId, last: bool) {
        match &self.ast.stmt(id).kind {
            StmtKind::VarDecl { ty, declarators } => {
                self.node(
                    last,
                    format_args!("VarDecl: {}", type_name(ty.kind)),
                    |tree| {
                        for (i, decl) in declarators.iter().enumerate() {
                            let name = tree.names.resolve(decl.ident.name);
                            tree.node(
                                i + 1 == declarators.len(),
                                format_args!("Variable: {name}"),
                                |tree| {
                                    if let Some(init) = decl.initializer {
                                        tree.expr(init, true);
                                    }
                                },
                            );
                        }
                    },
                );
            }
            StmtKind::Expr(expr) => self.node(last, "ExprStmt", |tree| tree.expr(*expr, true)),
            StmtKind::If {
                branches,
                else_branch,
            } => {
                self.node(last, "If", |tree| {
                    for (i, branch) in branches.iter().enumerate() {
                        let label = if i == 0 { "Branch" } else { "Else If" };
                        let final_branch = i + 1 == branches.len() && else_branch.is_none();
                        tree.node(final_branch, label, |tree| {
                            tree.expr(branch.condition, false);
                            tree.block(branch.body, true);
                        });
                    }
                    if let Some(block) = else_branch {
                        tree.node(true, "Else", |tree| tree.block(*block, true));
                    }
                });
            }
            StmtKind::While { condition, body } => self.node(last, "While", |tree| {
                tree.expr(*condition, false);
                tree.block(*body, true);
            }),
            StmtKind::Return(value) => self.node(last, "Return", |tree| {
                if let Some(expr) = value {
                    tree.expr(*expr, true);
                }
            }),
            StmtKind::Block(block) => self.block(*block, last),
            StmtKind::Empty => self.line(last, "Empty"),
            StmtKind::Error => self.line(last, "Error: invalid statement"),
        }
    }

    fn expr(&mut self, id: ExprId, last: bool) {
        let expr = self.ast.expr(id);
        let span = expr.span;
        match &expr.kind {
            ExprKind::Literal(kind) => {
                let text = &self.source[span.start..span.end];
                self.line(last, format_args!("{kind:?}: {text}"));
            }
            ExprKind::Identifier(name) => {
                self.line(
                    last,
                    format_args!("Identifier: {}", self.names.resolve(*name)),
                );
            }
            ExprKind::Unary { op, operand } => {
                self.node(last, format_args!("Unary: {op:?}"), |tree| {
                    tree.expr(*operand, true)
                });
            }
            ExprKind::Binary { op, lhs, rhs } => {
                self.node(last, format_args!("Binary: {op:?}"), |tree| {
                    tree.expr(*lhs, false);
                    tree.expr(*rhs, true);
                });
            }
            ExprKind::Assign { target, value } => self.node(last, "Assign", |tree| {
                tree.expr(*target, false);
                tree.expr(*value, true);
            }),
            ExprKind::Call { callee, args } => self.node(last, "Call", |tree| {
                tree.expr(*callee, args.is_empty());
                for (i, &arg) in args.iter().enumerate() {
                    tree.expr(arg, i + 1 == args.len());
                }
            }),
            ExprKind::Error if span.is_empty() => self.line(last, "Error: missing expression"),
            ExprKind::Error => {
                let text = &self.source[span.start..span.end];
                self.line(last, format_args!("Error: invalid expression {text:?}"));
            }
        }
    }
}

fn type_name(ty: TypeKind) -> &'static str {
    match ty {
        TypeKind::Int => "int",
        TypeKind::Void => "void",
    }
}
