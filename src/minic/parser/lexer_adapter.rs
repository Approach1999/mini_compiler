use std::iter::FusedIterator;

use crate::{
    lexer::token::{Token, TokenKind},
    minic::lexer::MiniCLexerError,
};

pub(in crate::minic) struct LexerAdapter<I> {
    input: I,
    errors: Vec<MiniCLexerError>,
}

impl<I> LexerAdapter<I> {
    pub(crate) fn new(input: I) -> Self {
        Self {
            input,
            errors: Vec::new(),
        }
    }

    pub(crate) fn errors(&self) -> &[MiniCLexerError] {
        &self.errors
    }

    pub(crate) fn into_errors(self) -> Vec<MiniCLexerError> {
        self.errors
    }
}

impl<I> Iterator for LexerAdapter<I>
where
    I: Iterator<Item = Result<Token, MiniCLexerError>>,
{
    type Item = Token;

    fn next(&mut self) -> Option<Self::Item> {
        match self.input.next()? {
            Ok(token) => Some(token),

            Err(error) => {
                let span = error.span();

                self.errors.push(error);

                Some(Token {
                    kind: TokenKind::Error,
                    span,
                })
            }
        }
    }
}

impl<I> FusedIterator for LexerAdapter<I> where
    I: FusedIterator<Item = Result<Token, MiniCLexerError>>
{
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::Span;

    fn token(kind: TokenKind, start: usize, end: usize) -> Token {
        Token {
            kind,
            span: Span { start, end },
        }
    }

    fn invalid_number(start: usize, end: usize) -> MiniCLexerError {
        MiniCLexerError::InvalidNumber {
            span: Span { start, end },
        }
    }

    #[test]
    fn test_empty_input() {
        let mut adapter = LexerAdapter::new(std::iter::empty());

        assert_eq!(adapter.next(), None);
        assert!(adapter.errors().is_empty());
    }

    #[test]
    fn test_valid_token() {
        let t = token(TokenKind::Identifier, 0, 3);

        let mut adapter = LexerAdapter::new(vec![Ok(t)].into_iter());

        assert_eq!(adapter.next(), Some(t));
        assert_eq!(adapter.next(), None);
        assert!(adapter.errors().is_empty());
    }

    #[test]
    fn test_multiple_valid_tokens() {
        let tokens = vec![
            token(TokenKind::Identifier, 0, 1),
            token(TokenKind::Assign, 2, 3),
            token(TokenKind::Integer, 4, 6),
            token(TokenKind::Semicolon, 6, 7),
        ];

        let input = tokens.iter().copied().map(Ok);

        let mut adapter = LexerAdapter::new(input);

        let output: Vec<Token> = adapter.by_ref().collect();

        assert_eq!(output, tokens);
        assert!(adapter.errors().is_empty());
    }

    #[test]
    fn test_error_token() {
        let input = vec![Err(invalid_number(0, 6))];

        let mut adapter = LexerAdapter::new(input.into_iter());

        assert_eq!(adapter.next(), Some(token(TokenKind::Error, 0, 6)));

        assert_eq!(adapter.errors().len(), 1);
        assert_eq!(adapter.next(), None);
    }

    #[test]
    fn test_error_recovery() {
        let input = vec![
            Ok(token(TokenKind::Assign, 0, 1)),
            Err(invalid_number(2, 8)),
            Ok(token(TokenKind::Semicolon, 8, 9)),
        ];

        let mut adapter = LexerAdapter::new(input.into_iter());

        assert_eq!(adapter.next(), Some(token(TokenKind::Assign, 0, 1)));

        assert_eq!(adapter.next(), Some(token(TokenKind::Error, 2, 8)));

        assert_eq!(adapter.next(), Some(token(TokenKind::Semicolon, 8, 9)));

        assert_eq!(adapter.next(), None);
        assert_eq!(adapter.errors().len(), 1);
    }

    #[test]
    fn test_multiple_errors() {
        let input = vec![
            Err(invalid_number(0, 3)),
            Err(invalid_number(4, 8)),
            Err(invalid_number(9, 12)),
        ];

        let mut adapter = LexerAdapter::new(input.into_iter());

        let tokens: Vec<Token> = adapter.by_ref().collect();

        assert_eq!(tokens.len(), 3);
        assert_eq!(adapter.errors().len(), 3);

        for token in tokens {
            assert_eq!(token.kind, TokenKind::Error);
        }
    }

    #[test]
    fn test_error_order() {
        let input = vec![
            Err(invalid_number(0, 3)),
            Ok(token(TokenKind::Plus, 4, 5)),
            Err(invalid_number(6, 10)),
        ];

        let mut adapter = LexerAdapter::new(input.into_iter());

        adapter.by_ref().for_each(drop);

        let errors = adapter.errors();

        assert_eq!(errors.len(), 2);
        assert_eq!(errors[0].span(), Span { start: 0, end: 3 });
        assert_eq!(errors[1].span(), Span { start: 6, end: 10 });
    }

    #[test]
    fn test_unterminated_block_comment() {
        let span = Span { start: 3, end: 20 };

        let input = vec![Err(MiniCLexerError::UnterminatedBlockComment { span })];

        let mut adapter = LexerAdapter::new(input.into_iter());

        assert_eq!(
            adapter.next(),
            Some(Token {
                kind: TokenKind::Error,
                span,
            })
        );

        assert!(matches!(
            adapter.errors().first(),
            Some(MiniCLexerError::UnterminatedBlockComment { .. })
        ));

        assert_eq!(adapter.next(), None);
    }

    #[test]
    fn test_into_errors() {
        let input = vec![Err(invalid_number(0, 3)), Err(invalid_number(4, 7))];

        let mut adapter = LexerAdapter::new(input.into_iter());

        adapter.by_ref().for_each(drop);

        let errors = adapter.into_errors();

        assert_eq!(errors.len(), 2);
        assert_eq!(errors[0].span(), Span { start: 0, end: 3 });
        assert_eq!(errors[1].span(), Span { start: 4, end: 7 });
    }

    #[test]
    fn test_lazy_error_collection() {
        let input = vec![
            Ok(token(TokenKind::Identifier, 0, 1)),
            Err(invalid_number(2, 5)),
            Err(invalid_number(6, 9)),
        ];

        let mut adapter = LexerAdapter::new(input.into_iter());

        assert!(adapter.errors().is_empty());

        adapter.next();
        assert!(adapter.errors().is_empty());

        adapter.next();
        assert_eq!(adapter.errors().len(), 1);

        adapter.next();
        assert_eq!(adapter.errors().len(), 2);
    }

    #[test]
    fn test_fused_iterator() {
        fn assert_fused<I: std::iter::FusedIterator>(_: &I) {}

        let input = vec![Ok(token(TokenKind::Integer, 0, 3))];

        let mut adapter = LexerAdapter::new(input.into_iter());

        // 编译期检查 Trait 是否实现
        assert_fused(&adapter);

        assert!(adapter.next().is_some());

        assert_eq!(adapter.next(), None);
        assert_eq!(adapter.next(), None);
        assert_eq!(adapter.next(), None);
    }

    #[test]
    fn test_with_token_cursor() {
        use super::super::cursor::TokenCursor;

        let input = vec![
            Ok(token(TokenKind::Identifier, 0, 1)),
            Err(invalid_number(2, 5)),
            Ok(token(TokenKind::Semicolon, 5, 6)),
        ];

        let mut adapter = LexerAdapter::new(input.into_iter());

        {
            let mut cursor = TokenCursor::new(&mut adapter);

            assert_eq!(cursor.current(), Some(token(TokenKind::Identifier, 0, 1)));

            assert_eq!(cursor.lookahead(1), Some(token(TokenKind::Error, 2, 5)));

            assert_eq!(cursor.position(), 0);

            cursor.bump();
            cursor.bump();
            cursor.bump();

            assert!(cursor.is_eof());
        }

        let errors = adapter.into_errors();

        assert_eq!(errors.len(), 1);
    }
}
