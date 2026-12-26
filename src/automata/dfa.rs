pub use super::StateId;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

#[derive(Debug)]
pub struct Dfa<S = char> {
    // 状态数，规定从状态标识从0开始
    state_count: usize,

    // Σ 输入字母表
    alphabet: HashSet<S>,

    // transition 状态转换函数
    transitions: HashMap<(StateId, S), StateId>,

    // q0 初始状态
    start: StateId,

    // F 接受状态集合
    accepting: HashSet<StateId>,
}

struct ReachabilityResult<S> {
    dfa: Dfa<S>,
    old_to_new: Vec<Option<StateId>>,
}

pub struct MinimizationResult<S = char> {
    pub dfa: Dfa<S>,
    pub old_to_new: Vec<Option<StateId>>,
}

#[derive(Debug)]
pub enum DfaError {
    InvalidStartState,
    InvalidAcceptingState,
    InvalidTransition,
    MissingTransition,
    TransitionCountOverflow,
    InvalidPartitionLength { expected: usize, actual: usize },
}

impl Dfa<char> {
    pub fn recognize(&self, input: &str) -> bool {
        self.recognize_symbols(input.chars())
    }
}

impl<S: Eq + Hash> Dfa<S> {
    pub fn new(
        state_count: usize,
        alphabet: HashSet<S>,
        transitions: HashMap<(StateId, S), StateId>,
        start: StateId,
        accepting: HashSet<StateId>,
    ) -> Result<Self, DfaError> {
        if start >= state_count {
            return Err(DfaError::InvalidStartState);
        }

        for ((origin, symbol), &target) in &transitions {
            if *origin >= state_count || target >= state_count || !alphabet.contains(symbol) {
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

    pub fn transition(&self, state: StateId, symbol: S) -> Option<StateId> {
        self.transitions.get(&(state, symbol)).copied()
    }

    pub fn is_accepting(&self, state: StateId) -> bool {
        self.accepting.contains(&state)
    }
    pub fn state_count(&self) -> usize {
        self.state_count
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

    pub fn runner(&self) -> DfaRunner<'_, S> {
        DfaRunner {
            dfa: self,
            current_state: self.start,
        }
    }
}

impl<S: Eq + Hash + Clone> Dfa<S> {
    fn normalize_partition(&self, partition: &[usize]) -> (Vec<usize>, usize) {
        let mut groups: HashMap<(usize, bool), usize> = HashMap::new();

        let mut state_to_group = Vec::with_capacity(self.state_count);

        for state in 0..self.state_count {
            // 1. 构造该状态的特征 (原始组编号, 是否接受)
            let signature = (partition[state], self.is_accepting(state));

            // 2. 查找或分配新的组编号
            let new_group = if let Some(&id) = groups.get(&signature) {
                id
            } else {
                let id = groups.len();
                groups.insert(signature, id);
                id
            };

            // 3. 将新的组编号加入 state_to_group
            state_to_group.push(new_group);
        }

        (state_to_group, groups.len())
    }
    /// 划分DFA，以供最小化
    fn refine_partition(&self, state_to_group: &[usize]) -> (Vec<usize>, usize) {
        let mut new_state_to_group = vec![0; self.state_count];

        let mut signatures: HashMap<Vec<usize>, usize> = HashMap::new();

        for state in 0..self.state_count {
            // 1. 构造当前状态的特征向量
            let mut signature = Vec::new();
            signature.push(state_to_group[state]);

            for symbol in &self.alphabet {
                let target = self.transition(state, symbol.clone()).unwrap();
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
            for symbol in &self.alphabet {
                let target = self.transition(state, symbol.clone()).unwrap();

                if res.insert(target) {
                    stack.push(target);
                }
            }
        }

        res
    }

    /// 去除不可达状态
    fn remove_unreachable(&self) -> Result<ReachabilityResult<S>, DfaError> {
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
        for ((origin, symbol), &target) in &self.transitions {
            if let Some(new_origin) = old_to_new[*origin] {
                let new_target = old_to_new[target].unwrap();

                transitions.insert((new_origin, symbol.clone()), new_target);
            }
        }

        // 3. 重建接受状态集合
        for &state in &self.accepting {
            if let Some(new_state) = old_to_new[state] {
                accepting.insert(new_state);
            }
        }

        // 4. 构造 DFA
        let dfa = Dfa::new(
            reachable.len(),
            self.alphabet.clone(),
            transitions,
            old_to_new[self.start].unwrap(),
            accepting,
        )?;

        Ok(ReachabilityResult { dfa, old_to_new })
    }

    /// 合并划分后的DFA
    fn rebuild_from_partition(
        &self,
        state_to_group: &[usize],
        group_count: usize,
    ) -> Result<Self, DfaError> {
        let mut transitions = HashMap::new();

        for ((origin, symbol), &target) in &self.transitions {
            transitions.insert(
                (state_to_group[*origin], symbol.clone()),
                state_to_group[target],
            );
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

    /// 最小化DFA(带初始划分)
    pub fn minimize_with_partition(
        &self,
        initial_partition: &[usize],
    ) -> Result<MinimizationResult<S>, DfaError> {
        // 1. 检查初始划分长度
        if initial_partition.len() != self.state_count {
            return Err(DfaError::InvalidPartitionLength {
                expected: self.state_count,
                actual: initial_partition.len(),
            });
        }

        // 2. 删除不可达状态
        let ReachabilityResult { dfa, old_to_new } = self.remove_unreachable()?;

        // 3. 将原始划分迁移到新的 DFA
        let mut reachable_partition = vec![0; dfa.state_count];

        // 利用 old_to_new 迁移 initial_partition
        for state in 0..self.state_count {
            if let Some(new_state) = old_to_new[state] {
                reachable_partition[new_state] = initial_partition[state];
            }
        }

        // 4. 规范化初始划分
        let (mut state_to_group, mut group_count) = dfa.normalize_partition(&reachable_partition);

        // 5. Moore 划分细化
        loop {
            let (new_partition, new_group_count) = dfa.refine_partition(&state_to_group);

            state_to_group = new_partition;

            if group_count == new_group_count {
                break;
            }

            group_count = new_group_count;
        }

        // 6. 根据最终划分重建 DFA
        let minimal = dfa.rebuild_from_partition(&state_to_group, group_count)?;

        // 7. 复合两张映射表
        let final_mapping: Vec<Option<StateId>> = old_to_new
            .into_iter()
            .map(|state| state.map(|id| state_to_group[id]))
            .collect();

        Ok(MinimizationResult {
            dfa: minimal,
            old_to_new: final_mapping,
        })
    }

    /// 最小化DFA (带旧到新的映射)
    pub fn minimize_with_mapping(&self) -> Result<MinimizationResult<S>, DfaError> {
        self.minimize_with_partition(&vec![0; self.state_count])
    }

    /// 最小化DFA
    pub fn minimize(&self) -> Result<Self, DfaError> {
        Ok(self.minimize_with_mapping()?.dfa)
    }
}

impl<S> Dfa<S> {
    pub fn live_states(&self) -> HashSet<StateId> {
        // 1. 构造反向邻接表
        let mut predecessors: Vec<Vec<StateId>> = vec![Vec::new(); self.state_count];

        for (&(origin, _), &target) in &self.transitions {
            predecessors[target].push(origin);
        }

        // 2. 初始化访问集合与 DFS 栈
        let mut live = self.accepting.clone();
        let mut stack: Vec<StateId> = self.accepting.iter().copied().collect();

        // 3. 从所有接受状态出发进行反向 DFS
        while let Some(state) = stack.pop() {
            for &predecessor in &predecessors[state] {
                if live.insert(predecessor) {
                    stack.push(predecessor);
                }
            }
        }

        live
    }

    pub fn dead_states(&self) -> HashSet<StateId> {
        let live = self.live_states();

        (0..self.state_count)
            .filter(|state| !live.contains(state))
            .collect()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum DfaRunError<S = char> {
    InvalidSymbol(S),
}

pub struct DfaRunner<'a, S = char> {
    dfa: &'a Dfa<S>,
    current_state: StateId,
}

impl<S: Eq + Hash> DfaRunner<'_, S> {
    /// 如果状态转换失败，step() 返回错误，但不修改 Runner 的任何状态。
    /// 是否终止整个识别过程，由调用者决定。
    pub fn step(&mut self, symbol: S) -> Result<StateId, DfaRunError<S>> {
        let key = (self.current_state, symbol);
        let Some(&next_state) = self.dfa.transitions.get(&key) else {
            return Err(DfaRunError::InvalidSymbol(key.1));
        };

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
        let dfa =
            Dfa::<char>::new(3, HashSet::new(), HashMap::new(), 2, HashSet::from([2])).unwrap();

        assert_eq!(dfa.reachable_states(), HashSet::from([2]));
    }

    // ==========================================
    // Removing unreachable states
    // ==========================================

    #[test]
    fn test_remove_unreachable_states() {
        let dfa = binary_dfa(&[[2, 2], [1, 1], [4, 4], [3, 3], [4, 4]], 0, &[1, 4]);

        let reduced = dfa.remove_unreachable().unwrap().dfa;

        assert_eq!(reduced.state_count, 3);
        assert_eq!(reduced.accepting.len(), 1);
        assert_eq!(reduced.transitions.len(), 6);

        assert!(equivalent_from(&dfa, dfa.start, &reduced, reduced.start,));
    }

    #[test]
    fn test_remove_unreachable_nonzero_start() {
        let dfa = binary_dfa(&[[0, 0], [1, 1], [2, 2], [1, 1], [3, 1]], 4, &[0, 3]);

        let reduced = dfa.remove_unreachable().unwrap().dfa;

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

    // ==========================================
    // Live and dead state analysis
    // ==========================================

    #[test]
    fn test_live_states_linear_chain() {
        // 0 -> 1 -> 2 -> 3
        //           F    dead
        let dfa = Dfa::new(
            4,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 1), ((1, 'a'), 2), ((2, 'a'), 3), ((3, 'a'), 3)]),
            0,
            HashSet::from([2]),
        )
        .unwrap();

        assert_eq!(dfa.live_states(), HashSet::from([0, 1, 2]));

        assert_eq!(dfa.dead_states(), HashSet::from([3]));
    }

    #[test]
    fn test_live_states_multiple_predecessors() {
        // Both 0 and 1 reach 2 through 'a'.
        let dfa = Dfa::new(
            3,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 2), ((1, 'a'), 2), ((2, 'a'), 2)]),
            0,
            HashSet::from([2]),
        )
        .unwrap();

        assert_eq!(dfa.live_states(), HashSet::from([0, 1, 2]));

        assert!(dfa.dead_states().is_empty());
    }

    #[test]
    fn test_dead_states_cycle() {
        // 0 --a--> 1 (accepting)
        // 0 --b--> 2
        // States 2 and 3 form a dead cycle.
        let dfa = Dfa::new(
            4,
            HashSet::from(['a', 'b']),
            HashMap::from([
                ((0, 'a'), 1),
                ((0, 'b'), 2),
                ((1, 'a'), 1),
                ((1, 'b'), 2),
                ((2, 'a'), 3),
                ((2, 'b'), 2),
                ((3, 'a'), 2),
                ((3, 'b'), 3),
            ]),
            0,
            HashSet::from([1]),
        )
        .unwrap();

        assert_eq!(dfa.live_states(), HashSet::from([0, 1]));

        assert_eq!(dfa.dead_states(), HashSet::from([2, 3]));
    }

    #[test]
    fn test_live_states_cycle() {
        let dfa = Dfa::new(
            3,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 1), ((1, 'a'), 2), ((2, 'a'), 0)]),
            0,
            HashSet::from([2]),
        )
        .unwrap();

        assert_eq!(dfa.live_states(), HashSet::from([0, 1, 2]));

        assert!(dfa.dead_states().is_empty());
    }

    #[test]
    fn test_live_states_multiple_accepting_states() {
        let dfa = Dfa::new(
            5,
            HashSet::from(['a']),
            HashMap::from([
                ((0, 'a'), 1),
                ((1, 'a'), 1),
                ((2, 'a'), 3),
                ((3, 'a'), 3),
                ((4, 'a'), 4),
            ]),
            0,
            HashSet::from([1, 3]),
        )
        .unwrap();

        assert_eq!(dfa.live_states(), HashSet::from([0, 1, 2, 3]));

        assert_eq!(dfa.dead_states(), HashSet::from([4]));
    }

    #[test]
    fn test_live_states_no_accepting_states() {
        let dfa = Dfa::new(
            2,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 1), ((1, 'a'), 0)]),
            0,
            HashSet::new(),
        )
        .unwrap();

        assert!(dfa.live_states().is_empty());

        assert_eq!(dfa.dead_states(), HashSet::from([0, 1]));
    }

    #[test]
    fn test_live_states_all_accepting() {
        let dfa = Dfa::new(
            2,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 1), ((1, 'a'), 0)]),
            0,
            HashSet::from([0, 1]),
        )
        .unwrap();

        assert_eq!(dfa.live_states(), HashSet::from([0, 1]));

        assert!(dfa.dead_states().is_empty());
    }

    #[test]
    fn test_live_states_empty_alphabet() {
        let dfa =
            Dfa::<char>::new(3, HashSet::new(), HashMap::new(), 0, HashSet::from([1])).unwrap();

        assert_eq!(dfa.live_states(), HashSet::from([1]));

        assert_eq!(dfa.dead_states(), HashSet::from([0, 2]));
    }

    #[test]
    fn test_minimize_collapses_dead_states_into_sink() {
        let dfa = Dfa::new(
            4,
            HashSet::from(['a', 'b']),
            HashMap::from([
                ((0, 'a'), 1),
                ((0, 'b'), 2),
                ((1, 'a'), 1),
                ((1, 'b'), 3),
                ((2, 'a'), 3),
                ((2, 'b'), 2),
                ((3, 'a'), 2),
                ((3, 'b'), 3),
            ]),
            0,
            HashSet::from([1]),
        )
        .unwrap();

        assert_eq!(dfa.dead_states().len(), 2);

        let minimal = dfa.minimize().unwrap();
        let dead = minimal.dead_states();

        assert_eq!(dead.len(), 1);

        let sink = *dead.iter().next().unwrap();

        for &symbol in &minimal.alphabet {
            assert_eq!(minimal.transition(sink, symbol), Some(sink));
        }
    }

    #[test]
    fn test_minimal_dfa_without_dead_states() {
        // Language: a*
        let dfa = Dfa::new(
            1,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 0)]),
            0,
            HashSet::from([0]),
        )
        .unwrap();

        let minimal = dfa.minimize().unwrap();

        assert!(minimal.dead_states().is_empty());
    }

    #[test]
    fn test_minimization_mapping() {
        let dfa = Dfa::new(
            5,
            HashSet::from(['a', 'b']),
            HashMap::from([
                ((0, 'a'), 0),
                ((0, 'b'), 0),
                ((1, 'a'), 1),
                ((1, 'b'), 4),
                ((2, 'a'), 1),
                ((2, 'b'), 3),
                ((3, 'a'), 1),
                ((3, 'b'), 4),
                ((4, 'a'), 4),
                ((4, 'b'), 4),
            ]),
            2,
            HashSet::from([0, 1, 3]),
        )
        .unwrap();

        let result = dfa.minimize_with_mapping().unwrap();
        let mapping = &result.old_to_new;

        assert_eq!(mapping.len(), 5);

        // State 0 is unreachable.
        assert_eq!(mapping[0], None);

        // States 1 and 3 are equivalent.
        assert!(mapping[1].is_some());
        assert_eq!(mapping[1], mapping[3]);

        // Start state, accepting state and dead state
        // must belong to different equivalence classes.
        assert_ne!(mapping[2], mapping[1]);
        assert_ne!(mapping[2], mapping[4]);
        assert_ne!(mapping[1], mapping[4]);

        assert_eq!(result.dfa.state_count, 3);

        // Preserve the start state.
        assert_eq!(mapping[dfa.start], Some(result.dfa.start));

        // Preserve acceptance and transitions.
        for old in 0..dfa.state_count {
            let Some(new) = mapping[old] else {
                continue;
            };

            assert_eq!(dfa.is_accepting(old), result.dfa.is_accepting(new));

            for &symbol in &dfa.alphabet {
                let old_target = dfa.transition(old, symbol).unwrap();

                let new_target = result.dfa.transition(new, symbol);

                assert_eq!(
                    mapping[old_target], new_target,
                    "Incorrect mapping: state={old}, symbol={symbol}"
                );
            }
        }
    }

    #[test]
    fn test_minimization_mapping_all_accepting() {
        let dfa = Dfa::new(
            3,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 1), ((1, 'a'), 2), ((2, 'a'), 0)]),
            0,
            HashSet::from([0, 1, 2]),
        )
        .unwrap();

        let result = dfa.minimize_with_mapping().unwrap();

        assert_eq!(result.dfa.state_count, 1);

        assert_eq!(result.old_to_new, vec![Some(0), Some(0), Some(0)]);

        assert!(result.dfa.is_accepting(0));
    }

    #[test]
    fn test_minimization_mapping_no_accepting() {
        let dfa = Dfa::new(
            3,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 1), ((1, 'a'), 1), ((2, 'a'), 2)]),
            0,
            HashSet::new(),
        )
        .unwrap();

        let result = dfa.minimize_with_mapping().unwrap();

        assert_eq!(result.dfa.state_count, 1);

        assert_eq!(result.old_to_new, vec![Some(0), Some(0), None]);

        assert!(!result.dfa.is_accepting(0));
    }

    #[test]
    fn test_partition_preserves_distinct_accepting_states() {
        let dfa = Dfa::new(
            3,
            HashSet::from(['a', 'b']),
            HashMap::from([
                ((0, 'a'), 1),
                ((0, 'b'), 2),
                ((1, 'a'), 1),
                ((1, 'b'), 1),
                ((2, 'a'), 2),
                ((2, 'b'), 2),
            ]),
            0,
            HashSet::from([1, 2]),
        )
        .unwrap();

        // Ordinary minimization merges states 1 and 2.
        let ordinary = dfa.minimize_with_mapping().unwrap();

        assert_eq!(ordinary.dfa.state_count, 2);
        assert_eq!(ordinary.old_to_new[1], ordinary.old_to_new[2]);

        // Custom partition must preserve their distinction.
        let result = dfa.minimize_with_partition(&[0, 1, 2]).unwrap();

        assert_eq!(result.dfa.state_count, 3);
        assert_ne!(result.old_to_new[1], result.old_to_new[2]);
    }

    #[test]
    fn test_partition_normalizes_group_ids() {
        let dfa = Dfa::new(
            3,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 1), ((1, 'a'), 2), ((2, 'a'), 1)]),
            0,
            HashSet::from([1, 2]),
        )
        .unwrap();

        let result = dfa.minimize_with_partition(&[100, 500, 500]).unwrap();

        assert_eq!(result.dfa.state_count, 2);
        assert_eq!(result.old_to_new[1], result.old_to_new[2]);
        assert_ne!(result.old_to_new[0], result.old_to_new[1]);
    }

    #[test]
    fn test_partition_separates_accepting_and_non_accepting() {
        let dfa = Dfa::new(
            2,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 1), ((1, 'a'), 1)]),
            0,
            HashSet::from([1]),
        )
        .unwrap();

        // The caller places all states in the same group.
        let result = dfa.minimize_with_partition(&[42, 42]).unwrap();

        // Acceptance must still be preserved.
        assert_eq!(result.dfa.state_count, 2);
        assert_ne!(result.old_to_new[0], result.old_to_new[1]);

        assert!(!result.dfa.recognize(""));
        assert!(result.dfa.recognize("a"));
    }

    #[test]
    fn test_partition_remaps_unreachable_states() {
        let dfa = Dfa::new(
            4,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 2), ((1, 'a'), 1), ((2, 'a'), 3), ((3, 'a'), 2)]),
            0,
            HashSet::from([1, 2, 3]),
        )
        .unwrap();

        let result = dfa.minimize_with_partition(&[0, 99, 5, 5]).unwrap();

        assert_eq!(result.old_to_new.len(), 4);
        assert_eq!(result.old_to_new[1], None);
        assert_eq!(result.old_to_new[2], result.old_to_new[3]);
        assert_eq!(result.dfa.state_count, 2);
    }

    #[test]
    fn test_partition_invalid_length() {
        let dfa = Dfa::new(
            1,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 0)]),
            0,
            HashSet::from([0]),
        )
        .unwrap();

        for partition in [&[][..], &[0, 1][..]] {
            assert!(matches!(
                dfa.minimize_with_partition(partition),
                Err(DfaError::InvalidPartitionLength {
                    expected: 1,
                    actual,
                }) if actual == partition.len()
            ));
        }
    }

    #[test]
    fn test_partition_distinction_propagates() {
        let dfa = Dfa::new(
            5,
            HashSet::from(['a', 'b']),
            HashMap::from([
                ((0, 'a'), 1),
                ((0, 'b'), 2),
                ((1, 'a'), 3),
                ((1, 'b'), 3),
                ((2, 'a'), 4),
                ((2, 'b'), 4),
                ((3, 'a'), 3),
                ((3, 'b'), 3),
                ((4, 'a'), 4),
                ((4, 'b'), 4),
            ]),
            0,
            HashSet::from([3, 4]),
        )
        .unwrap();

        let result = dfa.minimize_with_partition(&[0, 0, 0, 1, 2]).unwrap();

        // Accepting states have different labels.
        assert_ne!(result.old_to_new[3], result.old_to_new[4]);

        // Their predecessors must also be distinguished.
        assert_ne!(result.old_to_new[1], result.old_to_new[2]);

        assert_eq!(result.dfa.state_count, 5);
    }
}
