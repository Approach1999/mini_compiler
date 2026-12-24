pub mod dfa;
pub mod nfa;
pub mod rule;
pub mod token;

use std::collections::HashSet;

use crate::{
    automata::{StateId, dfa::DfaError, nfa::NfaError},
    lexer::{
        dfa::LexerDfa,
        nfa::LexerNfa,
        rule::LexerRule,
        token::{Token, TokenKind},
    },
    source::Span,
};
use rule::RuleId;

#[derive(Debug)]
pub enum LexerBuildError {
    EmptyRules,
    NullableRule(RuleId),
    NfaError(NfaError),
    DfaError(DfaError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LexerError {
    UnexpectedChar { ch: char, span: Span },
}

impl LexerError {
    pub fn span(&self) -> Span {
        match self {
            Self::UnexpectedChar { span, .. } => *span,
        }
    }
}

struct RuleMetadata {
    kind: TokenKind,
    skip: bool,
}

pub struct Lexer {
    dfa: LexerDfa,
    rules: Vec<RuleMetadata>,
    dead_states: HashSet<StateId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CursorError {
    Backward,
    OutOfBounds,
    NotCharBoundary,
}

pub struct LexerRunner<'a> {
    lexer: &'a Lexer,
    source: &'a str,
    cursor: usize, // 字节偏移量，非字符
}

impl From<NfaError> for LexerBuildError {
    fn from(error: NfaError) -> Self {
        Self::NfaError(error)
    }
}

impl From<DfaError> for LexerBuildError {
    fn from(error: DfaError) -> Self {
        Self::DfaError(error)
    }
}

impl Lexer {
    pub fn new(rules: &[LexerRule]) -> Result<Self, LexerBuildError> {
        // 1. 构建最小化的 LexerDfa
        let dfa = LexerNfa::new(rules)?.to_dfa()?.minimize()?;

        // 2. 计算死状态
        let dead_states = dfa.dead_states();

        // 3. 提取运行阶段需要的规则信息
        let rules = rules
            .iter()
            .map(|rule| RuleMetadata {
                kind: rule.kind,
                skip: rule.skip,
            })
            .collect();

        Ok(Self {
            dfa,
            rules,
            dead_states,
        })
    }

    pub fn runner<'a>(&'a self, source: &'a str) -> LexerRunner<'a> {
        LexerRunner {
            lexer: self,
            source,
            cursor: 0,
        }
    }
}

impl<'a> LexerRunner<'a> {
    fn scan_one(&self) -> Option<(usize, RuleId)> {
        let mut runner = self.lexer.dfa.runner();

        let mut last_accept: Option<(usize, RuleId)> = None;

        for (offset, ch) in self.source[self.cursor..].char_indices() {
            // 1. 尝试状态转移
            if runner.step(ch).is_err() {
                break;
            }

            // 2. 获取当前状态
            let current_state = runner.current_state();

            // 3. 死状态剪枝
            if self.lexer.dead_states.contains(&current_state) {
                break;
            }

            // 4. 更新最后一次接受的位置
            if let Some(rule_id) = self.lexer.dfa.accepting_rule(current_state) {
                let end = self.cursor + offset + ch.len_utf8();

                last_accept = Some((end, rule_id));
            }
        }

        last_accept
    }
    pub fn next_token(&mut self) -> Result<Option<Token>, LexerError> {
        loop {
            if self.cursor >= self.source.len() {
                return Ok(None);
            }

            match self.scan_one() {
                Some((end, rule_id)) => {
                    let span = Span {
                        start: self.cursor,
                        end,
                    };

                    debug_assert!(
                        !span.is_empty(),
                        "lexer must never emit a zero-width source token"
                    );

                    self.cursor = end;

                    let rule = &self.lexer.rules[rule_id];

                    if rule.skip {
                        continue;
                    }

                    return Ok(Some(Token {
                        kind: rule.kind,
                        span,
                    }));
                }

                None => {
                    let ch = self.source[self.cursor..]
                        .chars()
                        .next()
                        .expect("cursor must point to a valid character");

                    let span = Span {
                        start: self.cursor,
                        end: self.cursor + ch.len_utf8(),
                    };

                    self.cursor = span.end;

                    return Err(LexerError::UnexpectedChar { ch, span });
                }
            }
        }
    }

    pub(crate) fn cursor(&self) -> usize {
        self.cursor
    }

    pub(crate) fn advance_to(&mut self, end: usize) -> Result<(), CursorError> {
        if end < self.cursor {
            return Err(CursorError::Backward);
        }

        if end > self.source.len() {
            return Err(CursorError::OutOfBounds);
        }

        if !self.source.is_char_boundary(end) {
            return Err(CursorError::NotCharBoundary);
        }

        self.cursor = end;
        Ok(())
    }
}

/// 外层 Option 管理迭代是否结束，内层 Result 管理本次迭代是否成功
impl Iterator for LexerRunner<'_> {
    type Item = Result<Token, LexerError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_token().transpose() // Result<Option<T>, E> -> Option<Result<T, E>>
    }
}

/// FusedIterator 不允许在第一次 None 之后重新产生元素
impl std::iter::FusedIterator for LexerRunner<'_> {}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(kind: TokenKind, pattern: &str) -> LexerRule {
        LexerRule::new(kind, pattern, false).unwrap()
    }

    #[test]
    fn test_scan_one_single_char() {
        let lexer = Lexer::new(&[rule(TokenKind::Plus, r"\+")]).unwrap();

        let runner = lexer.runner("+");

        assert_eq!(runner.scan_one(), Some((1, 0)));
        assert_eq!(runner.cursor, 0);
    }

    #[test]
    fn test_scan_one_longest_match() {
        let lexer =
            Lexer::new(&[rule(TokenKind::Assign, "="), rule(TokenKind::Equal, "==")]).unwrap();

        assert_eq!(lexer.runner("===").scan_one(), Some((2, 1)));

        assert_eq!(lexer.runner("=").scan_one(), Some((1, 0)));
    }

    #[test]
    fn test_scan_one_rule_priority() {
        let lexer = Lexer::new(&[
            rule(TokenKind::KeywordInt, "int"),
            rule(TokenKind::Identifier, "[a-z]+"),
        ])
        .unwrap();

        assert_eq!(lexer.runner("int").scan_one(), Some((3, 0)));

        assert_eq!(lexer.runner("integer").scan_one(), Some((7, 1)));
    }

    #[test]
    fn test_scan_one_backtrack_on_dead_state() {
        let lexer = Lexer::new(&[
            rule(TokenKind::Identifier, "a"),
            rule(TokenKind::Identifier, "abbc"),
        ])
        .unwrap();

        let runner = lexer.runner("abba");

        assert_eq!(runner.scan_one(), Some((1, 0)));
        assert_eq!(runner.cursor, 0);
    }

    #[test]
    fn test_scan_one_backtrack_on_eof() {
        let lexer = Lexer::new(&[
            rule(TokenKind::Identifier, "a"),
            rule(TokenKind::Identifier, "abbc"),
        ])
        .unwrap();

        assert_eq!(lexer.runner("abb").scan_one(), Some((1, 0)));
    }

    #[test]
    fn test_scan_one_unknown_symbol() {
        let lexer = Lexer::new(&[rule(TokenKind::Integer, "[0-9]+")]).unwrap();

        assert_eq!(lexer.runner("123@").scan_one(), Some((3, 0)));

        assert_eq!(lexer.runner("@123").scan_one(), None);
    }

    #[test]
    fn test_scan_one_incomplete_match() {
        let lexer = Lexer::new(&[rule(TokenKind::KeywordInt, "int")]).unwrap();

        assert_eq!(lexer.runner("in").scan_one(), None);
        assert_eq!(lexer.runner("i").scan_one(), None);
    }

    #[test]
    fn test_scan_one_empty_source() {
        let lexer = Lexer::new(&[rule(TokenKind::Integer, "[0-9]+")]).unwrap();

        assert_eq!(lexer.runner("").scan_one(), None);
    }

    #[test]
    fn test_scan_one_nonzero_cursor() {
        let lexer = Lexer::new(&[rule(TokenKind::Integer, "[0-9]+")]).unwrap();

        let mut runner = lexer.runner("abc123xyz");
        runner.cursor = 3;

        assert_eq!(runner.scan_one(), Some((6, 0)));
        assert_eq!(runner.cursor, 3);
    }

    #[test]
    fn test_scan_one_unicode() {
        let lexer = Lexer::new(&[
            rule(TokenKind::Identifier, "你"),
            rule(TokenKind::Identifier, "你好"),
        ])
        .unwrap();

        assert_eq!(lexer.runner("你好").scan_one(), Some((6, 1)));

        assert_eq!(lexer.runner("你").scan_one(), Some((3, 0)));
    }

    #[test]
    fn test_scan_one_unicode_nonzero_cursor() {
        let lexer = Lexer::new(&[rule(TokenKind::Identifier, "你好")]).unwrap();

        let source = "世界你好!";
        let mut runner = lexer.runner(source);
        runner.cursor = 6;

        let (end, rule_id) = runner.scan_one().unwrap();

        assert_eq!(end, 12);
        assert_eq!(rule_id, 0);

        assert!(source.is_char_boundary(end));
        assert_eq!(&source[runner.cursor..end], "你好");

        assert_eq!(runner.cursor, 6);
    }

    #[test]
    fn test_scan_one_at_eof() {
        let lexer = Lexer::new(&[rule(TokenKind::Identifier, "[a-z]+")]).unwrap();

        let mut runner = lexer.runner("abc");
        runner.cursor = 3;

        assert_eq!(runner.scan_one(), None);
        assert_eq!(runner.cursor, 3);
    }

    // ==========================================
    // Lexer runtime and public API
    // ==========================================

    fn default_lexer() -> Lexer {
        Lexer::new(&[
            rule(TokenKind::KeywordInt, "int"),
            rule(TokenKind::Identifier, "[a-zA-Z_][a-zA-Z0-9_]*"),
            rule(TokenKind::Integer, "[0-9]+"),
            rule(TokenKind::Assign, "="),
            rule(TokenKind::Equal, "=="),
            rule(TokenKind::Plus, r"\+"),
            rule(TokenKind::Semicolon, ";"),
            LexerRule::new(TokenKind::Whitespace, r"[ \t\r\n]+", true).unwrap(),
        ])
        .unwrap()
    }

    #[test]
    fn test_tokenize_source() {
        let lexer = default_lexer();
        let source = "int count = 123;";

        let tokens: Vec<Token> = lexer.runner(source).collect::<Result<_, _>>().unwrap();

        let actual: Vec<_> = tokens
            .iter()
            .map(|token| (token.kind, &source[token.span.start..token.span.end]))
            .collect();

        assert_eq!(
            actual,
            vec![
                (TokenKind::KeywordInt, "int"),
                (TokenKind::Identifier, "count"),
                (TokenKind::Assign, "="),
                (TokenKind::Integer, "123"),
                (TokenKind::Semicolon, ";"),
            ]
        );
    }

    #[test]
    fn test_token_spans() {
        let lexer = default_lexer();

        let tokens: Vec<Token> = lexer
            .runner("int count = 123;")
            .collect::<Result<_, _>>()
            .unwrap();

        let spans: Vec<_> = tokens.iter().map(|token| token.span).collect();

        assert_eq!(
            spans,
            vec![
                Span { start: 0, end: 3 },
                Span { start: 4, end: 9 },
                Span { start: 10, end: 11 },
                Span { start: 12, end: 15 },
                Span { start: 15, end: 16 },
            ]
        );
    }

    #[test]
    fn test_runtime_longest_match_and_priority() {
        let lexer = default_lexer();

        let tokens: Vec<Token> = lexer
            .runner("int integer ===")
            .collect::<Result<_, _>>()
            .unwrap();

        let kinds: Vec<_> = tokens.iter().map(|token| token.kind).collect();

        assert_eq!(
            kinds,
            vec![
                TokenKind::KeywordInt,
                TokenKind::Identifier,
                TokenKind::Equal,
                TokenKind::Assign,
            ]
        );
    }

    #[test]
    fn test_runtime_backtracking() {
        let lexer = Lexer::new(&[
            rule(TokenKind::Identifier, "a"),
            rule(TokenKind::Identifier, "abbc"),
            rule(TokenKind::Identifier, "b"),
        ])
        .unwrap();

        let source = "abba";

        let tokens: Vec<Token> = lexer.runner(source).collect::<Result<_, _>>().unwrap();

        let lexemes: Vec<_> = tokens
            .iter()
            .map(|token| &source[token.span.start..token.span.end])
            .collect();

        assert_eq!(lexemes, vec!["a", "b", "b", "a"]);
    }

    #[test]
    fn test_skip_multiple_rules() {
        let lexer = Lexer::new(&[
            rule(TokenKind::Identifier, "[a-z]+"),
            LexerRule::new(TokenKind::Whitespace, " +", true).unwrap(),
            LexerRule::new(TokenKind::Whitespace, r"\n+", true).unwrap(),
        ])
        .unwrap();

        let tokens: Vec<Token> = lexer
            .runner("  \n  abc \n  def  \n")
            .collect::<Result<_, _>>()
            .unwrap();

        assert_eq!(tokens.len(), 2);
        assert_eq!(tokens[0].span, Span { start: 5, end: 8 });
        assert_eq!(tokens[1].span, Span { start: 12, end: 15 });
    }

    #[test]
    fn test_only_skipped_input() {
        let lexer = default_lexer();
        let mut runner = lexer.runner(" \t\n\r ");

        assert_eq!(runner.next_token(), Ok(None));
        assert_eq!(runner.cursor, runner.source.len());
    }

    #[test]
    fn test_runtime_empty_input() {
        let lexer = default_lexer();
        let mut runner = lexer.runner("");

        assert_eq!(runner.next_token(), Ok(None));
        assert_eq!(runner.next(), None);
        assert_eq!(runner.cursor, 0);
    }

    #[test]
    fn test_error_recovery() {
        let lexer = default_lexer();
        let mut runner = lexer.runner("int @123");

        assert_eq!(
            runner.next_token().unwrap().unwrap().kind,
            TokenKind::KeywordInt
        );

        assert_eq!(
            runner.next_token(),
            Err(LexerError::UnexpectedChar {
                ch: '@',
                span: Span { start: 4, end: 5 },
            })
        );

        assert_eq!(
            runner.next_token().unwrap().unwrap().kind,
            TokenKind::Integer
        );

        assert_eq!(runner.next_token(), Ok(None));
    }

    #[test]
    fn test_unicode_error_recovery() {
        let lexer = default_lexer();
        let mut runner = lexer.runner("a你b");

        let first = runner.next_token().unwrap().unwrap();

        assert_eq!(first.span, Span { start: 0, end: 1 });

        assert_eq!(
            runner.next_token(),
            Err(LexerError::UnexpectedChar {
                ch: '你',
                span: Span { start: 1, end: 4 },
            })
        );

        let last = runner.next_token().unwrap().unwrap();

        assert_eq!(last.span, Span { start: 4, end: 5 });
        assert_eq!(runner.next_token(), Ok(None));
    }

    #[test]
    fn test_unicode_token_spans() {
        let lexer = Lexer::new(&[
            rule(TokenKind::Identifier, "你好"),
            rule(TokenKind::Integer, "[0-9]+"),
        ])
        .unwrap();

        let tokens: Vec<Token> = lexer.runner("你好123").collect::<Result<_, _>>().unwrap();

        assert_eq!(tokens.len(), 2);
        assert_eq!(tokens[0].span, Span { start: 0, end: 6 });
        assert_eq!(tokens[1].span, Span { start: 6, end: 9 });
    }

    #[test]
    fn test_consecutive_errors() {
        let lexer = default_lexer();

        let results: Vec<_> = lexer.runner("@#123").collect();

        assert_eq!(results.len(), 3);

        assert_eq!(
            results[0],
            Err(LexerError::UnexpectedChar {
                ch: '@',
                span: Span { start: 0, end: 1 },
            })
        );

        assert_eq!(
            results[1],
            Err(LexerError::UnexpectedChar {
                ch: '#',
                span: Span { start: 1, end: 2 },
            })
        );

        assert_eq!(results[2].as_ref().unwrap().kind, TokenKind::Integer);
    }

    #[test]
    fn test_collect_short_circuit_and_resume() {
        let lexer = default_lexer();
        let mut runner = lexer.runner("int @123+456");

        let result: Result<Vec<Token>, LexerError> = runner.by_ref().collect();

        assert_eq!(
            result,
            Err(LexerError::UnexpectedChar {
                ch: '@',
                span: Span { start: 4, end: 5 },
            })
        );

        // The remaining source has not been consumed.
        assert_eq!(runner.cursor, 5);

        let remaining: Vec<Token> = runner.collect::<Result<_, _>>().unwrap();

        let kinds: Vec<_> = remaining.iter().map(|token| token.kind).collect();

        assert_eq!(
            kinds,
            vec![TokenKind::Integer, TokenKind::Plus, TokenKind::Integer,]
        );
    }

    #[test]
    fn test_fused_iterator() {
        fn assert_fused<I: std::iter::FusedIterator>(_: &I) {}

        let lexer = default_lexer();
        let mut runner = lexer.runner("int ");

        assert_fused(&runner);

        assert!(runner.next().unwrap().is_ok());

        for _ in 0..5 {
            assert_eq!(runner.next(), None);
        }
    }

    #[test]
    fn test_independent_runners() {
        let lexer = default_lexer();

        let mut first = lexer.runner("int x");
        let mut second = lexer.runner("123+456");

        assert_eq!(first.next().unwrap().unwrap().kind, TokenKind::KeywordInt);

        assert_eq!(second.next().unwrap().unwrap().kind, TokenKind::Integer);

        assert_eq!(first.next().unwrap().unwrap().kind, TokenKind::Identifier);

        assert_eq!(first.next(), None);

        assert_eq!(second.next().unwrap().unwrap().kind, TokenKind::Plus);

        assert_eq!(second.next().unwrap().unwrap().kind, TokenKind::Integer);

        assert_eq!(second.next(), None);
    }

    #[test]
    fn test_lexer_owns_compiled_rules() {
        let lexer = {
            let rules = vec![rule(TokenKind::Integer, "[0-9]+")];

            Lexer::new(&rules).unwrap()
        };

        // Original rules and their regex ASTs
        // have already been dropped.
        let token = lexer.runner("123").next().unwrap().unwrap();

        assert_eq!(token.kind, TokenKind::Integer);
        assert_eq!(token.span, Span { start: 0, end: 3 });
    }

    #[test]
    fn test_advance_to_valid() {
        let lexer = default_lexer();
        let mut runner = lexer.runner("abc123");

        assert_eq!(runner.advance_to(3), Ok(()));
        assert_eq!(runner.cursor(), 3);

        let token = runner.next().unwrap().unwrap();

        assert_eq!(token.kind, TokenKind::Integer);
        assert_eq!(token.span, Span { start: 3, end: 6 });
    }

    #[test]
    fn test_advance_to_backward() {
        let lexer = default_lexer();
        let mut runner = lexer.runner("abc123");

        runner.advance_to(3).unwrap();

        assert_eq!(runner.advance_to(2), Err(CursorError::Backward));

        assert_eq!(runner.cursor(), 3);
    }

    #[test]
    fn test_advance_to_out_of_bounds() {
        let lexer = default_lexer();
        let mut runner = lexer.runner("abc");

        assert_eq!(runner.advance_to(4), Err(CursorError::OutOfBounds));

        assert_eq!(runner.cursor(), 0);
    }

    #[test]
    fn test_advance_to_unicode_boundary() {
        let lexer = default_lexer();
        let mut runner = lexer.runner("a你b");

        runner.advance_to(1).unwrap();

        for end in [2, 3] {
            assert_eq!(runner.advance_to(end), Err(CursorError::NotCharBoundary));

            assert_eq!(runner.cursor(), 1);
        }

        assert_eq!(runner.advance_to(4), Ok(()));
        assert_eq!(runner.cursor(), 4);

        let token = runner.next().unwrap().unwrap();

        assert_eq!(token.span, Span { start: 4, end: 5 });
    }

    #[test]
    fn test_advance_to_eof() {
        let lexer = default_lexer();
        let mut runner = lexer.runner("abc");

        assert_eq!(runner.advance_to(0), Ok(()));
        assert_eq!(runner.advance_to(3), Ok(()));

        assert_eq!(runner.next(), None);

        assert_eq!(runner.advance_to(0), Err(CursorError::Backward));

        assert_eq!(runner.advance_to(3), Ok(()));
        assert_eq!(runner.next(), None);
    }
}
