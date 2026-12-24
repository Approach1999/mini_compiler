use std::iter::Map;

use crate::{
    bitset::{BitSet, BitSetIter},
    lexer::token::TokenKind,
};

const _: () = {
    assert!(
        TokenKind::COUNT <= BitSet::CAPACITY,
        "TokenKind Count exceeds BitSet Capacity"
    );
};

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(super) struct TokenSet(BitSet);

impl TokenSet {
    pub(super) const fn empty() -> Self {
        Self(BitSet::empty())
    }

    pub(super) const fn singleton(kind: TokenKind) -> Self {
        Self(BitSet::singleton(kind.index()))
    }

    pub(super) const fn with(self, kind: TokenKind) -> Self {
        Self(self.0.with(kind.index()))
    }

    pub(super) const fn without(self, kind: TokenKind) -> Self {
        Self(self.0.without(kind.index()))
    }

    pub(super) const fn contains(self, kind: TokenKind) -> bool {
        self.0.contains(kind.index())
    }

    pub(super) const fn is_empty(self) -> bool {
        self.0.is_empty()
    }

    pub(super) const fn len(self) -> usize {
        self.0.len()
    }

    pub(super) const fn union(self, other: Self) -> Self {
        Self(self.0.union(other.0))
    }

    pub(super) const fn intersection(self, other: Self) -> Self {
        Self(self.0.intersection(other.0))
    }

    pub(super) const fn difference(self, other: Self) -> Self {
        Self(self.0.difference(other.0))
    }
}

impl IntoIterator for TokenSet {
    type Item = TokenKind;
    type IntoIter = Map<BitSetIter, fn(usize) -> TokenKind>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter().map(|index| {
            TokenKind::from_index(index).expect("TokenSet contains an invalid token index")
        })
    }
}
