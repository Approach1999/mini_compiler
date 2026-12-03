use std::collections::{HashMap, HashSet};

pub type StateId = usize;

#[derive(Debug)]
pub struct Dfa {
    // 状态数，规定从状态标识从0开始
    state_count: usize,

    // Σ 输入字母表
    alphabet: HashSet<char>,

    // transition 状态转换函数
    transitions: HashMap<(StateId, char), StateId>,

    // q0 初始状态
    start: StateId,

    // F 接受状态集合
    accepting: HashSet<StateId>,
}

#[derive(Debug)]
pub enum DfaError {
    InvalidStartState,
    InvalidAcceptingState,
    InvalidTransition,
    MissingTransition,
    TransitionCountOverflow,
}

impl Dfa {
    pub fn new(
        state_count: usize,
        alphabet: HashSet<char>,
        transitions: HashMap<(StateId, char), StateId>,
        start: StateId,
        accepting: HashSet<StateId>,
    ) -> Result<Self, DfaError> {
        if start >= state_count {
            return Err(DfaError::InvalidStartState);
        }

        for (&(origin, symbol), &target) in &transitions {
            if origin >= state_count || target >= state_count || !alphabet.contains(&symbol) {
                return Err(DfaError::InvalidTransition);
            }
        }

        for &id in &accepting {
            if id >= state_count {
                return Err(DfaError::InvalidAcceptingState);
            }
        }

        let expected = state_count
            .checked_mul(alphabet.len())
            .ok_or(DfaError::TransitionCountOverflow)?;

        if transitions.len() != expected {
            return Err(DfaError::MissingTransition);
        }

        Ok(Self {
            state_count,
            alphabet,
            transitions,
            start,
            accepting,
        })
    }

    pub fn transition(&self, state: StateId, symbol: char) -> Option<StateId> {
        self.transitions.get(&(state, symbol)).copied()
    }

    pub fn is_accepting(&self, state: StateId) -> bool {
        self.accepting.contains(&state)
    }

    pub fn recognize(&self, input: &str) -> bool {
        let mut runner = self.runner();

        for symbol in input.chars() {
            if runner.step(symbol).is_err() {
                return false;
            }
        }

        runner.is_accepting()
    }

    pub fn runner(&self) -> DfaRunner<'_> {
        DfaRunner {
            dfa: self,
            current_state: self.start,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum DfaRunError {
    InvalidSymbol(char),
}

pub struct DfaRunner<'a> {
    dfa: &'a Dfa,
    current_state: StateId,
}

impl<'a> DfaRunner<'a> {
    /// 如果状态转换失败，step() 返回错误，但不修改 Runner 的任何状态。
    /// 是否终止整个识别过程，由调用者决定。
    pub fn step(&mut self, symbol: char) -> Result<StateId, DfaRunError> {
        let next_state = self
            .dfa
            .transition(self.current_state, symbol)
            .ok_or(DfaRunError::InvalidSymbol(symbol))?;

        self.current_state = next_state;

        Ok(next_state)
    }

    pub fn current_state(&self) -> StateId {
        self.current_state
    }

    pub fn is_accepting(&self) -> bool {
        self.dfa.is_accepting(self.current_state)
    }

    pub fn reset(&mut self) {
        self.current_state = self.dfa.start
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 创建一个识别偶数个 1 的 DFA
    fn create_test_dfa() -> Dfa {
        Dfa::new(
            2,
            HashSet::from(['0', '1']),
            HashMap::from([((0, '0'), 0), ((0, '1'), 1), ((1, '0'), 1), ((1, '1'), 0)]),
            0,
            HashSet::from([0]),
        )
        .unwrap()
    }

    // ==============================
    // DFA 基础功能测试
    // ==============================

    #[test]
    fn test_transition() {
        let dfa = create_test_dfa();

        assert_eq!(dfa.transition(0, '0'), Some(0));
        assert_eq!(dfa.transition(0, '1'), Some(1));
        assert_eq!(dfa.transition(1, '0'), Some(1));
        assert_eq!(dfa.transition(1, '1'), Some(0));

        assert_eq!(dfa.transition(1, 'x'), None);
        assert_eq!(dfa.transition(5, '0'), None);
        assert_eq!(dfa.transition(5, 'x'), None);
    }

    #[test]
    fn test_is_accepting() {
        let dfa = create_test_dfa();

        assert!(dfa.is_accepting(0));
        assert!(!dfa.is_accepting(1));
        assert!(!dfa.is_accepting(5));
    }

    #[test]
    fn test_recognize() {
        let dfa = create_test_dfa();

        // 合法且接受
        assert!(dfa.recognize(""));
        assert!(dfa.recognize("0"));
        assert!(dfa.recognize("000"));
        assert!(dfa.recognize("11"));
        assert!(dfa.recognize("101"));
        assert!(dfa.recognize("1111"));

        // 合法但不接受
        assert!(!dfa.recognize("1"));
        assert!(!dfa.recognize("1011"));

        // 非法输入
        assert!(!dfa.recognize("x"));
        assert!(!dfa.recognize("10a1"));
        assert!(!dfa.recognize("11x"));
    }

    // ==============================
    // DfaRunner 测试
    // ==============================

    #[test]
    fn test_runner_initial_state() {
        let dfa = create_test_dfa();
        let runner = dfa.runner();

        assert_eq!(runner.current_state(), 0);
        assert!(runner.is_accepting());
    }

    #[test]
    fn test_runner_step() {
        let dfa = create_test_dfa();
        let mut runner = dfa.runner();

        assert_eq!(runner.step('1').unwrap(), 1);
        assert_eq!(runner.current_state(), 1);
        assert!(!runner.is_accepting());

        assert_eq!(runner.step('0').unwrap(), 1);
        assert!(!runner.is_accepting());

        assert_eq!(runner.step('1').unwrap(), 0);
        assert_eq!(runner.current_state(), 0);
        assert!(runner.is_accepting());
    }

    #[test]
    fn test_runner_invalid_symbol() {
        let dfa = create_test_dfa();
        let mut runner = dfa.runner();

        runner.step('1').unwrap();

        let previous_state = runner.current_state();

        assert!(matches!(
            runner.step('x'),
            Err(DfaRunError::InvalidSymbol('x'))
        ));

        // 验证失败原子性
        assert_eq!(runner.current_state(), previous_state);
        assert!(!runner.is_accepting());

        // 验证发生错误后仍然可以继续运行
        assert_eq!(runner.step('1').unwrap(), 0);
        assert!(runner.is_accepting());
    }

    #[test]
    fn test_runner_reset() {
        let dfa = create_test_dfa();
        let mut runner = dfa.runner();

        runner.step('1').unwrap();
        assert_eq!(runner.current_state(), 1);

        runner.reset();

        assert_eq!(runner.current_state(), 0);
        assert!(runner.is_accepting());

        // 重置之后仍能正常运行
        assert_eq!(runner.step('1').unwrap(), 1);
    }

    #[test]
    fn test_independent_runners() {
        let dfa = create_test_dfa();

        let mut runner1 = dfa.runner();
        let mut runner2 = dfa.runner();

        runner1.step('1').unwrap();

        assert_eq!(runner1.current_state(), 1);
        assert_eq!(runner2.current_state(), 0);

        runner2.step('1').unwrap();
        runner2.step('1').unwrap();

        assert_eq!(runner1.current_state(), 1);
        assert_eq!(runner2.current_state(), 0);

        runner1.reset();

        assert_eq!(runner1.current_state(), 0);
        assert_eq!(runner2.current_state(), 0);
    }

    // ==============================
    // DFA 构造函数与不变量测试
    // ==============================

    #[test]
    fn test_invalid_start_state() {
        let result = Dfa::new(
            1,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 0)]),
            1,
            HashSet::from([0]),
        );

        assert!(matches!(result, Err(DfaError::InvalidStartState)));
    }

    #[test]
    fn test_invalid_accepting_state() {
        let result = Dfa::new(
            1,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 0)]),
            0,
            HashSet::from([1]),
        );

        assert!(matches!(result, Err(DfaError::InvalidAcceptingState)));
    }

    #[test]
    fn test_invalid_transition_origin() {
        let result = Dfa::new(
            1,
            HashSet::from(['a']),
            HashMap::from([((1, 'a'), 0)]),
            0,
            HashSet::from([0]),
        );

        assert!(matches!(result, Err(DfaError::InvalidTransition)));
    }

    #[test]
    fn test_invalid_transition_target() {
        let result = Dfa::new(
            1,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 1)]),
            0,
            HashSet::from([0]),
        );

        assert!(matches!(result, Err(DfaError::InvalidTransition)));
    }

    #[test]
    fn test_invalid_transition_symbol() {
        let result = Dfa::new(
            1,
            HashSet::from(['a']),
            HashMap::from([((0, 'b'), 0)]),
            0,
            HashSet::from([0]),
        );

        assert!(matches!(result, Err(DfaError::InvalidTransition)));
    }

    #[test]
    fn test_missing_transition() {
        let result = Dfa::new(
            2,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 1)]),
            0,
            HashSet::from([1]),
        );

        assert!(matches!(result, Err(DfaError::MissingTransition)));
    }

    #[test]
    fn test_transition_count_overflow() {
        let result = Dfa::new(
            usize::MAX,
            HashSet::from(['a', 'b']),
            HashMap::new(),
            0,
            HashSet::from([0]),
        );

        assert!(matches!(result, Err(DfaError::TransitionCountOverflow)));
    }

    // ==============================
    // 边界情况测试
    // ==============================

    #[test]
    fn test_zero_states() {
        let result = Dfa::new(0, HashSet::from(['a']), HashMap::new(), 0, HashSet::new());

        assert!(matches!(result, Err(DfaError::InvalidStartState)));
    }

    #[test]
    fn test_empty_accepting_states() {
        let dfa = Dfa::new(
            1,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 0)]),
            0,
            HashSet::new(),
        )
        .unwrap();

        assert!(!dfa.recognize(""));
        assert!(!dfa.recognize("a"));
        assert!(!dfa.recognize("aaa"));
    }

    #[test]
    fn test_empty_alphabet() {
        let dfa = Dfa::new(1, HashSet::new(), HashMap::new(), 0, HashSet::from([0])).unwrap();

        assert!(dfa.recognize(""));
        assert!(!dfa.recognize("a"));
    }

    #[test]
    fn test_unreachable_state() {
        let dfa = Dfa::new(
            2,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 0), ((1, 'a'), 1)]),
            0,
            HashSet::from([1]),
        )
        .unwrap();

        // 不可达状态不会影响 DFA 的合法性
        assert!(!dfa.recognize(""));
        assert!(!dfa.recognize("aaa"));
    }
}
