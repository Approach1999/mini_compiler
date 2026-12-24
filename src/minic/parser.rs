use crate::{
    interner::StringInterner,
    lexer::token::{
        Token,
        TokenKind::{self, Error},
    },
    minic::{
        ast::Ast,
        parser::{
            cursor::TokenCursor,
            error::{Expected, ParseError, ParseErrorKind},
            token_set::TokenSet,
        },
    },
    source::Span,
};

mod context;
mod cursor;
mod error;
mod expr;
mod lexer_adapter;
mod op;
mod sets;
mod stmt;
mod token_set;
mod ty;

pub struct Parser<'src, 'ctx, I> {
    // 源代码
    source: &'src str,

    // Token 输入流
    cursor: TokenCursor<I>,

    // 当前 Token 输入流的抽象语法树
    ast: Ast,

    // 共享字符串驻留表
    interner: &'ctx mut StringInterner,

    errors: Vec<ParseError>,
}

impl<'src, 'ctx, I> Parser<'src, 'ctx, I>
where
    I: Iterator<Item = Token>,
{
    pub fn new(source: &'src str, input: I, interner: &'ctx mut StringInterner) -> Self {
        Self {
            source,
            cursor: TokenCursor::new(input),
            ast: Ast::new(),
            interner,
            errors: Vec::new(),
        }
    }

    fn current(&mut self) -> Option<Token> {
        self.cursor.current()
    }

    fn current_kind(&mut self) -> Option<TokenKind> {
        self.current().map(|token| token.kind)
    }

    fn bump(&mut self) -> Option<Token> {
        self.cursor.bump()
    }

    fn is_eof(&mut self) -> bool {
        self.cursor.is_eof()
    }

    fn lexeme(&self, span: Span) -> &'src str {
        &self.source[span.start..span.end]
    }

    fn check(&mut self, kind: TokenKind) -> bool {
        self.current_kind() == Some(kind)
    }

    fn eat(&mut self, kind: TokenKind) -> Option<Token> {
        if self.check(kind) { self.bump() } else { None }
    }

    fn previous(&self) -> Option<Token> {
        self.cursor.previous()
    }

    fn previous_kind(&self) -> Option<TokenKind> {
        self.previous().map(|token| token.kind)
    }

    fn previous_end(&self) -> usize {
        self.previous().map_or(0, |token| token.span.end)
    }

    fn unexpected(&mut self, expected: Expected) -> ParseError {
        let (found, span) = match self.current() {
            Some(token) => (Some(token.kind), token.span),
            None => (None, Span::empty(self.source.len())),
        };

        ParseError {
            kind: ParseErrorKind::UnexpectedToken { expected, found },
            span,
        }
    }

    pub fn expect(&mut self, kind: TokenKind) -> Result<Token, ParseError> {
        self.eat(kind)
            .ok_or_else(|| self.unexpected(Expected::Token(kind)))
    }

    fn expect_or_insert(
        &mut self,
        kind: TokenKind,
        recovery: TokenSet,
    ) -> Result<Token, ParseError> {
        // 1. 尝试使用 eat() 正常消费 Token
        if let Some(token) = self.eat(kind) {
            return Ok(token);
        }
        // 2. 检查是否满足恢复条件
        //    EOF 或 at_set(recovery)

        // 3. 构造 synthetic Token

        // 4. 利用 synthetic Token 的 Span 报告 MissingToken

        // 5. 返回合成 Token

        // 6. 无法恢复则返回 UnexpectedToken
        if self.is_eof() || self.at_set(recovery) {
            let syn_token = Token::synthetic(kind, self.previous_end());
            self.report_error(ParseError {
                kind: ParseErrorKind::MissingToken { expected: kind },
                span: syn_token.span,
            });
            Ok(syn_token)
        } else {
            Err(self.unexpected(Expected::Token(kind)))
        }
    }

    /// 同步 Token 进行错误恢复
    fn synchronize_stmt(&mut self) {
        loop {
            match self.current_kind() {
                None => break,

                Some(TokenKind::Semicolon) => {
                    self.bump();
                    break;
                }

                Some(TokenKind::RightBrace) => break,

                Some(kind) if sets::STMT_SYNC_START.contains(kind) => {
                    break;
                }

                Some(_) => {
                    self.bump();
                }
            }
        }
    }

    fn at_set(&mut self, set: TokenSet) -> bool {
        self.current_kind().is_some_and(|kind| set.contains(kind))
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
}

#[cfg(test)]
mod pratt_tests;
