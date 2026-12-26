use super::Lr0Item;
use crate::{
    automata::{
        StateId,
        dfa::DfaError,
        nfa::{Nfa, NfaError},
    },
    grammar::{Grammar, ProductionId, Symbol},
};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

#[derive(Debug)]
pub enum Lr0BuildError {
    Nfa(NfaError),
    Dfa(DfaError),
}

/// 每个状态都是非空项目集，仅保留有定义的 GOTO 边。
#[derive(Debug, PartialEq, Eq)]
pub struct Lr0State<T, N> {
    pub items: Vec<Lr0Item<T, N>>,
    pub transitions: Vec<(Symbol<T, N>, StateId)>,
}

pub struct Lr0Automaton<'g, T, N> {
    grammar: &'g Grammar<T, N>,
    states: Vec<Lr0State<T, N>>,
}

impl<'g, T: Clone + Eq + Hash, N: Clone + Eq + Hash> Lr0Automaton<'g, T, N> {
    pub fn new(grammar: &'g Grammar<T, N>) -> Result<Self, Lr0BuildError> {
        // 每条产生式的项目连续编号，移过一个符号即转到下一个项目。
        let mut items = vec![Lr0Item::Start, Lr0Item::Accept];
        let mut offsets = Vec::with_capacity(grammar.productions().len());
        for (production, rule) in grammar.productions() {
            offsets.push(items.len());
            items.extend((0..=rule.rhs.len()).map(|dot| Lr0Item::Rule { production, dot }));
        }

        let mut edges = HashMap::new();
        let mut alphabet = HashSet::new();
        let mut symbols = Vec::new();
        for (id, item) in items.iter().enumerate() {
            let Some(symbol) = item.next_symbol(grammar) else {
                continue;
            };
            if let Symbol::Nonterminal(n) = &symbol {
                // A → α · B β 经 ε 到达所有 B → · γ。闭包由 NFA 负责。
                let starts = grammar
                    .productions_for(n)
                    .iter()
                    .map(|p| offsets[p.index()])
                    .collect();
                edges.insert((id, None), starts);
            }
            // 保留首次出现顺序，后续按此顺序导出转移。
            if alphabet.insert(symbol.clone()) {
                symbols.push(symbol.clone());
            }
            edges.insert((id, Some(symbol)), HashSet::from([id + 1]));
        }

        let nfa = Nfa::new(items.len(), alphabet, edges, 0, HashSet::from([1]))
            .map_err(Lr0BuildError::Nfa)?;
        let result = nfa.determinize().map_err(Lr0BuildError::Dfa)?;

        // 完全 DFA 补出的空集不属于规范族。不能做最小化，否则不同的归约项目会被合并。
        let mut subsets = Vec::new();
        for (raw, subset) in result.subsets.into_iter().enumerate() {
            if !subset.is_empty() {
                let mut ids: Vec<_> = subset.into_iter().collect();
                ids.sort_unstable();
                subsets.push((raw, ids));
            }
        }

        // 按项目编号序列排序，消除 HashSet 遍历顺序的影响。只有初态含第 0 号项目。
        subsets.sort_unstable_by(|a, b| a.1.cmp(&b.1));
        let mut remap = vec![None; result.dfa.state_count()];
        for (id, &(raw, _)) in subsets.iter().enumerate() {
            remap[raw] = Some(id);
        }

        let mut states = Vec::with_capacity(subsets.len());
        for (raw, ids) in subsets {
            let transitions = symbols
                .iter()
                .filter_map(|symbol| {
                    let target = result.dfa.transition(raw, symbol.clone())?;
                    let mapped = remap[target]?;
                    Some((symbol.clone(), mapped))
                })
                .collect();
            states.push(Lr0State {
                items: ids.into_iter().map(|id| items[id].clone()).collect(),
                transitions,
            });
        }
        Ok(Self { grammar, states })
    }
}

impl<T, N> Lr0Automaton<'_, T, N> {
    pub fn grammar(&self) -> &Grammar<T, N> {
        self.grammar
    }

    pub fn start(&self) -> StateId {
        0
    }

    pub fn state_count(&self) -> usize {
        self.states.len()
    }

    pub fn states(&self) -> impl ExactSizeIterator<Item = (StateId, &Lr0State<T, N>)> {
        self.states.iter().enumerate()
    }

    pub fn state(&self, id: StateId) -> &Lr0State<T, N> {
        &self.states[id]
    }

    pub fn transition(&self, state: StateId, symbol: &Symbol<T, N>) -> Option<StateId>
    where
        T: PartialEq,
        N: PartialEq,
    {
        self.states
            .get(state)?
            .transitions
            .iter()
            .find_map(|(s, target)| (s == symbol).then_some(*target))
    }

    /// 含有 S′ → S · 的状态在 EOF 上接受，仍可能有其他转移。
    pub fn is_accepting(&self, state: StateId) -> bool {
        self.state(state)
            .items
            .iter()
            .any(|item| matches!(item, Lr0Item::Accept))
    }

    /// 返回全部候选归约，保留潜在冲突。这里不应用 FOLLOW 过滤。
    pub fn reductions(&self, state: StateId) -> impl Iterator<Item = ProductionId<T, N>> + '_ {
        self.state(state)
            .items
            .iter()
            .filter_map(|item| match item {
                Lr0Item::Rule { production, .. } if item.is_complete(self.grammar) => {
                    Some(*production)
                }
                _ => None,
            })
    }
}
