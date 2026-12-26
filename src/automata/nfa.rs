use super::StateId;
use super::dfa::{Dfa, DfaError};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

#[derive(Debug)]
pub struct Nfa<S = char> {
    // Q：状态集合
    state_count: usize,
    // Σ：字母表
    alphabet: HashSet<S>,
    // δ：状态转换函数
    transitions: HashMap<(StateId, Option<S>), HashSet<StateId>>,
    // q0：初始状态
    start: StateId,
    // F：接受状态集合
    accepting: HashSet<StateId>,
}

pub struct DeterminizationResult<S = char> {
    pub dfa: Dfa<S>,
    pub subsets: Vec<HashSet<StateId>>,
}

#[derive(Debug)]
pub enum NfaError {
    InvalidStartState,
    InvalidAcceptingState,
    InvalidTransition,
}

impl Nfa<char> {
    pub fn recognize(&self, input: &str) -> bool {
        self.recognize_symbols(input.chars())
    }
}

impl<S: Eq + Hash> Nfa<S> {
    pub fn new(
        state_count: usize,
        alphabet: HashSet<S>,
        transitions: HashMap<(StateId, Option<S>), HashSet<StateId>>,
        start: StateId,
        accepting: HashSet<StateId>,
    ) -> Result<Self, NfaError> {
        if start >= state_count {
            return Err(NfaError::InvalidStartState);
        }

        for &id in &accepting {
            if id >= state_count {
                return Err(NfaError::InvalidAcceptingState);
            }
        }

        for ((origin, symbol), targets) in &transitions {
            if *origin >= state_count {
                return Err(NfaError::InvalidTransition);
            }

            for &state in targets {
                if state >= state_count {
                    return Err(NfaError::InvalidTransition);
                }
            }

            // None 表示 ε 转移，不属于输入字母表。
            if symbol.as_ref().is_some_and(|s| !alphabet.contains(s)) {
                return Err(NfaError::InvalidTransition);
            }
        }

        Ok(Self {
            state_count,
            alphabet,
            transitions,
            start,
            accepting,
        })
    }

    pub fn transition(&self, state: StateId, symbol: S) -> Option<&HashSet<StateId>> {
        self.transitions.get(&(state, Some(symbol)))
    }

    pub fn epsilon_transition(&self, state: StateId) -> Option<&HashSet<StateId>> {
        self.transitions.get(&(state, None))
    }

    pub fn is_accepting(&self, state: StateId) -> bool {
        self.accepting.contains(&state)
    }

    /// 计算states集合的空闭包
    fn epsilon_closure(&self, states: &HashSet<StateId>) -> HashSet<StateId> {
        let mut closure = states.clone();

        let mut stack: Vec<StateId> = states.iter().copied().collect();

        while let Some(state) = stack.pop() {
            if let Some(successors) = self.epsilon_transition(state) {
                for &successor in successors {
                    if closure.insert(successor) {
                        stack.push(successor);
                    }
                }
            }
        }

        closure
    }

    fn move_states(&self, states: &HashSet<StateId>, symbol: S) -> HashSet<StateId> {
        let mut res = HashSet::new();

        // 多个状态查询同一符号时复用键，避免为每个状态克隆符号。
        let mut key = (self.start, Some(symbol));
        for &state in states {
            key.0 = state;
            if let Some(targets) = self.transitions.get(&key) {
                res.extend(targets)
            }
        }

        res
    }

    pub fn runner(&self) -> NfaRunner<'_, S> {
        NfaRunner {
            nfa: self,
            current_states: self.epsilon_closure(&HashSet::from([self.start])),
        }
    }

    /// 识别符号序列，输入中出现字母表之外的符号时返回 false。
    pub fn recognize_symbols(&self, input: impl IntoIterator<Item = S>) -> bool {
        let mut runner = self.runner();

        for symbol in input {
            if runner.step(symbol).is_err() {
                return false;
            }
        }

        runner.is_accepting()
    }

    pub fn initial_states(&self) -> HashSet<StateId> {
        self.epsilon_closure(&HashSet::from([self.start]))
    }
}

impl<S: Eq + Hash + Clone> Nfa<S> {
    pub fn determinize(&self) -> Result<DeterminizationResult<S>, DfaError> {
        // NFA状态集合到DFA状态集合的映射
        let mut state_ids: HashMap<Vec<StateId>, StateId> = HashMap::new();

        // DFA状态集合到NFA状态集合的映射，vec下标充当DFA状态集合的编号
        let mut subsets: Vec<HashSet<StateId>> = Vec::new();

        // DFA状态转换函数
        let mut transitions = HashMap::new();

        // 终止状态集合
        let mut accepting: HashSet<StateId> = HashSet::new();

        // 1. 初始化DFA
        let initial_subset = self.epsilon_closure(&HashSet::from([self.start]));

        state_ids.insert(Self::canonicalize(&initial_subset), 0);
        subsets.push(initial_subset);

        let mut cursor = 0;

        // 2. 处理可达状态
        while cursor < subsets.len() {
            // 判断当前 DFA 状态是否为接受状态
            if !subsets[cursor].is_disjoint(&self.accepting) {
                accepting.insert(cursor);
            }

            for symbol in &self.alphabet {
                let targets = self.move_states(&subsets[cursor], symbol.clone());

                let next = self.epsilon_closure(&targets);
                let key = Self::canonicalize(&next);

                // 查找或分配目标状态编号
                let targets_id = if let Some(&id) = state_ids.get(&key) {
                    id
                } else {
                    let id = subsets.len();

                    state_ids.insert(key, id);
                    subsets.push(next);

                    id
                };

                // 记录状态转换
                transitions.insert((cursor, symbol.clone()), targets_id);
            }

            cursor += 1;
        }

        // 调用 Dfa::new() 构造并返回 DFA
        let dfa = Dfa::new(
            subsets.len(),
            self.alphabet.clone(),
            transitions,
            0,
            accepting,
        )?;

        Ok(DeterminizationResult { dfa, subsets })
    }

    /// 规范化 NFA状态集合
    fn canonicalize(states: &HashSet<StateId>) -> Vec<StateId> {
        let mut key: Vec<StateId> = states.iter().copied().collect();

        key.sort_unstable();

        key
    }

    pub fn to_dfa(&self) -> Result<Dfa<S>, DfaError> {
        Ok(self.determinize()?.dfa)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum NfaRunError<S = char> {
    InvalidSymbol(S),
}

pub struct NfaRunner<'a, S = char> {
    nfa: &'a Nfa<S>,
    current_states: HashSet<StateId>,
}

impl<S: Eq + Hash> NfaRunner<'_, S> {
    pub fn step(&mut self, symbol: S) -> Result<(), NfaRunError<S>> {
        if !self.nfa.alphabet.contains(&symbol) {
            return Err(NfaRunError::InvalidSymbol(symbol));
        }
        self.current_states = self
            .nfa
            .epsilon_closure(&self.nfa.move_states(self.current_states(), symbol));

        Ok(())
    }

    pub fn current_states(&self) -> &HashSet<StateId> {
        &self.current_states
    }

    pub fn is_accepting(&self) -> bool {
        !self.current_states.is_disjoint(&self.nfa.accepting)
    }

    pub fn reset(&mut self) {
        self.current_states = self.nfa.epsilon_closure(&HashSet::from([self.nfa.start]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // NFA recognizing the language ab*
    //
    // q0 --ε--> q1
    // q1 --ε--> q0
    // q0 --a--> q2
    // q1 --a--> q2
    // q2 --ε--> q3
    // q3 --ε--> q4
    // q4 --b--> q4
    //
    // Start: q0
    // Accepting: q4

    fn create_test_nfa() -> Nfa {
        Nfa::new(
            5,
            HashSet::from(['a', 'b']),
            HashMap::from([
                ((0, None), HashSet::from([1])),
                ((1, None), HashSet::from([0])),
                ((0, Some('a')), HashSet::from([2])),
                ((1, Some('a')), HashSet::from([2])),
                ((2, None), HashSet::from([3])),
                ((3, None), HashSet::from([4])),
                ((4, Some('b')), HashSet::from([4])),
            ]),
            0,
            HashSet::from([4]),
        )
        .unwrap()
    }

    // ==============================
    // Basic operations
    // ==============================

    #[test]
    fn test_transition() {
        let nfa = create_test_nfa();

        assert_eq!(nfa.transition(0, 'a'), Some(&HashSet::from([2])));

        assert_eq!(nfa.transition(4, 'b'), Some(&HashSet::from([4])));

        assert_eq!(nfa.transition(0, 'b'), None);
        assert_eq!(nfa.transition(0, 'x'), None);
        assert_eq!(nfa.transition(10, 'a'), None);
    }

    #[test]
    fn test_epsilon_transition() {
        let nfa = create_test_nfa();

        assert_eq!(nfa.epsilon_transition(0), Some(&HashSet::from([1])));

        assert_eq!(nfa.epsilon_transition(1), Some(&HashSet::from([0])));

        assert_eq!(nfa.epsilon_transition(4), None);
    }

    #[test]
    fn test_is_accepting() {
        let nfa = create_test_nfa();

        assert!(nfa.is_accepting(4));
        assert!(!nfa.is_accepting(0));
        assert!(!nfa.is_accepting(3));
        assert!(!nfa.is_accepting(10));
    }

    // ==============================
    // Epsilon closure and Move
    // ==============================

    #[test]
    fn test_epsilon_closure_cycle() {
        let nfa = create_test_nfa();

        // Must terminate despite the epsilon cycle.
        assert_eq!(
            nfa.epsilon_closure(&HashSet::from([0])),
            HashSet::from([0, 1])
        );
    }

    #[test]
    fn test_epsilon_closure_transitive() {
        let nfa = create_test_nfa();

        assert_eq!(
            nfa.epsilon_closure(&HashSet::from([2])),
            HashSet::from([2, 3, 4])
        );
    }

    #[test]
    fn test_epsilon_closure_multiple_states() {
        let nfa = create_test_nfa();

        assert_eq!(
            nfa.epsilon_closure(&HashSet::from([0, 2])),
            HashSet::from([0, 1, 2, 3, 4])
        );
    }

    #[test]
    fn test_epsilon_closure_empty() {
        let nfa = create_test_nfa();

        assert!(nfa.epsilon_closure(&HashSet::new()).is_empty());
    }

    #[test]
    fn test_epsilon_closure_idempotence() {
        let nfa = create_test_nfa();

        let closure = nfa.epsilon_closure(&HashSet::from([0, 2]));

        assert_eq!(nfa.epsilon_closure(&closure), closure);
    }

    #[test]
    fn test_move_states() {
        let nfa = create_test_nfa();

        // Duplicate targets must be merged.
        assert_eq!(
            nfa.move_states(&HashSet::from([0, 1]), 'a'),
            HashSet::from([2])
        );

        assert_eq!(
            nfa.move_states(&HashSet::from([4]), 'b'),
            HashSet::from([4])
        );

        assert!(nfa.move_states(&HashSet::from([0, 1]), 'b').is_empty());

        assert!(nfa.move_states(&HashSet::new(), 'a').is_empty());
    }

    // ==============================
    // NFA recognition
    // ==============================

    #[test]
    fn test_recognize() {
        let nfa = create_test_nfa();

        for input in ["a", "ab", "abb", "abbbbb"] {
            assert!(nfa.recognize(input), "input: {input:?}");
        }

        for input in ["", "b", "ba", "aa", "aba", "bbb", "x", "ax", "abx"] {
            assert!(!nfa.recognize(input), "input: {input:?}");
        }
    }

    #[test]
    fn test_recognize_empty_string() {
        let nfa = Nfa::new(
            3,
            HashSet::from(['a']),
            HashMap::from([
                ((0, None), HashSet::from([1])),
                ((1, None), HashSet::from([2])),
            ]),
            0,
            HashSet::from([2]),
        )
        .unwrap();

        // Acceptance through epsilon transitions alone.
        assert!(nfa.recognize(""));
        assert!(!nfa.recognize("a"));
    }

    // ==============================
    // NfaRunner
    // ==============================

    #[test]
    fn test_runner_initial_states() {
        let nfa = create_test_nfa();
        let runner = nfa.runner();

        assert_eq!(runner.current_states(), &HashSet::from([0, 1]));

        assert!(!runner.is_accepting());
    }

    #[test]
    fn test_runner_step() {
        let nfa = create_test_nfa();
        let mut runner = nfa.runner();

        runner.step('a').unwrap();

        assert_eq!(runner.current_states(), &HashSet::from([2, 3, 4]));

        assert!(runner.is_accepting());

        runner.step('b').unwrap();

        assert_eq!(runner.current_states(), &HashSet::from([4]));

        assert!(runner.is_accepting());
    }

    #[test]
    fn test_runner_invalid_symbol() {
        let nfa = create_test_nfa();
        let mut runner = nfa.runner();

        runner.step('a').unwrap();

        let previous_states = runner.current_states().clone();

        assert!(matches!(
            runner.step('x'),
            Err(NfaRunError::InvalidSymbol('x'))
        ));

        // Failure atomicity.
        assert_eq!(runner.current_states(), &previous_states);

        assert!(runner.is_accepting());

        // The runner remains usable after an error.
        runner.step('b').unwrap();
        assert!(runner.is_accepting());
    }

    #[test]
    fn test_runner_empty_states() {
        let nfa = create_test_nfa();
        let mut runner = nfa.runner();

        // Valid symbol, but no reachable target.
        assert!(runner.step('b').is_ok());

        assert!(runner.current_states().is_empty());
        assert!(!runner.is_accepting());

        // An empty state set cannot recover by consuming input.
        runner.step('a').unwrap();
        runner.step('b').unwrap();

        assert!(runner.current_states().is_empty());
        assert!(!runner.is_accepting());

        // Invalid input is still an error.
        assert!(runner.step('x').is_err());
    }

    #[test]
    fn test_runner_reset() {
        let nfa = create_test_nfa();
        let mut runner = nfa.runner();

        runner.step('a').unwrap();
        runner.step('b').unwrap();

        runner.reset();

        assert_eq!(runner.current_states(), &HashSet::from([0, 1]));

        assert!(!runner.is_accepting());

        runner.step('a').unwrap();
        assert!(runner.is_accepting());

        // Reset also works after reaching the empty set.
        runner.step('a').unwrap();
        assert!(runner.current_states().is_empty());

        runner.reset();

        assert_eq!(runner.current_states(), &HashSet::from([0, 1]));
    }

    #[test]
    fn test_independent_runners() {
        let nfa = create_test_nfa();

        let mut runner1 = nfa.runner();
        let mut runner2 = nfa.runner();

        runner1.step('a').unwrap();

        assert!(runner1.is_accepting());
        assert!(!runner2.is_accepting());

        assert_eq!(runner2.current_states(), &HashSet::from([0, 1]));

        runner2.step('b').unwrap();

        assert!(runner2.current_states().is_empty());
        assert!(runner1.is_accepting());

        runner1.reset();

        assert!(!runner1.is_accepting());
        assert!(runner2.current_states().is_empty());
    }

    // ==============================
    // Constructor validation
    // ==============================

    #[test]
    fn test_invalid_start_state() {
        let result = Nfa::new(1, HashSet::from(['a']), HashMap::new(), 1, HashSet::new());

        assert!(matches!(result, Err(NfaError::InvalidStartState)));
    }

    #[test]
    fn test_invalid_accepting_state() {
        let result = Nfa::new(
            1,
            HashSet::from(['a']),
            HashMap::new(),
            0,
            HashSet::from([1]),
        );

        assert!(matches!(result, Err(NfaError::InvalidAcceptingState)));
    }

    #[test]
    fn test_invalid_transition_origin() {
        let result = Nfa::new(
            1,
            HashSet::from(['a']),
            HashMap::from([((1, Some('a')), HashSet::from([0]))]),
            0,
            HashSet::new(),
        );

        assert!(matches!(result, Err(NfaError::InvalidTransition)));
    }

    #[test]
    fn test_invalid_transition_target() {
        let result = Nfa::new(
            1,
            HashSet::from(['a']),
            HashMap::from([((0, Some('a')), HashSet::from([1]))]),
            0,
            HashSet::new(),
        );

        assert!(matches!(result, Err(NfaError::InvalidTransition)));
    }

    #[test]
    fn test_invalid_transition_symbol() {
        let result = Nfa::new(
            1,
            HashSet::from(['a']),
            HashMap::from([((0, Some('b')), HashSet::from([0]))]),
            0,
            HashSet::new(),
        );

        assert!(matches!(result, Err(NfaError::InvalidTransition)));
    }

    #[test]
    fn test_invalid_epsilon_transition() {
        let result = Nfa::new(
            1,
            HashSet::from(['a']),
            HashMap::from([((0, None), HashSet::from([1]))]),
            0,
            HashSet::new(),
        );

        assert!(matches!(result, Err(NfaError::InvalidTransition)));
    }

    #[test]
    fn test_empty_transition_targets() {
        let nfa = Nfa::new(
            1,
            HashSet::from(['a']),
            HashMap::from([((0, Some('a')), HashSet::new())]),
            0,
            HashSet::from([0]),
        )
        .unwrap();

        assert!(nfa.recognize(""));
        assert!(!nfa.recognize("a"));
    }

    #[test]
    fn test_zero_states() {
        let result = Nfa::<char>::new(0, HashSet::new(), HashMap::new(), 0, HashSet::new());

        assert!(matches!(result, Err(NfaError::InvalidStartState)));
    }

    // ==============================
    // Subset construction
    // ==============================

    #[test]
    fn test_to_dfa() {
        let nfa = create_test_nfa();
        let dfa = nfa.to_dfa().unwrap();

        for input in ["a", "ab", "abb", "abbbb"] {
            assert!(dfa.recognize(input), "input: {input:?}");
        }

        for input in ["", "b", "aa", "ba", "aba", "x"] {
            assert!(!dfa.recognize(input), "input: {input:?}");
        }
    }

    #[test]
    fn test_to_dfa_accepting_state_mapping() {
        // NFA state 4 corresponds to DFA state 0.
        // This catches confusion between NFA and DFA state IDs.
        let nfa = Nfa::new(
            5,
            HashSet::from(['a']),
            HashMap::from([((4, Some('a')), HashSet::from([4]))]),
            4,
            HashSet::from([4]),
        )
        .unwrap();

        let dfa = nfa.to_dfa().unwrap();

        assert!(dfa.is_accepting(0));
        assert_eq!(dfa.transition(0, 'a'), Some(0));
        assert!(dfa.recognize(""));
        assert!(dfa.recognize("aaaa"));
    }

    #[test]
    fn test_to_dfa_dead_state() {
        let nfa = create_test_nfa();
        let dfa = nfa.to_dfa().unwrap();

        let dead = dfa.transition(0, 'b').unwrap();

        assert!(!dfa.is_accepting(dead));

        assert_eq!(dfa.transition(dead, 'a'), Some(dead));
        assert_eq!(dfa.transition(dead, 'b'), Some(dead));
    }

    #[test]
    fn test_to_dfa_empty_alphabet() {
        let nfa = Nfa::new(
            2,
            HashSet::new(),
            HashMap::from([((0, None), HashSet::from([1]))]),
            0,
            HashSet::from([1]),
        )
        .unwrap();

        let dfa = nfa.to_dfa().unwrap();

        assert!(dfa.recognize(""));
        assert!(!dfa.recognize("a"));
    }

    #[test]
    fn test_to_dfa_no_accepting_states() {
        let nfa = Nfa::new(
            1,
            HashSet::from(['a']),
            HashMap::from([((0, Some('a')), HashSet::from([0]))]),
            0,
            HashSet::new(),
        )
        .unwrap();

        let dfa = nfa.to_dfa().unwrap();

        assert!(!dfa.recognize(""));
        assert!(!dfa.recognize("a"));
        assert!(!dfa.recognize("aaa"));
    }

    #[test]
    fn test_canonicalize() {
        let a = HashSet::from([0, 1, 2]);
        let b = HashSet::from([2, 0, 1]);

        assert_eq!(Nfa::<char>::canonicalize(&a), Nfa::<char>::canonicalize(&b));

        assert_eq!(Nfa::<char>::canonicalize(&a), vec![0, 1, 2]);
    }

    // ==============================
    // Differential testing
    // ==============================

    #[test]
    fn test_nfa_dfa_equivalence() {
        let nfa = create_test_nfa();
        let dfa = nfa.to_dfa().unwrap();

        // Enumerate every string over {a, b}
        // with lengths from 0 to 10.
        for len in 0..=10 {
            for bits in 0..(1usize << len) {
                let input: String = (0..len)
                    .map(|i| if bits & (1usize << i) == 0 { 'a' } else { 'b' })
                    .collect();

                assert_eq!(
                    nfa.recognize(&input),
                    dfa.recognize(&input),
                    "NFA/DFA mismatch for input: {input:?}"
                );
            }
        }
    }

    #[test]
    fn test_determinization_initial_subset() {
        let nfa = Nfa::new(
            3,
            HashSet::from(['a']),
            HashMap::from([
                ((0, None), HashSet::from([1])),
                ((1, Some('a')), HashSet::from([2])),
            ]),
            0,
            HashSet::from([2]),
        )
        .unwrap();

        let result = nfa.determinize().unwrap();

        assert_eq!(result.subsets[0], HashSet::from([0, 1]));

        let target = result.dfa.transition(0, 'a').unwrap();

        assert_eq!(result.subsets[target], HashSet::from([2]));
    }

    #[test]
    fn test_determinization_accepting_mapping() {
        let nfa = Nfa::new(
            4,
            HashSet::from(['a', 'b']),
            HashMap::from([
                ((0, Some('a')), HashSet::from([1, 2])),
                ((0, Some('b')), HashSet::from([2, 3])),
            ]),
            0,
            HashSet::from([1, 3]),
        )
        .unwrap();

        let result = nfa.determinize().unwrap();

        for (state, subset) in result.subsets.iter().enumerate() {
            assert_eq!(
                result.dfa.is_accepting(state),
                !subset.is_disjoint(&nfa.accepting)
            );
        }

        let a = result.dfa.transition(0, 'a').unwrap();
        let b = result.dfa.transition(0, 'b').unwrap();

        assert_eq!(result.subsets[a], HashSet::from([1, 2]));
        assert_eq!(result.subsets[b], HashSet::from([2, 3]));
    }

    #[test]
    fn test_determinization_empty_subset() {
        let nfa = Nfa::new(
            2,
            HashSet::from(['a', 'b']),
            HashMap::from([((0, Some('a')), HashSet::from([1]))]),
            0,
            HashSet::from([1]),
        )
        .unwrap();

        let result = nfa.determinize().unwrap();

        let dead = result.dfa.transition(0, 'b').unwrap();

        assert!(result.subsets[dead].is_empty());
        assert!(!result.dfa.is_accepting(dead));

        for &symbol in &nfa.alphabet {
            assert_eq!(result.dfa.transition(dead, symbol), Some(dead));
        }
    }

    #[test]
    fn test_determinization_subset_uniqueness() {
        let nfa = Nfa::new(
            3,
            HashSet::from(['a', 'b']),
            HashMap::from([
                ((0, Some('a')), HashSet::from([1, 2])),
                ((0, Some('b')), HashSet::from([1, 2])),
            ]),
            0,
            HashSet::from([2]),
        )
        .unwrap();

        let result = nfa.determinize().unwrap();

        assert_eq!(result.dfa.transition(0, 'a'), result.dfa.transition(0, 'b'));

        for i in 0..result.subsets.len() {
            for j in i + 1..result.subsets.len() {
                assert_ne!(result.subsets[i], result.subsets[j]);
            }
        }
    }

    #[test]
    fn test_determinization_transition_mapping() {
        let nfa = Nfa::new(
            4,
            HashSet::from(['a', 'b']),
            HashMap::from([
                ((0, None), HashSet::from([1])),
                ((1, Some('a')), HashSet::from([1, 2])),
                ((2, None), HashSet::from([3])),
                ((3, Some('b')), HashSet::from([1])),
            ]),
            0,
            HashSet::from([3]),
        )
        .unwrap();

        let result = nfa.determinize().unwrap();

        for (state, subset) in result.subsets.iter().enumerate() {
            for &symbol in &nfa.alphabet {
                let moved = nfa.move_states(subset, symbol);
                let expected = nfa.epsilon_closure(&moved);

                let target = result.dfa.transition(state, symbol).unwrap();

                assert_eq!(
                    result.subsets[target], expected,
                    "Incorrect subset transition: state={state}, symbol={symbol}"
                );
            }
        }
    }
}
