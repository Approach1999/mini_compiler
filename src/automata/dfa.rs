pub use super::StateId;
use std::collections::{HashMap, HashSet};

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

    /// 划分DFA，以供最小化
    fn refine_partition(&self, state_to_group: &[usize]) -> (Vec<usize>, usize) {
        let mut new_state_to_group = vec![0; self.state_count];

        let mut signatures: HashMap<Vec<usize>, usize> = HashMap::new();

        for state in 0..self.state_count {
            // 1. 构造当前状态的特征向量
            let mut signature = Vec::new();
            signature.push(state_to_group[state]);

            for &symbol in &self.alphabet {
                let target = self.transition(state, symbol).unwrap();
                signature.push(state_to_group[target]);
            }
            // 2. 查询或分配新组号
            let new_group = if let Some(&id) = signatures.get(&signature) {
                id
            } else {
                let id = signatures.len();
                signatures.insert(signature, id);
                id
            };
            // 3. 将新组号写入 new_state_to_group
            new_state_to_group[state] = new_group;
        }

        (new_state_to_group, signatures.len())
    }

    /// 构造可达状态集
    fn reachable_states(&self) -> HashSet<StateId> {
        let mut res = HashSet::from([self.start]); // 不要遗漏初始状态
        let mut stack = vec![self.start];

        while let Some(state) = stack.pop() {
            for &symbol in &self.alphabet {
                let target = self.transition(state, symbol).unwrap();

                if res.insert(target) {
                    stack.push(target);
                }
            }
        }

        res
    }

    /// 去除不可达状态
    pub fn remove_unreachable(&self) -> Result<Dfa, DfaError> {
        let reachable = self.reachable_states();

        let mut old_to_new: Vec<Option<StateId>> = vec![None; self.state_count];

        let mut next_id = 0;

        // 1. 重新分配状态编号
        for state in 0..self.state_count {
            if reachable.contains(&state) {
                old_to_new[state] = Some(next_id);
                next_id += 1;
            }
        }

        let mut transitions = HashMap::new();
        let mut accepting = HashSet::new();

        // 2. 重建状态转换函数
        for (&(origin, symbol), &target) in &self.transitions {
            if let Some(new_origin) = old_to_new[origin] {
                let new_target = old_to_new[target].unwrap();

                transitions.insert((new_origin, symbol), new_target);
            }
        }

        // 3. 重建接受状态集合
        for &state in &self.accepting {
            if let Some(new_state) = old_to_new[state] {
                accepting.insert(new_state);
            }
        }

        // 4. 构造 DFA
        Dfa::new(
            reachable.len(),
            self.alphabet.clone(),
            transitions,
            old_to_new[self.start].unwrap(),
            accepting,
        )
    }

    /// 合并划分后的DFA
    fn rebuild_from_partition(
        &self,
        state_to_group: &[usize],
        group_count: usize,
    ) -> Result<Dfa, DfaError> {
        let mut transitions = HashMap::new();

        for (&(origin, symbol), &target) in &self.transitions {
            transitions.insert((state_to_group[origin], symbol), state_to_group[target]);
        }

        let accepting = self
            .accepting
            .iter()
            .map(|&state| state_to_group[state])
            .collect::<HashSet<_>>();

        Dfa::new(
            group_count,
            self.alphabet.clone(),
            transitions,
            state_to_group[self.start],
            accepting,
        )
    }

    /// 最小化DFA
    pub fn minimize(&self) -> Result<Dfa, DfaError> {
        // 1. 删除不可达状态
        let dfa = self.remove_unreachable()?;

        // 2. 初始化状态划分
        let mut state_to_group = vec![0; dfa.state_count];

        for &state in &dfa.accepting {
            state_to_group[state] = 1;
        }

        let mut group_count = if dfa.accepting.is_empty() || dfa.accepting.len() == dfa.state_count
        {
            1
        } else {
            2
        };

        // 3. 反复细化，直到划分稳定
        loop {
            let (new_partition, new_group_count) = dfa.refine_partition(&state_to_group);

            state_to_group = new_partition;

            if group_count == new_group_count {
                break;
            }

            group_count = new_group_count;
        }

        // 4. 根据最终划分重建 DFA
        dfa.rebuild_from_partition(&state_to_group, group_count)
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

    // ==========================================
    // DFA minimization: test helpers
    // ==========================================

    // Construct a DFA over the alphabet {'a', 'b'}.
    // Each row represents the transitions for one state.
    fn binary_dfa(rows: &[[StateId; 2]], start: StateId, accepting: &[StateId]) -> Dfa {
        let mut transitions = HashMap::new();

        for (state, row) in rows.iter().enumerate() {
            transitions.insert((state, 'a'), row[0]);
            transitions.insert((state, 'b'), row[1]);
        }

        Dfa::new(
            rows.len(),
            HashSet::from(['a', 'b']),
            transitions,
            start,
            accepting.iter().copied().collect(),
        )
        .unwrap()
    }

    // Determine whether two states recognize the same language.
    // Explore the product of two DFAs.
    fn equivalent_from(left: &Dfa, p: StateId, right: &Dfa, q: StateId) -> bool {
        assert_eq!(left.alphabet, right.alphabet);

        let mut visited = HashSet::from([(p, q)]);
        let mut stack = vec![(p, q)];

        while let Some((p, q)) = stack.pop() {
            if left.is_accepting(p) != right.is_accepting(q) {
                return false;
            }

            for &symbol in &left.alphabet {
                let next_p = left.transition(p, symbol).unwrap();
                let next_q = right.transition(q, symbol).unwrap();

                if visited.insert((next_p, next_q)) {
                    stack.push((next_p, next_q));
                }
            }
        }

        true
    }

    // Verify language equivalence and minimality.
    fn assert_minimized(original: &Dfa, expected_count: usize) -> Dfa {
        let minimized = original.minimize().unwrap();

        // 1. Expected number of states.
        assert_eq!(minimized.state_count, expected_count);

        // 2. Language equivalence.
        assert!(equivalent_from(
            original,
            original.start,
            &minimized,
            minimized.start,
        ));

        // 3. Every state must be reachable.
        assert_eq!(minimized.reachable_states().len(), minimized.state_count);

        // 4. Every pair of distinct states must be distinguishable.
        for p in 0..minimized.state_count {
            for q in (p + 1)..minimized.state_count {
                assert!(
                    !equivalent_from(&minimized, p, &minimized, q),
                    "Equivalent states remain: {p}, {q}"
                );
            }
        }

        minimized
    }

    // ==========================================
    // Reachability
    // ==========================================

    #[test]
    fn test_reachable_states_includes_start() {
        let dfa = binary_dfa(&[[1, 1], [1, 1], [2, 2]], 0, &[1]);

        assert_eq!(dfa.reachable_states(), HashSet::from([0, 1]));
    }

    #[test]
    fn test_reachable_states_with_cycle() {
        let dfa = binary_dfa(&[[1, 0], [2, 1], [0, 2], [3, 3]], 0, &[2]);

        assert_eq!(dfa.reachable_states(), HashSet::from([0, 1, 2]));
    }

    #[test]
    fn test_reachable_states_empty_alphabet() {
        let dfa = Dfa::new(3, HashSet::new(), HashMap::new(), 2, HashSet::from([2])).unwrap();

        assert_eq!(dfa.reachable_states(), HashSet::from([2]));
    }

    // ==========================================
    // Removing unreachable states
    // ==========================================

    #[test]
    fn test_remove_unreachable_states() {
        let dfa = binary_dfa(&[[2, 2], [1, 1], [4, 4], [3, 3], [4, 4]], 0, &[1, 4]);

        let reduced = dfa.remove_unreachable().unwrap();

        assert_eq!(reduced.state_count, 3);
        assert_eq!(reduced.accepting.len(), 1);
        assert_eq!(reduced.transitions.len(), 6);

        assert!(equivalent_from(&dfa, dfa.start, &reduced, reduced.start,));
    }

    #[test]
    fn test_remove_unreachable_nonzero_start() {
        let dfa = binary_dfa(&[[0, 0], [1, 1], [2, 2], [1, 1], [3, 1]], 4, &[0, 3]);

        let reduced = dfa.remove_unreachable().unwrap();

        assert_eq!(reduced.state_count, 3);
        assert_eq!(reduced.accepting.len(), 1);

        assert!(reduced.recognize("a"));
        assert!(!reduced.recognize(""));
        assert!(!reduced.recognize("b"));
        assert!(!reduced.recognize("aa"));

        assert!(equivalent_from(&dfa, dfa.start, &reduced, reduced.start,));
    }

    // ==========================================
    // Partition refinement
    // ==========================================

    #[test]
    fn test_refine_partition() {
        let dfa = binary_dfa(&[[1, 2], [3, 2], [3, 2], [3, 3]], 0, &[3]);

        let initial = vec![0, 0, 0, 1];

        let (partition, count) = dfa.refine_partition(&initial);

        assert_eq!(count, 3);

        assert_eq!(partition[1], partition[2]);
        assert_ne!(partition[0], partition[1]);
        assert_ne!(partition[0], partition[3]);
        assert_ne!(partition[1], partition[3]);
    }

    #[test]
    fn test_refine_uses_target_groups_not_state_ids() {
        let dfa = binary_dfa(&[[1, 0], [1, 1]], 0, &[0, 1]);

        // Both states accept every possible suffix.
        // Their raw transition targets are different,
        // but their target groups are identical.
        let (partition, count) = dfa.refine_partition(&[0, 0]);

        assert_eq!(count, 1);
        assert_eq!(partition[0], partition[1]);
    }

    #[test]
    fn test_refine_preserves_old_groups() {
        let dfa = binary_dfa(&[[1, 1], [1, 1]], 0, &[0]);

        let (partition, count) = dfa.refine_partition(&[1, 0]);

        assert_eq!(count, 2);
        assert_ne!(partition[0], partition[1]);
    }

    // ==========================================
    // DFA minimization
    // ==========================================

    #[test]
    fn test_minimize_equivalent_states() {
        // States 1 and 2 are equivalent.
        let dfa = binary_dfa(&[[1, 2], [3, 2], [3, 2], [3, 3]], 0, &[3]);

        assert_minimized(&dfa, 3);
    }

    #[test]
    fn test_minimize_multiple_refinement_rounds() {
        // States 1 and 2 are equivalent.
        // States 3 and 4 are equivalent.
        // State 0 requires multiple refinement rounds
        // to distinguish from states 1 and 2.
        let dfa = binary_dfa(&[[1, 2], [3, 1], [4, 2], [5, 3], [5, 4], [5, 5]], 0, &[5]);

        let minimized = assert_minimized(&dfa, 4);

        assert!(minimized.recognize("aaa"));
        assert!(minimized.recognize("baaa"));

        assert!(!minimized.recognize(""));
        assert!(!minimized.recognize("a"));
        assert!(!minimized.recognize("aa"));
    }

    #[test]
    fn test_minimize_already_minimal() {
        // Recognizes strings containing an even number of a's.
        let dfa = binary_dfa(&[[1, 0], [0, 1]], 0, &[0]);

        assert_minimized(&dfa, 2);
    }

    #[test]
    fn test_minimize_all_accepting() {
        let dfa = binary_dfa(&[[1, 2], [2, 0], [0, 1]], 0, &[0, 1, 2]);

        let minimized = assert_minimized(&dfa, 1);

        assert!(minimized.is_accepting(0));
        assert_eq!(minimized.transition(0, 'a'), Some(0));
        assert_eq!(minimized.transition(0, 'b'), Some(0));
        assert!(minimized.recognize(""));
        assert!(minimized.recognize("abba"));
    }

    #[test]
    fn test_minimize_no_accepting() {
        let dfa = binary_dfa(&[[1, 2], [2, 0], [0, 1]], 0, &[]);

        let minimized = assert_minimized(&dfa, 1);

        assert!(!minimized.is_accepting(0));
        assert_eq!(minimized.transition(0, 'a'), Some(0));
        assert_eq!(minimized.transition(0, 'b'), Some(0));
    }

    #[test]
    fn test_minimize_empty_alphabet() {
        for accepting in [HashSet::new(), HashSet::from([2])] {
            let dfa = Dfa::new(3, HashSet::new(), HashMap::new(), 2, accepting).unwrap();

            let minimized = assert_minimized(&dfa, 1);

            assert!(minimized.transitions.is_empty());
            assert_eq!(minimized.recognize(""), dfa.recognize(""));
        }
    }

    #[test]
    fn test_minimize_unreachable_states() {
        let dfa = binary_dfa(&[[0, 0], [1, 1], [2, 2], [1, 1], [3, 1]], 4, &[0, 3]);

        // The minimized DFA recognizes exactly "a".
        assert_minimized(&dfa, 3);
    }

    #[test]
    fn test_minimize_preserves_dead_state() {
        // Recognizes exactly the string "a".
        let dfa = binary_dfa(&[[1, 2], [2, 2], [2, 2]], 0, &[1]);

        let minimized = assert_minimized(&dfa, 3);

        let dead = minimized.transition(minimized.start, 'b').unwrap();

        assert!(!minimized.is_accepting(dead));

        assert_eq!(minimized.transition(dead, 'a'), Some(dead));

        assert_eq!(minimized.transition(dead, 'b'), Some(dead));
    }

    #[test]
    fn test_minimize_merges_dead_states() {
        let dfa = binary_dfa(&[[1, 2], [3, 2], [2, 3], [3, 2]], 0, &[1]);

        // States 2 and 3 are equivalent dead states.
        assert_minimized(&dfa, 3);
    }

    #[test]
    fn test_minimize_idempotence() {
        let dfa = binary_dfa(&[[1, 2], [3, 1], [4, 2], [5, 3], [5, 4], [5, 5]], 0, &[5]);

        let once = assert_minimized(&dfa, 4);
        let twice = assert_minimized(&once, 4);

        assert!(equivalent_from(&once, once.start, &twice, twice.start,));
    }
}
