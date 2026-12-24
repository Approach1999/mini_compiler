use crate::{
    lexer::token::{Token, TokenKind},
    minic::{
        ast::{
            Block, BlockId, ExprId, IfBranch, Stmt, StmtId, StmtKind, TypeSyntax, VarDeclarator,
        },
        parser::{
            Parser,
            error::{Expected, ParseError, ParseErrorKind},
            sets::{EXPR_START, EXPR_STMT_FIRST, TYPE_FIRST, TYPE_START},
            ty::classify_type,
        },
    },
    source::Span,
};

impl<'src, 'ctx, I> Parser<'src, 'ctx, I>
where
    I: Iterator<Item = Token>,
{
    fn alloc_stmt(&mut self, kind: StmtKind, span: Span) -> StmtId {
        self.ast.alloc_stmt(Stmt { kind, span })
    }

    fn parse_expr_stmt(&mut self) -> Result<StmtId, ParseError> {
        // 空语句
        if let Some(semi) = self.eat(TokenKind::Semicolon) {
            return Ok(self.alloc_stmt(StmtKind::Empty, semi.span));
        }

        let expr = self.parse_expr()?;
        let semi = self.expect(TokenKind::Semicolon)?;

        let span = Span {
            start: expr.span.start,
            end: semi.span.end,
        };

        Ok(self.alloc_stmt(StmtKind::Expr(expr.id), span))
    }

    fn parse_return_stmt(&mut self) -> Result<StmtId, ParseError> {
        // 1. 消费 return 关键字
        let first = self.expect(TokenKind::KeywordReturn)?.span;

        // 2. 判断是否存在返回值
        // 3. 如果存在，解析表达式
        let ret = if self.check(TokenKind::Semicolon) {
            None
        } else {
            Some(self.parse_expr()?.id)
        };
        // 4. 消费分号
        let semi = self.expect(TokenKind::Semicolon)?.span;
        // 5. 构造 Span
        let span = Span {
            start: first.start,
            end: semi.end,
        };
        // 6. 分配 Return 节点
        Ok(self.alloc_stmt(StmtKind::Return(ret), span))
    }

    pub(super) fn parse_type(&mut self) -> Result<TypeSyntax, ParseError> {
        let token = self
            .current()
            .ok_or_else(|| self.unexpected(Expected::Type))?;

        let kind = classify_type(token.kind).ok_or_else(|| self.unexpected(Expected::Type))?;

        self.bump();

        Ok(TypeSyntax {
            kind,
            span: token.span,
        })
    }

    fn parse_declarator(&mut self) -> Result<VarDeclarator, ParseError> {
        // 1. 消费 Identifier
        let iden = self.expect(TokenKind::Identifier)?;

        // 2. 获取源码切片并驻留标识符
        let name = self.interner.intern(self.lexeme(iden.span));
        // 3. 尝试消费 Assign
        //    如果存在，解析初始化表达式
        //    同时确定 initializer 和 end
        let (initializer, end) = if self.eat(TokenKind::Assign).is_some() {
            let expr = self.parse_expr()?;

            // 返回初始化表达式 ID 和结束位置
            (Some(expr.id), expr.span.end)
        } else {
            // 返回空初始化器和标识符的结束位置
            (None, iden.span.end)
        };

        // 4. 构造 Span
        let span = Span {
            start: iden.span.start,
            end,
        };
        // 5. 返回 VarDeclarator
        Ok(VarDeclarator {
            name,
            initializer,
            span,
        })
    }

    fn parse_var_decl(&mut self) -> Result<StmtId, ParseError> {
        let ty = self.parse_type()?;

        let mut declarators = vec![self.parse_declarator()?];

        while self.eat(TokenKind::Comma).is_some() {
            declarators.push(self.parse_declarator()?);
        }

        let semi = self.expect(TokenKind::Semicolon)?;

        let span = Span {
            start: ty.span.start,
            end: semi.span.end,
        };

        Ok(self.alloc_stmt(StmtKind::VarDecl { ty, declarators }, span))
    }

    fn parse_condition(&mut self) -> Result<ExprId, ParseError> {
        self.expect(TokenKind::LeftParen)?;

        let condition = self.parse_expr()?;

        self.expect(TokenKind::RightParen)?;

        Ok(condition.id)
    }

    fn parse_while_stmt(&mut self) -> Result<StmtId, ParseError> {
        let start = self.expect(TokenKind::KeywordWhile)?.span.start;

        let condition = self.parse_condition()?;
        let body = self.parse_block()?;

        let end = self.ast.block(body).span.end;
        let span = Span { start, end };

        Ok(self.alloc_stmt(StmtKind::While { condition, body }, span))
    }

    fn parse_if_branch(&mut self) -> Result<IfBranch, ParseError> {
        let start = self.expect(TokenKind::KeywordIf)?.span.start;

        let condition = self.parse_condition()?;
        let body = self.parse_block()?;

        let end = self.ast.block(body).span.end;

        Ok(IfBranch {
            condition,
            body,
            span: Span { start, end },
        })
    }

    fn parse_if_stmt(&mut self) -> Result<StmtId, ParseError> {
        let first = self.parse_if_branch()?;

        let start = first.span.start;
        let mut end = first.span.end;
        let mut branches = vec![first];
        let mut else_branch = None;

        while self.eat(TokenKind::KeywordElse).is_some() {
            if self.check(TokenKind::KeywordIf) {
                let branch = self.parse_if_branch()?;

                end = branch.span.end;
                branches.push(branch);
            } else {
                let block = self.parse_block()?;

                end = self.ast.block(block).span.end;
                else_branch = Some(block);

                break;
            }
        }

        let span = Span { start, end };

        Ok(self.alloc_stmt(
            StmtKind::If {
                branches,
                else_branch,
            },
            span,
        ))
    }

    pub(super) fn parse_stmt(&mut self) -> Result<StmtId, ParseError> {
        match self.current_kind() {
            Some(kind) if TYPE_FIRST.contains(kind) => self.parse_var_decl(),

            Some(TokenKind::KeywordReturn) => self.parse_return_stmt(),

            Some(TokenKind::KeywordIf) => self.parse_if_stmt(),

            Some(TokenKind::KeywordWhile) => self.parse_while_stmt(),

            Some(TokenKind::LeftBrace) => {
                let block = self.parse_block()?;
                let span = self.ast.block(block).span;

                Ok(self.alloc_stmt(StmtKind::Block(block), span))
            }

            Some(kind) if EXPR_STMT_FIRST.contains(kind) => self.parse_expr_stmt(),

            _ => Err(self.unexpected(Expected::Statement)),
        }
    }

    fn report_error(&mut self, error: ParseError) {
        if matches!(
            &error.kind,
            ParseErrorKind::UnexpectedToken {
                found: Some(TokenKind::Error),
                ..
            }
        ) {
            return;
        }

        self.errors.push(error);
    }

    pub(super) fn parse_block(&mut self) -> Result<BlockId, ParseError> {
        let left_brace = self.expect(TokenKind::LeftBrace)?;

        let mut statements = Vec::new();

        while !self.check(TokenKind::RightBrace) && !self.is_eof() {
            let before = self.cursor.position();

            match self.parse_stmt() {
                Ok(stmt) => statements.push(stmt),

                Err(error) => {
                    self.report_error(error);
                    self.synchronize_stmt();
                }
            }

            // 保证解析进度
            if self.cursor.position() == before {
                self.bump();
            }
        }
        let end = match self.expect(TokenKind::RightBrace) {
            Ok(token) => token.span.end,

            Err(error) if self.is_eof() => {
                self.report_error(error);
                self.source.len()
            }

            Err(error) => return Err(error),
        };

        let span = Span {
            start: left_brace.span.start,
            end,
        };

        Ok(self.ast.alloc_block(Block { statements, span }))
    }
}
