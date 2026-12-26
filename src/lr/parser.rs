use super::{
    Conflict, ErrorRecovery, Lookahead, ParseTable, ProbeResult, Recovery, RecoveryContext,
    StateProbe, recovery::advance,
};
use crate::{automata::StateId, grammar::ProductionId};
use std::{convert::Infallible, hash::Hash};

/// 归约右部的语义值，按产生式从左到右排列。直接从栈中移出，无需克隆或另建 Vec。
pub type Rhs<'a, V> = std::vec::Drain<'a, V>;

/// 终结符 T 用于查表，Payload 可携带原始 Token、Span 或字面量。
/// 语义动作可以持有自己的 AST、Arena 或字符串驻留表。
pub trait SemanticActions<T, N> {
    type Payload;
    type Value;
    type Error;

    fn shift(&mut self, terminal: T, payload: Self::Payload) -> Result<Self::Value, Self::Error>;

    /// ε 产生式的 rhs 为空。拓广产生式只触发接受，不触发归约。
    fn reduce(
        &mut self,
        production: ProductionId<T, N>,
        rhs: Rhs<'_, Self::Value>,
    ) -> Result<Self::Value, Self::Error>;
}

/// position 是已移进或跳过的真实符号数，合成符号不计入。EOF 对应输入长度。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LrParseError<T, E = Infallible> {
    Unexpected {
        state: StateId,
        position: usize,
        found: Lookahead<T>,
        expected: Vec<Lookahead<T>>,
    },
    Semantic {
        position: usize,
        error: E,
    },
}

/// 驱动只借用无冲突分析表，每次解析单独维护状态栈与语义栈。
pub struct LrParser<'a, T, N> {
    table: &'a ParseTable<T, N>,
}

impl<'a, T: Eq + Hash + Clone, N: Eq + Hash> LrParser<'a, T, N> {
    pub fn new(table: &'a ParseTable<T, N>) -> Result<Self, &'a [Conflict<T, N>]> {
        if table.conflicts().is_empty() {
            Ok(Self { table })
        } else {
            Err(table.conflicts())
        }
    }

    /// 仅做语法识别。输入结束后自动使用 EOF，不需要调用者添加哨兵。
    pub fn parse(&self, input: impl IntoIterator<Item = T>) -> Result<(), LrParseError<T>> {
        self.parse_with(input.into_iter().map(|t| (t, ())), &mut Recognize)
    }

    /// 每个输入元素为 (终结符, 附加数据)。接受时返回开始符号对应的语义值。
    /// 遇到第一个错误即停止，调用方已执行的语义动作不会回滚。
    pub fn parse_with<A: SemanticActions<T, N>>(
        &self,
        input: impl IntoIterator<Item = (T, A::Payload)>,
        actions: &mut A,
    ) -> Result<A::Value, LrParseError<T, A::Error>> {
        self.parse_with_recovery(input, actions, &mut Stop)
    }

    /// 从分析表的初始状态开始试探，不消费真实输入。
    pub fn probe(&self) -> StateProbe<'a, T, N> {
        StateProbe::new(self.table, &[self.table.start()])
    }

    /// 仅做语法识别，允许策略在错误位置修复输入或回退。
    pub fn parse_recovering(
        &self,
        input: impl IntoIterator<Item = T>,
        recovery: &mut impl ErrorRecovery<T, N>,
    ) -> Result<(), LrParseError<T>> {
        self.parse_with_recovery(input.into_iter().map(|t| (t, ())), &mut Recognize, recovery)
    }

    /// 带语义动作的可恢复解析。无效的修复或耗尽修复次数时返回当前语法错误。
    /// 回退只丢弃栈上的值，不会撤销已写入外部 AST、驻留表等的副作用。
    pub fn parse_with_recovery<A: SemanticActions<T, N>>(
        &self,
        input: impl IntoIterator<Item = (T, A::Payload)>,
        actions: &mut A,
        recovery: &mut impl ErrorRecovery<T, N, A::Payload, A::Value>,
    ) -> Result<A::Value, LrParseError<T, A::Error>> {
        let mut input = input.into_iter();
        let mut position = 0;
        let mut states = vec![self.table.start()];
        let mut values = Vec::new();

        loop {
            let (lookahead, payload) = match input.next() {
                Some((t, payload)) => (Lookahead::Terminal(t), Some(payload)),
                None => (Lookahead::Eof, None),
            };
            let semantic_error = |error| LrParseError::Semantic { position, error };
            let mut repairs = 0;
            let mut inserted = None;
            loop {
                debug_assert_eq!(states.len(), values.len() + 1);
                let symbol = match &inserted {
                    Some((symbol, _)) => symbol,
                    None => &lookahead,
                };
                let before = RecoveryContext {
                    table: self.table,
                    states: &states,
                    values: &values,
                    lookahead: &lookahead,
                    payload: payload.as_ref(),
                    position,
                    repairs,
                };
                let outcome = if inserted.is_none() && recovery.reject_lookahead(&before) {
                    ProbeResult::Rejected
                } else {
                    advance(self.table, &mut states, symbol, |id, base| {
                        let value = actions.reduce(id, values.drain(base..))?;
                        values.push(value);
                        Ok(())
                    })
                    .map_err(semantic_error)?
                };
                match outcome {
                    ProbeResult::Shifted => {
                        if let Some((Lookahead::Terminal(t), data)) = inserted.take() {
                            values.push(actions.shift(t, data).map_err(semantic_error)?);
                            continue;
                        }
                        let (Lookahead::Terminal(t), Some(data)) = (lookahead, payload) else {
                            unreachable!("EOF has no shift transition")
                        };
                        values.push(actions.shift(t, data).map_err(semantic_error)?);
                        break;
                    }
                    ProbeResult::Accepted => {
                        debug_assert!(matches!(lookahead, Lookahead::Eof));
                        debug_assert_eq!(values.len(), 1);
                        return Ok(values.pop().expect("accepted start symbol"));
                    }
                    ProbeResult::Rejected => {}
                }

                // advance 在发现空表项前可能已归约，需要重新借用两个栈。
                let context = RecoveryContext {
                    states: &states,
                    values: &values,
                    table: self.table,
                    lookahead: &lookahead,
                    payload: payload.as_ref(),
                    position,
                    repairs,
                };
                let decision = if repairs < recovery.max_repairs_per_position() {
                    recovery.recover(&context)
                } else {
                    Recovery::Abort
                };
                match decision {
                    Recovery::Skip if payload.is_some() => break,
                    Recovery::Synchronize { pop, skip }
                        if pop <= values.len() && skip > 0 && payload.is_some() =>
                    {
                        // 当前向前看符号已取出，外层循环会为它推进一次 position。
                        for _ in 1..skip {
                            if input.next().is_none() {
                                return Err(context.unexpected());
                            }
                        }
                        position += skip - 1;
                        values.truncate(values.len() - pop);
                        states.truncate(values.len() + 1);
                        break;
                    }
                    Recovery::Pop(n) if n != 0 && n <= values.len() => {
                        values.truncate(values.len() - n);
                        states.truncate(values.len() + 1);
                    }
                    Recovery::Insert(t, data) => {
                        // 先验证能完整移进，再执行真正的归约及其语义动作。
                        let synthetic = Lookahead::Terminal(t);
                        if context.probe().step(&synthetic) != ProbeResult::Shifted {
                            return Err(context.unexpected());
                        }
                        inserted = Some((synthetic, data));
                    }
                    _ => return Err(context.unexpected()),
                }
                repairs += 1;
            }
            // 只有移进或跳过真实输入才推进位置，并重置修复预算。
            position += 1;
        }
    }
}

struct Stop;

impl<T, N, P, V> ErrorRecovery<T, N, P, V> for Stop {
    fn recover(&mut self, _: &RecoveryContext<'_, T, N, P, V>) -> Recovery<T, P> {
        Recovery::Abort
    }
}

struct Recognize;

impl<T, N> SemanticActions<T, N> for Recognize {
    type Payload = ();
    type Value = ();
    type Error = Infallible;

    fn shift(&mut self, _: T, _: ()) -> Result<(), Infallible> {
        Ok(())
    }

    fn reduce(&mut self, _: ProductionId<T, N>, _: Rhs<'_, ()>) -> Result<(), Infallible> {
        Ok(())
    }
}
