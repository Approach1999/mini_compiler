use super::{Action, Lookahead, ParseTable};
use crate::{automata::StateId, grammar::ProductionId};
use std::{convert::Infallible, hash::Hash};

/// 每次只提交一个操作。插入和弹栈后，驱动会重新处理当前真实输入。
#[derive(Debug, PartialEq, Eq)]
pub enum Recovery<T, P = ()> {
    /// 保留原始语法错误并停止解析。
    Abort,
    /// 丢弃一个真实输入，不执行移进动作。不能跳过 EOF。
    Skip,
    /// 弹出指定数量的语法符号及对应语义值。不能弹出初始状态。
    Pop(usize),
    /// 同步时同时回退并跳过一段真实输入（含当前符号，skip 至少为 1）。
    /// 跳过的符号不参与查表，避免在损坏的语句中途重新开始归约。
    Synchronize { pop: usize, skip: usize },
    /// 在当前输入之前移进一个合成符号，携带策略生成的附加数据。
    Insert(T, P),
}

/// 策略可自行收集诊断。恢复成功时，解析器返回正常的开始符号语义值。
/// 只有语法错误触发此接口，语义动作返回的错误直接传给调用者。
pub trait ErrorRecovery<T, N, P = (), V = ()> {
    /// 允许策略在查表前将上下文不允许的真实输入交给 recover。
    /// 例如错误占位符可用于操作数，但不能独立开始一条语句。合成符号不经过此检查。
    fn reject_lookahead(&self, _context: &RecoveryContext<'_, T, N, P, V>) -> bool {
        false
    }

    fn recover(&mut self, context: &RecoveryContext<'_, T, N, P, V>) -> Recovery<T, P>;

    /// 同一真实输入位置允许的连续修复次数，防止重复插入或弹栈后又归约回原状态。
    fn max_repairs_per_position(&self) -> usize {
        32
    }
}

impl<T, N, P, V, F> ErrorRecovery<T, N, P, V> for F
where
    F: FnMut(&RecoveryContext<'_, T, N, P, V>) -> Recovery<T, P>,
{
    fn recover(&mut self, context: &RecoveryContext<'_, T, N, P, V>) -> Recovery<T, P> {
        self(context)
    }
}

/// 当前错误的只读视图。states 比 values 多一个初始状态，栈顶在末尾。
#[non_exhaustive]
pub struct RecoveryContext<'a, T, N, P = (), V = ()> {
    pub table: &'a ParseTable<T, N>,
    pub states: &'a [StateId],
    pub values: &'a [V],
    pub lookahead: &'a Lookahead<T>,
    /// 仅在 EOF 时为 None。
    pub payload: Option<&'a P>,
    /// 已移进或跳过的真实输入数量，不包含合成符号。
    pub position: usize,
    /// 当前位置已提交的修复次数。
    pub repairs: usize,
}

impl<'a, T: Clone + Eq + Hash, N: Eq + Hash, P, V> RecoveryContext<'a, T, N, P, V> {
    pub fn expected(&self) -> Vec<Lookahead<T>> {
        self.table.expected(self.states[self.values.len()])
    }

    pub(super) fn unexpected<E>(&self) -> super::LrParseError<T, E> {
        super::LrParseError::Unexpected {
            state: self.states[self.values.len()],
            position: self.position,
            found: self.lookahead.clone(),
            expected: self.expected(),
        }
    }

    /// 复制当前状态栈。每个候选方案可以独立试探，不读取输入或调用语义动作。
    pub fn probe(&self) -> StateProbe<'a, T, N> {
        StateProbe::new(self.table, self.states)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeResult {
    Shifted,
    Accepted,
    Rejected,
}

/// 仅持有分析表和状态栈，支持连续试探多个终结符和 EOF。
pub struct StateProbe<'a, T, N> {
    table: &'a ParseTable<T, N>,
    states: Vec<StateId>,
}

impl<'a, T: Eq + Hash, N: Eq + Hash> StateProbe<'a, T, N> {
    pub(super) fn new(table: &'a ParseTable<T, N>, states: &[StateId]) -> Self {
        Self {
            table,
            states: states.to_vec(),
        }
    }

    pub fn states(&self) -> &[StateId] {
        &self.states
    }

    /// 越界时返回 false，保持试探栈不变。
    pub fn pop(&mut self, count: usize) -> bool {
        if count >= self.states.len() {
            return false;
        }
        self.states.truncate(self.states.len() - count);
        true
    }

    /// 执行当前符号触发的所有归约，直到移进、接受或出错。
    /// 失败前可能已发生归约，尝试其他候选时应从原上下文重新创建试探栈。
    pub fn step(&mut self, symbol: &Lookahead<T>) -> ProbeResult {
        advance(self.table, &mut self.states, symbol, |_, _| {
            Ok::<_, Infallible>(())
        })
        .unwrap()
    }
}

// 真实解析和试探共用同一个 ACTION/GOTO 循环。试探时归约回调为空。
pub(super) fn advance<T: Eq + Hash, N: Eq + Hash, E>(
    table: &ParseTable<T, N>,
    states: &mut Vec<StateId>,
    symbol: &Lookahead<T>,
    mut reduce: impl FnMut(ProductionId<T, N>, usize) -> Result<(), E>,
) -> Result<ProbeResult, E> {
    loop {
        let state = *states.last().expect("LR stack includes the initial state");
        match table.action(state, symbol) {
            Ok(Some(Action::Shift(next))) => {
                states.push(*next);
                return Ok(ProbeResult::Shifted);
            }
            Ok(Some(Action::Reduce(id))) => {
                let (lhs, len) = table.reduction(*id);
                let base = states.len() - 1 - len;
                let next = table
                    .go_to(states[base], lhs)
                    .expect("a reduction must have a GOTO from its base state");
                reduce(*id, base)?;
                states.truncate(base + 1);
                states.push(next);
            }
            Ok(Some(Action::Accept)) => return Ok(ProbeResult::Accepted),
            Ok(None) => return Ok(ProbeResult::Rejected),
            Err(_) => unreachable!("conflicted tables are rejected at construction"),
        }
    }
}
