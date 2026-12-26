use super::Lr0Automaton;
use crate::{
    automata::StateId,
    grammar::{ProductionId, Symbol},
};
use std::collections::{HashMap, hash_map::Entry};
use std::hash::Hash;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableStrategy {
    Lr0,
    Slr1,
}

/// EOF 是独立的 ACTION 列，文法仍可使用任意终结符（包括 '$'）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lookahead<T> {
    Terminal(T),
    Eof,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action<T, N> {
    Shift(StateId),
    Reduce(ProductionId<T, N>),
    Accept,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictKind {
    ShiftReduce,
    ReduceReduce,
    AcceptReduce,
}

/// 每个冲突单元格只记录一次，保留所有不同的候选动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict<T, N> {
    pub state: StateId,
    pub lookahead: Lookahead<T>,
    pub actions: Vec<Action<T, N>>,
}

impl<T, N> Conflict<T, N> {
    /// 一个单元格可能同时存在移进/归约和归约/归约冲突。
    pub fn kinds(&self) -> Vec<ConflictKind> {
        let mut kinds = Vec::new();
        let mut reductions = 0;
        for action in &self.actions {
            match action {
                Action::Shift(_) => kinds.push(ConflictKind::ShiftReduce),
                Action::Accept => kinds.push(ConflictKind::AcceptReduce),
                Action::Reduce(_) => reductions += 1,
            }
        }
        if reductions > 1 {
            kinds.push(ConflictKind::ReduceReduce);
        }
        kinds
    }
}

// 通常只有一个动作。仅在出现冲突时分配候选列表。
enum Cell<T, N> {
    Single(Action<T, N>),
    Conflict(usize),
}

struct Row<T, N> {
    actions: HashMap<Lookahead<T>, Cell<T, N>>,
    gotos: HashMap<N, StateId>,
}

/// 稀疏 ACTION/GOTO 表，状态号和产生式 ID 与输入的 LR(0) 自动机一致。
pub struct ParseTable<T, N> {
    strategy: TableStrategy,
    start: StateId,
    terminals: Vec<T>,
    // 按产生式 ID 索引，驱动只需要归约左部和弹栈长度。
    reductions: Vec<(N, usize)>,
    rows: Vec<Row<T, N>>,
    conflicts: Vec<Conflict<T, N>>,
}

impl<T: Clone + Eq + Hash, N: Clone + Eq + Hash> ParseTable<T, N> {
    pub fn new(automaton: &Lr0Automaton<'_, T, N>, strategy: TableStrategy) -> Self {
        let grammar = automaton.grammar();
        let analysis = (strategy == TableStrategy::Slr1).then(|| grammar.analyze());
        let mut table = Self {
            strategy,
            start: automaton.start(),
            terminals: grammar.terminals().to_vec(),
            reductions: grammar
                .productions()
                .map(|(_, rule)| (rule.lhs.clone(), rule.rhs.len()))
                .collect(),
            rows: Vec::with_capacity(automaton.state_count()),
            conflicts: Vec::new(),
        };

        for (state, set) in automaton.states() {
            table.rows.push(Row {
                actions: HashMap::new(),
                gotos: HashMap::new(),
            });
            // DFA 保证同一状态和符号只有一个目标，GOTO 无需冲突消解。
            for (symbol, target) in &set.transitions {
                match symbol {
                    Symbol::Terminal(t) => {
                        table.insert(
                            state,
                            Lookahead::Terminal(t.clone()),
                            Action::Shift(*target),
                        );
                    }
                    Symbol::Nonterminal(n) => {
                        table.rows[state].gotos.insert(n.clone(), *target);
                    }
                }
            }
            if automaton.is_accepting(state) {
                table.insert(state, Lookahead::Eof, Action::Accept);
            }

            // 两种策略仅在归约范围上不同。LR(0) 覆盖所有列，SLR(1) 只填 FOLLOW。
            for id in automaton.reductions(state) {
                let reduce = |t: &T| {
                    table.insert(state, Lookahead::Terminal(t.clone()), Action::Reduce(id));
                };
                let eof = if let Some(sets) = &analysis {
                    let lhs = &grammar.production(id).lhs;
                    let follow = sets.follow(lhs).expect("production has a defined lhs");
                    follow.terminals.iter().for_each(reduce);
                    follow.eof
                } else {
                    grammar.terminals().iter().for_each(reduce);
                    true
                };
                if eof {
                    table.insert(state, Lookahead::Eof, Action::Reduce(id));
                }
            }
        }
        table
    }

    fn insert(&mut self, state: StateId, lookahead: Lookahead<T>, action: Action<T, N>) {
        match self.rows[state].actions.entry(lookahead) {
            Entry::Vacant(cell) => {
                cell.insert(Cell::Single(action));
            }
            Entry::Occupied(mut cell) => match cell.get() {
                Cell::Single(previous) => {
                    if *previous == action {
                        return;
                    }
                    let index = self.conflicts.len();
                    self.conflicts.push(Conflict {
                        state,
                        lookahead: cell.key().clone(),
                        actions: vec![previous.clone(), action],
                    });
                    cell.insert(Cell::Conflict(index));
                }
                Cell::Conflict(index) => {
                    let actions = &mut self.conflicts[*index].actions;
                    if !actions.contains(&action) {
                        actions.push(action);
                    }
                }
            },
        }
    }
}

impl<T: Eq + Hash, N: Eq + Hash> ParseTable<T, N> {
    pub fn start(&self) -> StateId {
        self.start
    }

    pub(super) fn reduction(&self, id: ProductionId<T, N>) -> (&N, usize) {
        let (lhs, len) = &self.reductions[id.index()];
        (lhs, *len)
    }

    /// 当前 ACTION 行中非空的列，按文法顺序排列，EOF 在最后。
    pub fn expected(&self, state: StateId) -> Vec<Lookahead<T>>
    where
        T: Clone,
    {
        let Some(row) = self.rows.get(state) else {
            return Vec::new();
        };
        self.terminals
            .iter()
            .cloned()
            .map(Lookahead::Terminal)
            .chain(std::iter::once(Lookahead::Eof))
            .filter(|symbol| row.actions.contains_key(symbol))
            .collect()
    }

    pub fn strategy(&self) -> TableStrategy {
        self.strategy
    }

    pub fn state_count(&self) -> usize {
        self.rows.len()
    }

    /// 空单元格返回 Ok(None)，冲突返回全部候选动作，绝不隐式选择优先级。
    pub fn action(
        &self,
        state: StateId,
        lookahead: &Lookahead<T>,
    ) -> Result<Option<&Action<T, N>>, &Conflict<T, N>> {
        match self
            .rows
            .get(state)
            .and_then(|row| row.actions.get(lookahead))
        {
            None => Ok(None),
            Some(Cell::Single(action)) => Ok(Some(action)),
            Some(Cell::Conflict(index)) => Err(&self.conflicts[*index]),
        }
    }

    pub fn go_to(&self, state: StateId, nonterminal: &N) -> Option<StateId> {
        self.rows.get(state)?.gotos.get(nonterminal).copied()
    }

    /// 按填表时首次发现冲突的顺序返回，顺序不依赖哈希表遍历。
    pub fn conflicts(&self) -> &[Conflict<T, N>] {
        &self.conflicts
    }
}
