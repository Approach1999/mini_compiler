use super::{Grammar, Symbol, Symbols};
use crate::bitset::BitSet;
use std::fmt;
use std::hash::Hash;

/// 只含终结符，使用文法自身的下标。在小文法中只需要一个 BitSet。
#[derive(Clone)]
pub struct TerminalSet<'g, T> {
    symbols: &'g Symbols<T>,
    blocks: Vec<BitSet>,
}

impl<T: fmt::Debug> fmt::Debug for TerminalSet<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

impl<'g, T> TerminalSet<'g, T> {
    fn empty(symbols: &'g Symbols<T>) -> Self {
        let count = symbols.values.len().div_ceil(BitSet::CAPACITY);
        Self {
            symbols,
            blocks: vec![BitSet::empty(); count],
        }
    }

    pub fn contains(&self, terminal: &T) -> bool
    where
        T: Eq + Hash,
    {
        self.symbols
            .indices
            .get(terminal)
            .is_some_and(|&i| self.blocks[i / BitSet::CAPACITY].contains(i % BitSet::CAPACITY))
    }

    pub fn len(&self) -> usize {
        self.blocks.iter().map(|block| block.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.iter().all(|block| block.is_empty())
    }

    /// 按终结符在文法中首次出现的顺序遍历。
    pub fn iter(&self) -> impl Iterator<Item = &'g T> + '_ {
        let symbols = self.symbols;
        self.blocks
            .iter()
            .copied()
            .enumerate()
            .flat_map(move |(i, block)| {
                block
                    .into_iter()
                    .map(move |bit| &symbols.values[i * BitSet::CAPACITY + bit])
            })
    }

    fn insert(&mut self, index: usize) {
        let block = &mut self.blocks[index / BitSet::CAPACITY];
        *block = block.with(index % BitSet::CAPACITY);
    }

    fn union_with(&mut self, other: &Self) -> bool {
        let mut changed = false;
        for (dst, &src) in self.blocks.iter_mut().zip(&other.blocks) {
            let new = dst.union(src);
            changed |= *dst != new;
            *dst = new;
        }
        changed
    }
}

#[derive(Debug, Clone)]
pub struct FirstSet<'g, T> {
    pub terminals: TerminalSet<'g, T>,
    /// ε ∈ FIRST(α)。
    pub nullable: bool,
}

#[derive(Debug, Clone)]
pub struct FollowSet<'g, T> {
    pub terminals: TerminalSet<'g, T>,
    /// $ ∈ FOLLOW(A)，与用户定义的所有终结符区分。
    pub eof: bool,
}

pub struct GrammarAnalysis<'g, T, N> {
    grammar: &'g Grammar<T, N>,
    first: Vec<FirstSet<'g, T>>,
    follow: Vec<FollowSet<'g, T>>,
}

impl<'g, T: Eq + Hash + Clone, N: Eq + Hash> GrammarAnalysis<'g, T, N> {
    pub(super) fn compute(grammar: &'g Grammar<T, N>) -> Self {
        let count = grammar.nonterminals().len();
        let empty = TerminalSet::empty(&grammar.terminals);
        let mut sets = Self {
            grammar,
            first: vec![
                FirstSet {
                    terminals: empty.clone(),
                    nullable: false
                };
                count
            ],
            follow: vec![
                FollowSet {
                    terminals: empty,
                    eof: false
                };
                count
            ],
        };
        sets.compute_first();
        sets.compute_follow();
        sets
    }

    pub fn nullable(&self, nonterminal: &N) -> Option<bool> {
        self.first(nonterminal).map(|set| set.nullable)
    }

    pub fn first(&self, nonterminal: &N) -> Option<&FirstSet<'g, T>> {
        let index = *self.grammar.nonterminals.indices.get(nonterminal)?;
        Some(&self.first[index])
    }

    pub fn follow(&self, nonterminal: &N) -> Option<&FollowSet<'g, T>> {
        let index = *self.grammar.nonterminals.indices.get(nonterminal)?;
        Some(&self.follow[index])
    }

    /// FIRST(α)，空序列可空。若序列包含文法外的符号则返回 None。
    pub fn first_of(&self, sequence: &[Symbol<T, N>]) -> Option<FirstSet<'g, T>> {
        if !sequence.iter().all(|symbol| match symbol {
            Symbol::Terminal(t) => self.grammar.terminals.indices.contains_key(t),
            Symbol::Nonterminal(n) => self.grammar.nonterminals.indices.contains_key(n),
        }) {
            return None;
        }
        let mut terminals = TerminalSet::empty(&self.grammar.terminals);
        let nullable = self.sequence_first(sequence, &mut terminals);
        Some(FirstSet {
            terminals,
            nullable,
        })
    }

    // 对已校验的符号序列，只扫描到第一个不可空的符号。
    fn sequence_first(&self, sequence: &[Symbol<T, N>], out: &mut TerminalSet<'g, T>) -> bool {
        for symbol in sequence {
            match symbol {
                Symbol::Terminal(t) => {
                    out.insert(self.grammar.terminals.indices[t]);
                    return false;
                }
                Symbol::Nonterminal(n) => {
                    let first = &self.first[self.grammar.nonterminals.indices[n]];
                    out.union_with(&first.terminals);
                    if !first.nullable {
                        return false;
                    }
                }
            }
        }
        true
    }

    // 同时求 Nullable 和 FIRST 的最小不动点，左递归和循环引用无需递归调用。
    fn compute_first(&mut self) {
        let mut rhs = TerminalSet::empty(&self.grammar.terminals);
        loop {
            let mut changed = false;
            for (_, rule) in self.grammar.productions() {
                rhs.blocks.fill(BitSet::empty());
                let nullable = self.sequence_first(&rule.rhs, &mut rhs);
                let lhs = &mut self.first[self.grammar.nonterminals.indices[&rule.lhs]];
                changed |= lhs.terminals.union_with(&rhs);
                changed |= nullable && !lhs.nullable;
                lhs.nullable |= nullable;
            }
            if !changed {
                break;
            }
        }
    }

    fn compute_follow(&mut self) {
        let indices = &self.grammar.nonterminals.indices;
        self.follow[indices[self.grammar.start()]].eof = true;
        let mut trailer = TerminalSet::empty(&self.grammar.terminals);
        loop {
            let mut changed = false;
            for (_, rule) in self.grammar.productions() {
                let lhs = &self.follow[indices[&rule.lhs]];
                trailer.blocks.copy_from_slice(&lhs.terminals.blocks);
                let mut eof = lhs.eof;

                // A → α B β：逆序扫描到 B 时，trailer 为 FIRST(β) 去掉 ε，
                // 若 β 可空则还包含 FOLLOW(A)。
                for symbol in rule.rhs.iter().rev() {
                    match symbol {
                        Symbol::Terminal(t) => {
                            trailer.blocks.fill(BitSet::empty());
                            trailer.insert(self.grammar.terminals.indices[t]);
                            eof = false;
                        }
                        Symbol::Nonterminal(n) => {
                            let index = indices[n];
                            let follow = &mut self.follow[index];
                            changed |= follow.terminals.union_with(&trailer);
                            changed |= eof && !follow.eof;
                            follow.eof |= eof;
                            let first = &self.first[index];
                            if !first.nullable {
                                trailer.blocks.fill(BitSet::empty());
                                eof = false;
                            }
                            trailer.union_with(&first.terminals);
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }
}
