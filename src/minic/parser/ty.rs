use crate::{lexer::token::TokenKind, minic::ast::TypeKind};

pub(super) const fn classify_type(kind: TokenKind) -> Option<TypeKind> {
    match kind {
        TokenKind::KeywordInt => Some(TypeKind::Int),
        TokenKind::KeywordVoid => Some(TypeKind::Void),
        _ => None,
    }
}
