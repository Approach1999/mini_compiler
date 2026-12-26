//! 通用上下文无关文法。空右部表示 ε，EOF 只出现在 FOLLOW 中。
//!
//! ```
//! use mini_compiler::grammar::{Grammar, Production, Symbol::{Terminal as T, Nonterminal as N}};
//!
//! // S → A b, A → a A | ε
//! let grammar = Grammar::new("S", [
//!     Production::new("S", [N("A"), T('b')]),
//!     Production::new("A", [T('a'), N("A")]),
//!     Production::new("A", []),
//! ]).unwrap();
//! let sets = grammar.analyze();
//! assert_eq!(sets.nullable(&"A"), Some(true));
//! assert!(sets.first(&"S").unwrap().terminals.contains(&'b'));
//! assert!(sets.follow(&"A").unwrap().terminals.contains(&'b'));
//! assert!(sets.follow(&"S").unwrap().eof);
//! ```

mod analysis;
pub use analysis::{FirstSet, FollowSet, GrammarAnalysis, TerminalSet};

use crate::arena::{Arena, Id};
use std::collections::HashMap;
use std::hash::Hash;

/// 可以直接作为 Nfa 和 Dfa 的字母表元素。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Symbol<T, N> {
    Terminal(T),
    Nonterminal(N),
}

pub type ProductionId<T, N> = Id<Production<T, N>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Production<T, N> {
    pub lhs: N,
    pub rhs: Vec<Symbol<T, N>>,
}

impl<T, N> Production<T, N> {
    pub fn new(lhs: N, rhs: impl Into<Vec<Symbol<T, N>>>) -> Self {
        Self {
            lhs,
            rhs: rhs.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GrammarError<N> {
    UndefinedStart(N),
    UndefinedNonterminal(N),
}

// 按首次出现顺序分配稠密下标，不要求符号实现 Ord 或提供整数编号。
struct Symbols<K> {
    values: Vec<K>,
    indices: HashMap<K, usize>,
}

impl<K: Eq + Hash + Clone> Symbols<K> {
    fn new() -> Self {
        Self {
            values: Vec::new(),
            indices: HashMap::new(),
        }
    }

    fn insert(&mut self, symbol: &K) {
        if !self.indices.contains_key(symbol) {
            self.indices.insert(symbol.clone(), self.values.len());
            self.values.push(symbol.clone());
        }
    }
}

/// 构造后只读。产生式 ID 与输入顺序一致，按左部索引便于构造 LR 闭包。
pub struct Grammar<T, N> {
    start: N,
    productions: Arena<Production<T, N>>,
    terminals: Symbols<T>,
    nonterminals: Symbols<N>,
    by_lhs: Vec<Vec<ProductionId<T, N>>>,
}

impl<T: Eq + Hash + Clone, N: Eq + Hash + Clone> Grammar<T, N> {
    pub fn new(
        start: N,
        rules: impl IntoIterator<Item = Production<T, N>>,
    ) -> Result<Self, GrammarError<N>> {
        let mut productions = Arena::new();
        let mut terminals = Symbols::new();
        let mut nonterminals = Symbols::new();
        for rule in rules {
            nonterminals.insert(&rule.lhs);
            productions.alloc(rule);
        }
        if !nonterminals.indices.contains_key(&start) {
            return Err(GrammarError::UndefinedStart(start));
        }

        // 收集完全部左部后再检查引用，允许前向引用和相互递归。
        let mut by_lhs = vec![Vec::new(); nonterminals.values.len()];
        for (id, rule) in productions.iter() {
            by_lhs[nonterminals.indices[&rule.lhs]].push(id);
            for symbol in &rule.rhs {
                match symbol {
                    Symbol::Terminal(t) => terminals.insert(t),
                    Symbol::Nonterminal(n) if !nonterminals.indices.contains_key(n) => {
                        return Err(GrammarError::UndefinedNonterminal(n.clone()));
                    }
                    Symbol::Nonterminal(_) => {}
                }
            }
        }
        Ok(Self {
            start,
            productions,
            terminals,
            nonterminals,
            by_lhs,
        })
    }

    pub fn analyze(&self) -> GrammarAnalysis<'_, T, N> {
        GrammarAnalysis::compute(self)
    }
}

impl<T, N> Grammar<T, N> {
    pub fn start(&self) -> &N {
        &self.start
    }

    pub fn terminals(&self) -> &[T] {
        &self.terminals.values
    }

    pub fn nonterminals(&self) -> &[N] {
        &self.nonterminals.values
    }

    pub fn productions(
        &self,
    ) -> impl ExactSizeIterator<Item = (ProductionId<T, N>, &Production<T, N>)> {
        self.productions.iter()
    }

    pub fn production(&self, id: ProductionId<T, N>) -> &Production<T, N> {
        &self.productions[id]
    }

    pub fn productions_for(&self, lhs: &N) -> &[ProductionId<T, N>]
    where
        N: Eq + Hash,
    {
        self.nonterminals
            .indices
            .get(lhs)
            .map_or(&[], |&i| &self.by_lhs[i])
    }
}
