use super::{FunctionIr, LabelId, Operand, Quad, TempId};
use crate::{
    minic::ast::{Ast, BinaryOp, BlockId, ExprId, ExprKind, IfBranch, StmtKind, TypeKind, UnaryOp},
    source::Span,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LowerErrorKind {
    InvalidAst,
    InvalidAssignmentTarget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LowerError {
    pub kind: LowerErrorKind,
    pub span: Span,
}

/// 输入应为无前端错误的完整程序。遇到不支持的节点时不返回部分结果。
pub fn lower_program(ast: &Ast) -> Result<Vec<FunctionIr>, LowerError> {
    let mut functions = Vec::new();
    for &id in &ast.program().functions {
        let function = ast.function(id);
        let mut builder = Builder::default();
        builder.lower_block(ast, function.body)?;
        if function.return_type.kind == TypeKind::Void && builder.falls_through() {
            builder.quads.push(Quad::Return(None));
        }
        functions.push(FunctionIr {
            name: function.ident.name,
            params: function
                .params
                .iter()
                .map(|param| param.ident.name)
                .collect(),
            quads: builder.quads,
        });
    }
    Ok(functions)
}

#[derive(Default)]
struct Builder {
    quads: Vec<Quad>,
    temp_count: usize,
    label_count: usize,
}

impl Builder {
    fn new_temp(&mut self) -> TempId {
        self.temp_count += 1;
        TempId(self.temp_count)
    }

    fn new_label(&mut self) -> LabelId {
        self.label_count += 1;
        LabelId(self.label_count)
    }

    fn falls_through(&self) -> bool {
        !matches!(self.quads.last(), Some(Quad::Jump(_) | Quad::Return(_)))
    }

    fn lower_block(&mut self, ast: &Ast, block: BlockId) -> Result<(), LowerError> {
        for &id in &ast.block(block).statements {
            let stmt = ast.stmt(id);
            match &stmt.kind {
                StmtKind::Empty => {}
                StmtKind::Block(inner) => self.lower_block(ast, *inner)?,
                StmtKind::VarDecl { declarators, .. } => {
                    for decl in declarators {
                        if let Some(expr) = decl.initializer {
                            let value = self.lower_expr(ast, expr)?;
                            self.quads.push(Quad::Assign {
                                value,
                                target: decl.ident.name,
                            });
                        }
                    }
                }
                StmtKind::Expr(expr) => {
                    if let ExprKind::Call { callee, ref args } = ast.expr(*expr).kind {
                        let callee = self.prepare_call(ast, callee, args)?;
                        self.quads.push(Quad::Call {
                            callee,
                            argc: args.len(),
                            result: None,
                        });
                    } else {
                        self.lower_expr(ast, *expr)?;
                    }
                }
                StmtKind::Return(expr) => {
                    let value = expr.map(|id| self.lower_expr(ast, id)).transpose()?;
                    self.quads.push(Quad::Return(value));
                }
                StmtKind::If {
                    branches,
                    else_branch,
                } => {
                    self.lower_if(ast, branches, *else_branch)?;
                }
                StmtKind::While { condition, body } => {
                    let head = self.new_label();
                    let exit = self.new_label();
                    self.quads.push(Quad::Label(head));
                    self.branch(ast, *condition, false, exit)?;
                    self.lower_block(ast, *body)?;
                    if self.falls_through() {
                        self.quads.push(Quad::Jump(head));
                    }
                    self.quads.push(Quad::Label(exit));
                }
                StmtKind::Error => {
                    return Err(LowerError {
                        kind: LowerErrorKind::InvalidAst,
                        span: stmt.span,
                    });
                }
            }
        }
        Ok(())
    }

    fn lower_if(
        &mut self,
        ast: &Ast,
        branches: &[IfBranch],
        otherwise: Option<BlockId>,
    ) -> Result<(), LowerError> {
        let end = self.new_label();
        for (i, branch) in branches.iter().enumerate() {
            let has_next = i + 1 < branches.len() || otherwise.is_some();
            let next = if has_next { self.new_label() } else { end };
            self.branch(ast, branch.condition, false, next)?;
            self.lower_block(ast, branch.body)?;
            if has_next {
                if self.falls_through() {
                    self.quads.push(Quad::Jump(end));
                }
                self.quads.push(Quad::Label(next));
            }
        }
        if let Some(block) = otherwise {
            self.lower_block(ast, block)?;
        }
        self.quads.push(Quad::Label(end));
        Ok(())
    }

    /// 条件成立或不成立时跳转，另一条路径顺序执行。条件位置无需物化布尔值。
    fn branch(
        &mut self,
        ast: &Ast,
        id: ExprId,
        when_true: bool,
        target: LabelId,
    ) -> Result<(), LowerError> {
        match ast.expr(id).kind {
            ExprKind::Unary {
                op: UnaryOp::Not,
                operand,
            } => {
                self.branch(ast, operand, !when_true, target)?;
            }
            ExprKind::Binary {
                op: op @ (BinaryOp::And | BinaryOp::Or),
                lhs,
                rhs,
            } => {
                // && 遇假、|| 遇真时，左操作数已经决定了结果。
                let short = op == BinaryOp::Or;
                if short == when_true {
                    self.branch(ast, lhs, short, target)?;
                    self.branch(ast, rhs, when_true, target)?;
                } else {
                    let skip = self.new_label();
                    self.branch(ast, lhs, short, skip)?;
                    self.branch(ast, rhs, when_true, target)?;
                    self.quads.push(Quad::Label(skip));
                }
            }
            _ => {
                let condition = self.lower_expr(ast, id)?;
                self.quads.push(Quad::Branch {
                    condition,
                    when_true,
                    target,
                });
            }
        }
        Ok(())
    }

    fn lower_bool(&mut self, ast: &Ast, id: ExprId) -> Result<Operand, LowerError> {
        let on_false = self.new_label();
        let end = self.new_label();
        self.branch(ast, id, false, on_false)?;
        let result = self.new_temp();
        self.quads.push(Quad::Copy {
            value: Operand::Bool(true),
            result,
        });
        self.quads.push(Quad::Jump(end));
        self.quads.push(Quad::Label(on_false));
        self.quads.push(Quad::Copy {
            value: Operand::Bool(false),
            result,
        });
        self.quads.push(Quad::Label(end));
        Ok(Operand::Temp(result))
    }

    fn prepare_call(
        &mut self,
        ast: &Ast,
        callee: ExprId,
        args: &[ExprId],
    ) -> Result<Operand, LowerError> {
        let callee = self.lower_expr(ast, callee)?;
        let callee = self.save_before(ast, callee, args);
        for &arg in args {
            let value = self.lower_expr(ast, arg)?;
            self.quads.push(Quad::Arg(value));
        }
        Ok(callee)
    }

    // 按从左到右的顺序求值，避免 x + (x = 2) 在加法处读到更新后的左值。
    fn save_before(&mut self, ast: &Ast, value: Operand, later: &[ExprId]) -> Operand {
        if let Operand::Name(name) = value {
            if later.iter().any(|&id| writes_name(ast, id, name)) {
                let result = self.new_temp();
                self.quads.push(Quad::Copy { value, result });
                return Operand::Temp(result);
            }
        }
        value
    }

    // 后序遍历，返回子表达式的结果位置，供父节点直接引用。
    fn lower_expr(&mut self, ast: &Ast, id: ExprId) -> Result<Operand, LowerError> {
        let expr = ast.expr(id);
        let error = |kind| LowerError {
            kind,
            span: expr.span,
        };
        match expr.kind {
            ExprKind::Identifier(name) => Ok(Operand::Name(name)),
            ExprKind::Literal(kind) => Ok(Operand::Literal(kind, expr.span)),
            ExprKind::Unary { op, operand } => {
                let operand = self.lower_expr(ast, operand)?;
                let result = self.new_temp();
                self.quads.push(Quad::Unary {
                    op,
                    operand,
                    result,
                });
                Ok(Operand::Temp(result))
            }
            ExprKind::Binary {
                op: BinaryOp::And | BinaryOp::Or,
                ..
            } => self.lower_bool(ast, id),
            ExprKind::Binary { op, lhs, rhs } => {
                let lhs = self.lower_expr(ast, lhs)?;
                let lhs = self.save_before(ast, lhs, &[rhs]);
                let rhs = self.lower_expr(ast, rhs)?;
                let result = self.new_temp();
                self.quads.push(Quad::Binary {
                    op,
                    lhs,
                    rhs,
                    result,
                });
                Ok(Operand::Temp(result))
            }
            ExprKind::Assign { target, value } => {
                let target = ast.expr(target);
                let ExprKind::Identifier(name) = target.kind else {
                    return Err(LowerError {
                        kind: LowerErrorKind::InvalidAssignmentTarget,
                        span: target.span,
                    });
                };
                let value = self.lower_expr(ast, value)?;
                self.quads.push(Quad::Assign {
                    value,
                    target: name,
                });
                Ok(Operand::Name(name))
            }
            ExprKind::Call { callee, ref args } => {
                let callee = self.prepare_call(ast, callee, args)?;
                let result = self.new_temp();
                self.quads.push(Quad::Call {
                    callee,
                    argc: args.len(),
                    result: Some(result),
                });
                Ok(Operand::Temp(result))
            }
            ExprKind::Error => Err(error(LowerErrorKind::InvalidAst)),
        }
    }
}

// 当前 MiniC 只有局部变量和按值传参，调用者的变量只可能被显式赋值修改。
fn writes_name(ast: &Ast, id: ExprId, name: crate::interner::NameId) -> bool {
    let writes = |id| writes_name(ast, id, name);
    match ast.expr(id).kind {
        ExprKind::Assign { target, value } => {
            ast.expr(target).kind == ExprKind::Identifier(name) || writes(value)
        }
        ExprKind::Call { callee, ref args } => writes(callee) || args.iter().copied().any(writes),
        ExprKind::Unary { operand, .. } => writes(operand),
        ExprKind::Binary { lhs, rhs, .. } => writes(lhs) || writes(rhs),
        ExprKind::Identifier(_) | ExprKind::Literal(_) | ExprKind::Error => false,
    }
}
