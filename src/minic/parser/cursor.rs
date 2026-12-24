use std::collections::VecDeque;
use std::iter::Fuse;

use crate::lexer::token::Token;

pub(super) struct TokenCursor<I> {
    input: Fuse<I>,
    buffer: VecDeque<Token>,
    position: usize,         // 已经消费的 Token 数量
    previous: Option<Token>, // 指向最近一次成功消费的输入 Token，尚未消费时为 None
}

impl<I> TokenCursor<I>
where
    I: Iterator<Item = Token>,
{
    pub(super) fn new(input: I) -> Self {
        Self {
            input: input.fuse(),
            buffer: VecDeque::new(),
            position: 0,
            previous: None,
        }
    }

    pub(super) fn position(&self) -> usize {
        self.position
    }

    fn fill(&mut self, n: usize) {
        // 确保 buffer 中存在下标为 n 的 Token
        // 如果已经到达 EOF，则允许 buffer 长度不足
        while self.buffer.len() <= n {
            let Some(token) = self.input.next() else {
                break;
            };

            self.buffer.push_back(token);
        }
    }

    pub(super) fn lookahead(&mut self, n: usize) -> Option<Token> {
        self.fill(n);
        self.buffer.get(n).copied()
    }

    pub(super) fn current(&mut self) -> Option<Token> {
        self.lookahead(0)
    }

    pub(super) fn previous(&self) -> Option<Token> {
        self.previous
    }

    pub(super) fn bump(&mut self) -> Option<Token> {
        // 1. 确保当前 Token 已经进入缓冲区
        self.fill(0);
        // 2. 从队首取出 Token
        let token = self.buffer.pop_front()?;
        // 3. 如果成功retrieve Token，更新 position
        self.position += 1;
        self.previous = Some(token);
        // 4. 返回 Token
        Some(token)
    }

    pub(super) fn is_eof(&mut self) -> bool {
        self.current().is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::token::TokenKind;
    use crate::source::Span;

    fn token(kind: TokenKind, start: usize, end: usize) -> Token {
        Token {
            kind,
            span: Span { start, end },
        }
    }

    fn create_cursor() -> TokenCursor<std::vec::IntoIter<Token>> {
        use TokenKind::*;

        let tokens = vec![
            token(KeywordInt, 0, 3),
            token(Identifier, 4, 5),
            token(Assign, 6, 7),
            token(Integer, 8, 10),
            token(Semicolon, 10, 11),
        ];

        TokenCursor::new(tokens.into_iter())
    }

    #[test]
    fn test_initial_position() {
        let cursor = create_cursor();

        assert_eq!(cursor.position(), 0);
    }

    #[test]
    fn test_current() {
        let mut cursor = create_cursor();

        assert_eq!(cursor.current(), Some(token(TokenKind::KeywordInt, 0, 3)));

        assert_eq!(cursor.position(), 0);
    }

    #[test]
    fn test_repeated_current() {
        let mut cursor = create_cursor();

        let first = cursor.current();

        assert_eq!(cursor.current(), first);
        assert_eq!(cursor.current(), first);
        assert_eq!(cursor.position(), 0);
    }

    #[test]
    fn test_lookahead() {
        let mut cursor = create_cursor();

        assert_eq!(cursor.lookahead(2), Some(token(TokenKind::Assign, 6, 7)));

        assert_eq!(
            cursor.lookahead(1),
            Some(token(TokenKind::Identifier, 4, 5))
        );

        assert_eq!(cursor.position(), 0);
    }

    #[test]
    fn test_lookahead_zero() {
        let mut cursor = create_cursor();

        assert_eq!(cursor.lookahead(0), cursor.current());
    }

    #[test]
    fn test_bump() {
        let mut cursor = create_cursor();

        assert_eq!(cursor.bump(), Some(token(TokenKind::KeywordInt, 0, 3)));

        assert_eq!(cursor.position(), 1);

        assert_eq!(cursor.current(), Some(token(TokenKind::Identifier, 4, 5)));
    }

    #[test]
    fn test_lookahead_after_bump() {
        let mut cursor = create_cursor();

        cursor.lookahead(3);
        cursor.bump();

        assert_eq!(cursor.lookahead(2), Some(token(TokenKind::Integer, 8, 10)));

        assert_eq!(cursor.position(), 1);
    }

    #[test]
    fn test_lookahead_out_of_bounds() {
        let mut cursor = create_cursor();

        assert_eq!(cursor.lookahead(100), None);
        assert_eq!(cursor.position(), 0);

        assert_eq!(cursor.current(), Some(token(TokenKind::KeywordInt, 0, 3)));
    }

    #[test]
    fn test_empty_input() {
        let mut cursor = TokenCursor::new(std::iter::empty());

        assert!(cursor.is_eof());
        assert_eq!(cursor.current(), None);
        assert_eq!(cursor.bump(), None);
        assert_eq!(cursor.position(), 0);
    }

    #[test]
    fn test_eof() {
        let mut cursor = create_cursor();

        for _ in 0..5 {
            cursor.bump();
        }

        assert!(cursor.is_eof());
        assert_eq!(cursor.position(), 5);
        assert_eq!(cursor.current(), None);
    }

    #[test]
    fn test_repeated_bump_at_eof() {
        let mut cursor = create_cursor();

        while cursor.bump().is_some() {}

        assert_eq!(cursor.bump(), None);
        assert_eq!(cursor.bump(), None);
        assert_eq!(cursor.position(), 5);
    }

    #[test]
    fn test_eof_with_buffered_tokens() {
        let mut cursor = create_cursor();

        // 底层迭代器已经耗尽
        assert_eq!(cursor.lookahead(5), None);

        // 缓冲区仍有 Token
        assert!(!cursor.is_eof());
        assert_eq!(cursor.position(), 0);

        for _ in 0..5 {
            assert!(cursor.bump().is_some());
        }

        assert!(cursor.is_eof());
    }

    #[test]
    fn test_is_eof_does_not_consume() {
        let mut cursor = create_cursor();

        assert!(!cursor.is_eof());
        assert!(!cursor.is_eof());

        assert_eq!(cursor.position(), 0);

        assert_eq!(cursor.bump(), Some(token(TokenKind::KeywordInt, 0, 3)));
    }

    #[test]
    fn test_lazy_loading() {
        let mut cursor = create_cursor();

        assert!(cursor.buffer.is_empty());

        cursor.current();
        assert_eq!(cursor.buffer.len(), 1);

        cursor.lookahead(3);
        assert_eq!(cursor.buffer.len(), 4);

        cursor.bump();
        assert_eq!(cursor.buffer.len(), 3);
    }
}
