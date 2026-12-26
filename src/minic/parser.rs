use crate::{
    interner::StringInterner,
    lexer::token::{
        Token,
        TokenKind::{self, Error},
    },
    minic::{
        ast::{Ast, Ident},
        parser::{
            cursor::TokenCursor,
            sets::TYPE_FIRST,
            token_set::TokenSet,
        },
    },
    source::Span,
};

pub use error::{Expected, ParseError, ParseErrorKind};
pub(in crate::minic) use lexer_adapter::LexerAdapter;

mod context;
mod cursor;
mod error;
mod expr;
mod function;
mod lexer_adapter;
mod op;
mod sets;
pub mod slr;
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

pub struct ParseResult {
    pub ast: Ast,
    pub errors: Vec<ParseError>,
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

    fn parse_comma_list<T>(
        &mut self,
        mut parse_item: impl FnMut(&mut Self) -> Result<T, ParseError>,
    ) -> Result<Vec<T>, ParseError> {
        // 1. 调用 parse_item 解析第一个元素
        let first = parse_item(self)?;
        // 2. 初始化 Vec
        let mut items = vec![first];
        // 3. 循环尝试消费逗号

        // 4. 每消费一个逗号，解析一个新元素
        while self.eat(TokenKind::Comma).is_some() {
            items.push(parse_item(self)?);
        }
        // 5. 返回列表
        Ok(items)
    }

    fn parse_identifier(&mut self) -> Result<Ident, ParseError> {
        // 1. 消费 Identifier Token
        let span = self.expect(TokenKind::Identifier)?.span;

        // 2. 获取源码切片
        let src = self.lexeme(span);

        // 3. 驻留字符串，获得 NameId
        let name = self.interner.intern(src);

        // 4. 构造并返回 Ident
        Ok(Ident { name, span })
    }

    fn skip_balanced(&mut self, open: TokenKind, close: TokenKind) {
        debug_assert_ne!(open, close);

        self.eat(open).expect("expected opening delimiter");

        let mut depth: usize = 1;

        while let Some(token) = self.bump() {
            match token.kind {
                kind if kind == open => {
                    depth += 1;
                }

                kind if kind == close => {
                    depth -= 1;

                    if depth == 0 {
                        break;
                    }
                }

                _ => {}
            }
        }
    }

    fn lookahead_kind(&mut self, n: usize) -> Option<TokenKind> {
        // 调用 cursor.lookahead(n)
        // 将 Option<Token> 转换为 Option<TokenKind>
        self.cursor.lookahead(n).map(|token| token.kind)
    }

    fn looks_like_function(&mut self) -> bool {
        self.at_set(sets::TYPE_FIRST) && self.lookahead_kind(1) == Some(TokenKind::Identifier)
    }

    fn synchronize_top_level(&mut self) {
        while !self.is_eof() && !self.looks_like_function() {
            if self.check(TokenKind::LeftBrace) {
                self.skip_balanced(TokenKind::LeftBrace, TokenKind::RightBrace);
                break;
            }

            self.bump();
        }
    }

    fn parse_program(&mut self) {
        // 1. 循环直到 EOF
        while !self.is_eof() {
            // 2. 记录当前 cursor.position()
            let before = self.cursor.position();
            // 3. 调用 parse_function()
            match self.parse_function() {
                Ok(function) => self.ast.add_top_level_function(function),
                Err(error) => {
                    self.report_error(error);
                    self.synchronize_top_level();
                }
            }
            // 4. 如果成功
            //    注册顶层函数

            // 5. 如果失败
            //    报告错误
            //    执行顶层错误恢复

            // 6. 检查解析进度
            //    如果没有推进，则强制消费一个 Token
            let after = self.cursor.position();
            if after == before {
                self.bump();
            }
        }
    }

    pub fn parse(mut self) -> ParseResult {
        self.parse_program();

        ParseResult {
            ast: self.ast,
            errors: self.errors,
        }
    }
}

#[cfg(test)]
mod tests;
