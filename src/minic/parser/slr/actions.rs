use super::{Nonterminal as N, grammar};
use crate::{
    grammar::ProductionId,
    interner::StringInterner,
    lexer::token::{Token, TokenKind},
    lr::{Rhs, SemanticActions},
    minic::{
        ast::*,
        parser::{
            expr::{ParsedExpr, PrimaryKind},
            op::{InfixKind, InfixOp, PrefixOp},
            ty::classify_type,
        },
    },
    source::Span,
};
use std::convert::Infallible;

pub(super) struct Actions<'a> {
    source: &'a str,
    names: &'a mut StringInterner,
    pub(super) ast: Ast,
}

pub(super) enum Value {
    Tok(Token),
    Name(Ident),
    Program,
    Function(FunctionId),
    Type(TypeSyntax),
    Param(Parameter),
    Params(Vec<Parameter>),
    Block(BlockId),
    Stmts(Vec<StmtId>),
    Stmt(StmtId),
    Decl(VarDeclarator),
    Decls(Vec<VarDeclarator>),
    Branch(IfBranch),
    Branches(Vec<IfBranch>),
    Expr(ParsedExpr),
    Args(Vec<ExprId>),
}
use Value as V;

// 按产生式的顺序解构右部。列表直接移出语义栈，不复制已归约的元素。
macro_rules! unpack {
    ($rhs:ident; $($item:pat),+ $(,)?) => {
        let [$($item),+] = std::array::from_fn(|_| $rhs.next().expect("short MiniC reduction"))
            else { unreachable!("MiniC grammar and semantic values disagree") };
        debug_assert_eq!($rhs.len(), 0);
    };
}

impl SemanticActions<TokenKind, N> for Actions<'_> {
    type Payload = Span;
    type Value = Value;
    type Error = Infallible;

    fn shift(&mut self, kind: TokenKind, span: Span) -> Result<Value, Infallible> {
        // 在移进时驻留，保证函数名、声明名和初始化表达式按源码顺序分配 NameId。
        Ok(if kind == TokenKind::Identifier {
            let name = self.names.intern(&self.source[span.start..span.end]);
            V::Name(Ident { name, span })
        } else {
            V::Tok(Token { kind, span })
        })
    }

    fn reduce(
        &mut self,
        id: ProductionId<TokenKind, N>,
        mut rhs: Rhs<'_, Value>,
    ) -> Result<Value, Infallible> {
        let lhs = grammar().production(id).lhs;
        Ok(match (lhs, rhs.len()) {
            (N::Program, 0) => V::Program,
            (N::Program, 2) => {
                unpack!(rhs; V::Program, V::Function(id));
                self.ast.add_top_level_function(id);
                V::Program
            }
            (N::Function, _) => {
                unpack!(rhs; V::Type(return_type), V::Name(ident), _, V::Params(params), _, V::Block(body));
                let span = through(return_type.span, self.ast.block(body).span);
                V::Function(self.ast.alloc_function(Function {
                    return_type,
                    ident,
                    params,
                    body,
                    span,
                }))
            }
            (N::Type, _) => {
                unpack!(rhs; V::Tok(t));
                V::Type(TypeSyntax {
                    kind: classify_type(t.kind).unwrap(),
                    span: t.span,
                })
            }
            (N::Param, _) => {
                unpack!(rhs; V::Type(ty), V::Name(ident));
                V::Param(Parameter {
                    ty,
                    ident,
                    span: through(ty.span, ident.span),
                })
            }
            (N::OptParams, 0) => V::Params(Vec::new()),
            (N::Params, 1) => {
                unpack!(rhs; V::Param(param));
                V::Params(vec![param])
            }
            (N::Params, 3) => {
                unpack!(rhs; V::Params(mut params), _, V::Param(param));
                params.push(param);
                V::Params(params)
            }
            (N::Block, _) => {
                unpack!(rhs; V::Tok(open), V::Stmts(statements), V::Tok(close));
                V::Block(self.ast.alloc_block(Block {
                    statements,
                    span: through(open.span, close.span),
                }))
            }
            (N::Stmts, 0) => V::Stmts(Vec::new()),
            (N::Stmts, 2) => {
                unpack!(rhs; V::Stmts(mut stmts), V::Stmt(stmt));
                stmts.push(stmt);
                V::Stmts(stmts)
            }
            (N::Stmt, _) => self.statement(rhs),
            (N::Decl, _) => {
                let Some(V::Name(ident)) = rhs.next() else {
                    unreachable!()
                };
                let (initializer, span) = match rhs.as_slice() {
                    [] => (None, ident.span),
                    [_, V::Expr(e)] => (Some(e.id), through(ident.span, e.span)),
                    _ => unreachable!(),
                };
                V::Decl(VarDeclarator {
                    ident,
                    initializer,
                    span,
                })
            }
            (N::Decls, 1) => {
                unpack!(rhs; V::Decl(decl));
                V::Decls(vec![decl])
            }
            (N::Decls, 3) => {
                unpack!(rhs; V::Decls(mut decls), _, V::Decl(decl));
                decls.push(decl);
                V::Decls(decls)
            }
            (N::Branch, _) => {
                unpack!(rhs; V::Tok(start), _, V::Expr(expr), _, V::Block(body));
                let span = through(start.span, self.ast.block(body).span);
                V::Branch(IfBranch {
                    condition: expr.id,
                    body,
                    span,
                })
            }
            (N::Branches, 1) => {
                unpack!(rhs; V::Branch(branch));
                V::Branches(vec![branch])
            }
            (N::Branches, 3) => {
                unpack!(rhs; V::Branches(mut branches), _, V::Branch(branch));
                branches.push(branch);
                V::Branches(branches)
            }
            (N::OptArgs, 0) => V::Args(Vec::new()),
            (N::Args, 1) => {
                unpack!(rhs; V::Expr(expr));
                V::Args(vec![expr.id])
            }
            (N::Args, 3) => {
                unpack!(rhs; V::Args(mut args), _, V::Expr(expr));
                args.push(expr.id);
                V::Args(args)
            }
            (N::OptParams | N::OptArgs, 1) => rhs.next().unwrap(),
            (
                N::Expr
                | N::Disjunction
                | N::Conjunction
                | N::Equality
                | N::Comparison
                | N::Additive
                | N::Multiplicative
                | N::Unary
                | N::Postfix
                | N::Primary,
                _,
            ) => self.expression(lhs, rhs),
            _ => unreachable!("invalid MiniC reduction"),
        })
    }
}

fn through(first: Span, last: Span) -> Span {
    Span {
        start: first.start,
        end: last.end,
    }
}

impl<'a> Actions<'a> {
    pub(super) fn new(source: &'a str, names: &'a mut StringInterner) -> Self {
        Self {
            source,
            names,
            ast: Ast::new(),
        }
    }

    fn statement(&mut self, mut rhs: Rhs<'_, Value>) -> Value {
        let (kind, span) = match rhs.next().unwrap() {
            V::Block(block) => (StmtKind::Block(block), self.ast.block(block).span),
            V::Expr(expr) => {
                unpack!(rhs; V::Tok(semi));
                (StmtKind::Expr(expr.id), through(expr.span, semi.span))
            }
            V::Type(ty) => {
                unpack!(rhs; V::Decls(declarators), V::Tok(semi));
                (
                    StmtKind::VarDecl { ty, declarators },
                    through(ty.span, semi.span),
                )
            }
            V::Branches(branches) => {
                let (else_branch, end) = match rhs.as_slice() {
                    [] => (None, branches.last().unwrap().span),
                    [_, V::Block(id)] => (Some(*id), self.ast.block(*id).span),
                    _ => unreachable!(),
                };
                let span = through(branches[0].span, end);
                (
                    StmtKind::If {
                        branches,
                        else_branch,
                    },
                    span,
                )
            }
            V::Tok(t) => match t.kind {
                TokenKind::Semicolon => (StmtKind::Empty, t.span),
                TokenKind::KeywordReturn => {
                    let (expr, semi) = match rhs.as_slice() {
                        [V::Tok(semi)] => (None, semi),
                        [V::Expr(e), V::Tok(semi)] => (Some(e.id), semi),
                        _ => unreachable!(),
                    };
                    (StmtKind::Return(expr), through(t.span, semi.span))
                }
                TokenKind::KeywordWhile => {
                    unpack!(rhs; _, V::Expr(expr), _, V::Block(body));
                    let span = through(t.span, self.ast.block(body).span);
                    (
                        StmtKind::While {
                            condition: expr.id,
                            body,
                        },
                        span,
                    )
                }
                _ => unreachable!(),
            },
            _ => unreachable!(),
        };
        V::Stmt(self.ast.alloc_stmt(Stmt { kind, span }))
    }

    fn expression(&mut self, lhs: N, mut rhs: Rhs<'_, Value>) -> Value {
        let (kind, span) = match (lhs, rhs.len()) {
            (N::Primary, 1) => match rhs.next().unwrap() {
                V::Name(ident) => (ExprKind::Identifier(ident.name), ident.span),
                V::Tok(t) if t.kind == TokenKind::Error => (ExprKind::Error, t.span),
                V::Tok(t) => {
                    let Some(PrimaryKind::Literal(lit)) = PrimaryKind::from_token(t.kind) else {
                        unreachable!()
                    };
                    (ExprKind::Literal(lit), t.span)
                }
                _ => unreachable!(),
            },
            (N::Primary, 3) => {
                // 括号影响外围表达式的范围，内部节点仍保留原始 span。
                unpack!(rhs; V::Tok(open), V::Expr(inner), V::Tok(close));
                return V::Expr(ParsedExpr {
                    id: inner.id,
                    span: through(open.span, close.span),
                });
            }
            (_, 1) => return rhs.next().unwrap(),
            (N::Postfix, 4) => {
                unpack!(rhs; V::Expr(callee), _, V::Args(args), V::Tok(close));
                (
                    ExprKind::Call {
                        callee: callee.id,
                        args,
                    },
                    through(callee.span, close.span),
                )
            }
            (N::Unary, 2) => {
                unpack!(rhs; V::Tok(t), V::Expr(operand));
                let op = PrefixOp::from_token(t.kind).unwrap().kind;
                (
                    ExprKind::Unary {
                        op,
                        operand: operand.id,
                    },
                    through(t.span, operand.span),
                )
            }
            (_, 3) => {
                unpack!(rhs; V::Expr(left), V::Tok(t), V::Expr(right));
                let kind = match InfixOp::from_token(t.kind).unwrap().kind {
                    InfixKind::Assign => ExprKind::Assign {
                        target: left.id,
                        value: right.id,
                    },
                    InfixKind::Binary(op) => ExprKind::Binary {
                        op,
                        lhs: left.id,
                        rhs: right.id,
                    },
                };
                (kind, through(left.span, right.span))
            }
            _ => unreachable!(),
        };
        let id = self.ast.alloc_expr(Expr { kind, span });
        V::Expr(ParsedExpr { id, span })
    }
}
