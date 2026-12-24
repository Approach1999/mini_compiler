use std::ops::{Bound, ControlFlow::Continue};

use crate::{
    lexer::token::{Token, TokenKind},
    minic::{
        ast::{Expr, ExprId, ExprKind, LiteralKind},
        parser::{
            Parser, TokenSet,
            context::ExprContext,
            error::{Expected, ParseError},
            op::{InfixKind, InfixOp, PostfixKind, PostfixOp, Precedence, PrefixOp},
            sets,
        },
    },
    source::Span,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PrimaryKind {
    Integer,
    Identifier,
    Group,
}

impl PrimaryKind {
    pub(super) const fn from_token(kind: TokenKind) -> Option<Self> {
        match kind {
            TokenKind::Integer => Some(Self::Integer),
            TokenKind::Identifier => Some(Self::Identifier),
            TokenKind::LeftParen => Some(Self::Group),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ParsedExpr {
    pub id: ExprId,
    pub span: Span,
}

impl<'src, 'ctx, I> Parser<'src, 'ctx, I>
where
    I: Iterator<Item = Token>,
{
    fn alloc_expr(&mut self, kind: ExprKind, span: Span) -> ParsedExpr {
        let id = self.ast.alloc_expr(Expr { kind, span });

        ParsedExpr { id, span }
    }

    pub(super) fn parse_expr(&mut self) -> Result<ParsedExpr, ParseError> {
        self.parse_expr_bp(ExprContext::root())
    }

    fn parse_primary(&mut self, ctx: ExprContext) -> Result<ParsedExpr, ParseError> {
        // 1. 获取当前 Token
        let Some(token) = self.current() else {
            return self.recover_expr(ctx);
        };

        // 2. 使用 PrimaryKind::from_token() 分类
        let Some(kind) = PrimaryKind::from_token(token.kind) else {
            return self.recover_expr(ctx);
        };

        // 3. 分类失败则返回 Expected::Expression（上面已处理）

        // 4. 消费当前 Token
        self.bump();

        // 5. 根据 PrimaryKind 进行分派
        match kind {
            PrimaryKind::Integer => {
                Ok(self.alloc_expr(ExprKind::Literal(LiteralKind::Integer), token.span))
            }

            PrimaryKind::Identifier => {
                let name = self.interner.intern(self.lexeme(token.span));

                Ok(self.alloc_expr(ExprKind::Identifier(name), token.span))
            }

            PrimaryKind::Group => {
                let inner = self.parse_expr_bp(ctx.grouped())?;
                let right_paren = self.expect(TokenKind::RightParen)?;

                // 分组本身不生成 AST 节点，但把括号范围保留给外层表达式用于计算 Span。
                Ok(ParsedExpr {
                    id: inner.id,
                    span: Span {
                        start: token.span.start,
                        end: right_paren.span.end,
                    },
                })
            }
        }
    }

    fn parse_prefix(&mut self, ctx: ExprContext) -> Result<ParsedExpr, ParseError> {
        let Some(op) = self.current_kind().and_then(PrefixOp::from_token) else {
            return self.parse_primary(ctx);
        };

        let token = self.bump().expect("prefix operator already matched"); // 不可能返回 None, 除非编译器自己有 bug

        let operand = self.parse_expr_bp(ctx.operand(op.right_binding_power()))?;

        let span = Span {
            start: token.span.start,
            end: operand.span.end,
        };

        Ok(self.alloc_expr(
            ExprKind::Unary {
                op: op.kind,
                operand: operand.id,
            },
            span,
        ))
    }

    fn build_infix_expr(
        &mut self,
        kind: InfixKind,
        lhs: ParsedExpr,
        rhs: ParsedExpr,
    ) -> ParsedExpr {
        let span = Span {
            start: lhs.span.start,
            end: rhs.span.end,
        };

        let expr_kind = match kind {
            InfixKind::Binary(op) => ExprKind::Binary {
                op,
                lhs: lhs.id,
                rhs: rhs.id,
            },

            InfixKind::Assign => ExprKind::Assign {
                target: lhs.id,
                value: rhs.id,
            },
        };

        self.alloc_expr(expr_kind, span)
    }

    fn parse_call(
        &mut self,
        callee: ParsedExpr,
        ctx: ExprContext,
    ) -> Result<ParsedExpr, ParseError> {
        self.expect(TokenKind::LeftParen)?;

        let mut args = Vec::new();
        let args_ctx = ctx.argument();

        if !self.check(TokenKind::RightParen) {
            loop {
                args.push(self.parse_expr_bp(args_ctx)?.id);

                if self.eat(TokenKind::Comma).is_none() {
                    break;
                }
            }
        }

        let right_paren = self.expect(TokenKind::RightParen)?;

        let span = Span {
            start: callee.span.start,
            end: right_paren.span.end,
        };

        Ok(self.alloc_expr(
            ExprKind::Call {
                callee: callee.id,
                args,
            },
            span,
        ))
    }

    pub(super) fn parse_expr_bp(&mut self, ctx: ExprContext) -> Result<ParsedExpr, ParseError> {
        let mut lhs = self.parse_prefix(ctx)?;

        while let Some(kind) = self.current_kind() {
            // 1. 处理后缀运算符
            if let Some(op) = PostfixOp::from_token(kind) {
                if !op.left_binding_power().satisfies(ctx.min_bp()) {
                    break;
                }

                lhs = match op.kind {
                    PostfixKind::Call => self.parse_call(lhs, ctx)?,
                };

                continue;
            }

            // 2. 处理中缀运算符
            let Some(op) = InfixOp::from_token(kind) else {
                break;
            };

            let (lbp, rbp) = op.binding_power();

            if !lbp.satisfies(ctx.min_bp()) {
                break;
            }

            // 3. 消费运算符
            self.bump().expect("infix operator already matched");

            // 4. 递归解析右操作数
            let rhs = self.parse_expr_bp(ctx.operand(rbp))?;

            // 5. 构造新的表达式
            lhs = self.build_infix_expr(op.kind, lhs, rhs);
        }

        Ok(lhs)
    }

    fn recover_expr(&mut self, ctx: ExprContext) -> Result<ParsedExpr, ParseError> {
        let position = match self.current() {
            // EOF
            None => self.source.len(),

            // 已经由 Lexer 报告的错误
            Some(token) if token.kind == TokenKind::Error => {
                self.bump();

                return Ok(self.alloc_expr(ExprKind::Error, token.span));
            }

            // 缺失操作数，保留当前 Token
            Some(token)
                if ctx.recovery().contains(token.kind)
                    || InfixOp::from_token(token.kind).is_some() =>
            {
                token.span.start
            }

            // 当前层无法恢复
            Some(_) => {
                return Err(self.unexpected(Expected::Expression));
            }
        };

        // 报告缺失表达式
        let error = self.unexpected(Expected::Expression);
        self.report_error(error);

        // 插入零长度错误节点
        Ok(self.alloc_expr(ExprKind::Error, Span::empty(position)))
    }
}
