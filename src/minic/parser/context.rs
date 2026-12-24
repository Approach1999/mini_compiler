use std::ops::Bound;

use super::{op::Precedence, sets::EXPR_RECOVERY_BASE, token_set::TokenSet};

use crate::lexer::token::TokenKind;

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ExprContext {
    min_bp: Bound<Precedence>,
    recovery: TokenSet,
}

impl ExprContext {
    // 创建根表达式上下文
    pub(super) const fn root() -> Self {
        Self {
            min_bp: Bound::Unbounded,
            recovery: EXPR_RECOVERY_BASE,
        }
    }

    // 获取最低绑定能力
    pub(super) const fn min_bp(self) -> Bound<Precedence> {
        self.min_bp
    }

    // 获取恢复集合
    pub(super) const fn recovery(self) -> TokenSet {
        self.recovery
    }

    // 为操作数创建新的上下文
    // 更新最低绑定能力，继承恢复集合
    pub(super) const fn operand(self, min_bp: Bound<Precedence>) -> Self {
        Self { min_bp, ..self }
    }

    const fn nested(self, extra: TokenSet) -> Self {
        Self {
            min_bp: Bound::Unbounded,
            recovery: self.recovery.union(extra),
        }
    }

    // 分组
    pub(super) const fn grouped(self) -> Self {
        self.nested(TokenSet::singleton(TokenKind::RightParen))
    }

    // 函数实参
    pub(super) const fn argument(self) -> Self {
        self.nested(TokenSet::singleton(TokenKind::RightParen).with(TokenKind::Comma))
    }

    // 变量初始化
    pub(super) const fn initializer(self) -> Self {
        self.nested(TokenSet::singleton(TokenKind::Comma))
    }

    // 控制流条件
    pub(super) const fn condition(self) -> Self {
        self.nested(TokenSet::singleton(TokenKind::RightParen))
    }
}
