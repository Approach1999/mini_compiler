use crate::regex::parser::{ParseError, parse};
use crate::{lexer::token::TokenKind, regex::ast::Regex};
pub type RuleId = usize;

/// 构建自动机用 结构体
#[derive(Debug, Clone)]
pub struct LexerRule {
    pub kind: TokenKind,
    pub regex: Regex,
    pub skip: bool,
}

impl LexerRule {
    pub fn new(kind: TokenKind, pattern: &str, skip: bool) -> Result<Self, ParseError> {
        Ok(Self {
            kind,
            regex: parse(pattern)?,
            skip,
        })
    }
}
