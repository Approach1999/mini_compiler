//! MiniC 的 SLR(1) 入口。与递归下降解析器共用 Token、AST 和字符串驻留表。
//! 先尝试补充分隔符和缺失的表达式，再在当前块或顶层函数边界同步。

mod actions;
mod grammar;
mod recovery;

use super::{Expected, ParseError, ParseErrorKind, ParseResult, cursor::TokenCursor};
use crate::{
    grammar::Grammar,
    interner::StringInterner,
    lexer::token::{Token, TokenKind},
    lr::{Lookahead, Lr0Automaton, LrParseError, LrParser, ParseTable, TableStrategy},
    source::Span,
};
use actions::Actions;
pub use grammar::Nonterminal;
use recovery::MiniCRecovery;
use std::cell::{Cell, RefCell};
use std::sync::LazyLock;

static GRAMMAR: LazyLock<Grammar<TokenKind, Nonterminal>> = LazyLock::new(grammar::build);
static TABLE: LazyLock<ParseTable<TokenKind, Nonterminal>> = LazyLock::new(|| {
    let lr = Lr0Automaton::new(grammar()).expect("invalid MiniC item automaton");
    ParseTable::new(&lr, TableStrategy::Slr1)
});

/// 公开只读文法，便于查看 FIRST/FOLLOW、项目集和两种策略的冲突。
pub fn grammar() -> &'static Grammar<TokenKind, Nonterminal> {
    &GRAMMAR
}

pub fn table() -> &'static ParseTable<TokenKind, Nonterminal> {
    &TABLE
}

pub(in crate::minic) fn parse(
    source: &str,
    tokens: impl Iterator<Item = Token>,
    interner: &mut StringInterner,
) -> ParseResult {
    let parser = LrParser::new(table()).expect("MiniC SLR(1) table has conflicts");
    let mut actions = Actions::new(source, interner);
    // 同步策略只向前查看，实际消费仍由 LR 驱动完成。正常解析逐个读取 Token。
    let cursor = RefCell::new(TokenCursor::new(tokens));
    // 只在请求下一枚真实 Token 时推进位置，合成符号不影响 previous_end。
    let previous_end = Cell::new(0);
    let mut current = Span::empty(0);
    let input = std::iter::from_fn(|| {
        previous_end.set(current.end);
        let token = cursor.borrow_mut().bump()?;
        current = token.span;
        Some((token.kind, token.span))
    });
    let mut errors = Vec::new();
    let mut recovery = MiniCRecovery::new(source.len(), &previous_end, &cursor, &mut errors);
    match parser.parse_with_recovery(input, &mut actions, &mut recovery) {
        Ok(_) => {}
        Err(LrParseError::Semantic { error, .. }) => match error {},
        Err(LrParseError::Unexpected {
            found,
            mut expected,
            ..
        }) => {
            // LexerAdapter 已经记录词法错误，避免针对占位符重复报错。
            if found != Lookahead::Terminal(TokenKind::Error) {
                let found = token_kind(found);
                let span = if found.is_some() {
                    current
                } else {
                    Span::empty(source.len())
                };
                // Error 是内部占位符，不能作为用户可以输入的候选项。
                expected.retain(|t| *t != Lookahead::Terminal(TokenKind::Error));
                let kind = match expected.as_slice() {
                    [Lookahead::Terminal(t)] => ParseErrorKind::UnexpectedToken {
                        expected: Expected::Token(*t),
                        found,
                    },
                    _ => ParseErrorKind::UnexpectedOneOf {
                        expected: expected.into_iter().map(token_kind).collect(),
                        found,
                    },
                };
                errors.push(ParseError { kind, span });
            }
        }
    }
    ParseResult {
        ast: actions.ast,
        errors,
    }
}

fn token_kind(symbol: Lookahead<TokenKind>) -> Option<TokenKind> {
    match symbol {
        Lookahead::Terminal(t) => Some(t),
        Lookahead::Eof => None,
    }
}
