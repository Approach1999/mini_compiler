use crate::{
    lexer::token::TokenKind::{self, *},
    minic::parser::{expr::PrimaryKind, op::PrefixOp, token_set::TokenSet, ty::classify_type},
};

macro_rules! token_set_from {
    ($classifier:path) => {{
        let mut set = TokenSet::empty();
        let mut i = 0;

        while i < TokenKind::COUNT {
            let kind = TokenKind::ALL[i];

            if $classifier(kind).is_some() {
                set = set.with(kind);
            }

            i += 1;
        }

        set
    }};
}

// ==================== 基础集合 ====================

const PRIMARY_FIRST: TokenSet = token_set_from!(PrimaryKind::from_token);

const PREFIX_FIRST: TokenSet = token_set_from!(PrefixOp::from_token);

pub(super) const TYPE_FIRST: TokenSet = token_set_from!(classify_type);

// ==================== 表达式 ====================

pub(super) const EXPR_FIRST: TokenSet = PRIMARY_FIRST.union(PREFIX_FIRST);

pub(super) const EXPR_STMT_FIRST: TokenSet = EXPR_FIRST.with(Semicolon);

// ==================== 语句 ====================

pub(super) const CONTROL_FLOW_FIRST: TokenSet = TokenSet::empty()
    .with(KeywordIf)
    .with(KeywordWhile)
    .with(KeywordReturn);

pub(super) const STMT_FIRST: TokenSet = CONTROL_FLOW_FIRST
    .union(TYPE_FIRST)
    .union(EXPR_STMT_FIRST)
    .with(LeftBrace);

// ==================== 错误恢复 ====================

pub(super) const STMT_SYNC_START: TokenSet = CONTROL_FLOW_FIRST.union(TYPE_FIRST).with(LeftBrace);

pub(super) const EXPR_RECOVERY_BASE: TokenSet = STMT_SYNC_START.with(Semicolon).with(RightBrace);

pub(super) const SEMICOLON_RECOVERY: TokenSet = STMT_SYNC_START.with(RightBrace);

pub(super) const CONDITION_RECOVERY: TokenSet = TokenSet::singleton(LeftBrace);

pub(super) const PARAMETER_LIST_RECOVERY: TokenSet = TokenSet::singleton(LeftBrace);
