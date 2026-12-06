use std::collections::{HashMap, HashSet};

use super::ast::Regex;
use crate::automata::StateId;
use crate::automata::nfa::{Nfa, NfaError};

/// 描述局部NFA
struct Fragment {
    start: StateId,
    end: StateId,
}

/// 所有递归调用统一的构造器，保证状态编号唯一
struct NfaBuilder {
    state_count: usize,
    alphabet: HashSet<char>,
    transitions: HashMap<(StateId, Option<char>), HashSet<StateId>>,
}

/// 通用返回集合
pub struct MultiRegexResult {
    pub nfa: Nfa,
    pub accepting_states: Vec<StateId>,
}

impl NfaBuilder {
    fn new() -> Self {
        Self {
            state_count: 0,
            alphabet: HashSet::new(),
            transitions: HashMap::new(),
        }
    }

    fn new_state(&mut self) -> StateId {
        let id = self.state_count;
        self.state_count += 1;
        id
    }

    fn add_transition(&mut self, origin: StateId, symbol: Option<char>, target: StateId) {
        if let Some(c) = symbol {
            self.alphabet.insert(c);
        }

        self.transitions
            .entry((origin, symbol))
            .or_default()
            .insert(target);
    }

    fn new_fragment(&mut self) -> Fragment {
        Fragment {
            start: self.new_state(),
            end: self.new_state(),
        }
    }

    /// 根据正则表达式语法树构建NFA
    fn build(&mut self, regex: &Regex) -> Fragment {
        match regex {
            Regex::Empty => self.new_fragment(),
            Regex::Epsilon => {
                let fragment = self.new_fragment();

                self.add_transition(fragment.start, None, fragment.end);

                fragment
            }
            Regex::Literal(c) => {
                let fragment = self.new_fragment();

                self.add_transition(fragment.start, Some(*c), fragment.end);

                fragment
            }
            Regex::Union(children) => {
                // 公共的入口和出口
                let fragment = self.new_fragment();

                for child in children {
                    let next = self.build(child);

                    self.add_transition(fragment.start, None, next.start);
                    self.add_transition(next.end, None, fragment.end);
                }
                fragment
            }
            Regex::Concat(children) => {
                let mut iter = children.iter();

                if let Some(first) = iter.next() {
                    let mut fragment = self.build(first);

                    for child in iter {
                        let next = self.build(child);

                        // 将 fragment.end 连接到 next.start
                        self.add_transition(fragment.end, None, next.start);

                        // 更新 fragment.end
                        fragment.end = next.end;
                    }

                    fragment
                } else {
                    self.build(&Regex::Epsilon)
                }
            }
            Regex::Star(inner) => {
                let fragment = self.new_fragment();
                let child = self.build(inner);

                // 添加四条 ε 转换边
                self.add_transition(fragment.start, None, fragment.end);
                self.add_transition(child.end, None, child.start);
                self.add_transition(fragment.start, None, child.start);
                self.add_transition(child.end, None, fragment.end);

                fragment
            }
            Regex::Plus(inner) => {
                let fragment = self.new_fragment();
                let child = self.build(inner);

                self.add_transition(fragment.start, None, child.start);
                self.add_transition(child.end, None, fragment.end);
                self.add_transition(child.end, None, child.start);

                fragment
            }
            Regex::CharClass(ranges) => {
                let fragment = self.new_fragment();

                // 遍历每一个字符区间
                // 遍历区间内的每一个字符
                // 添加从 fragment.start 到 fragment.end 的转移
                for &(begin, end) in ranges {
                    for symbol in begin..=end {
                        self.add_transition(fragment.start, Some(symbol), fragment.end);
                    }
                }

                fragment
            }
        }
    }

    /// 消费整个self，move 内部的非copy字段
    fn finish(
        self,
        start: StateId,
        accepting: impl IntoIterator<Item = StateId>,
    ) -> Result<Nfa, NfaError> {
        Nfa::new(
            self.state_count,
            self.alphabet,
            self.transitions,
            start,
            accepting.into_iter().collect(),
        )
    }
}

pub fn to_nfa(regex: &Regex) -> Result<Nfa, NfaError> {
    let mut builder = NfaBuilder::new();

    let fragment = builder.build(regex);

    builder.finish(fragment.start, [fragment.end])
}

/// 约定：result.accepting_states[i] 表示第 i 个正则表达式规则对应的接受状态
pub fn compile_many(regexes: &[&Regex]) -> Result<MultiRegexResult, NfaError> {
    let mut builder = NfaBuilder::new();
    let start = builder.new_state();

    let mut accepting_states = Vec::<usize>::with_capacity(regexes.len());

    for regex in regexes {
        // 构造当前正则表达式的 Fragment
        let fragment = builder.build(regex);
        // 添加公共入口到 Fragment 的 ε 转移
        builder.add_transition(start, None, fragment.start);
        // 记录 Fragment 的接受状态
        accepting_states.push(fragment.end);
    }

    // 调用 finish()
    let nfa = builder.finish(start, accepting_states.iter().copied())?;

    // 返回 MultiRegexResult
    Ok(MultiRegexResult {
        nfa: nfa,
        accepting_states: accepting_states,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use Regex::*;

    // Verify the entire compilation pipeline.
    fn assert_language(regex: &Regex, accepted: &[&str], rejected: &[&str]) {
        let nfa = to_nfa(regex).unwrap();
        let dfa = nfa.to_dfa().unwrap();
        let minimal = dfa.minimize().unwrap();

        for (inputs, expected) in [(accepted, true), (rejected, false)] {
            for &input in inputs {
                assert_eq!(
                    nfa.recognize(input),
                    expected,
                    "NFA failed: {regex:?}, input: {input:?}"
                );

                assert_eq!(
                    dfa.recognize(input),
                    expected,
                    "DFA failed: {regex:?}, input: {input:?}"
                );

                assert_eq!(
                    minimal.recognize(input),
                    expected,
                    "Minimal DFA failed: {regex:?}, input: {input:?}"
                );
            }
        }
    }

    // 1. Empty language
    #[test]
    fn test_empty() {
        assert_language(&Empty, &[], &["", "a", "abc"]);
    }

    // 2. Empty string
    #[test]
    fn test_epsilon() {
        assert_language(&Epsilon, &[""], &["a", "aa", "abc"]);
    }

    // 3. Literal character
    #[test]
    fn test_literal() {
        assert_language(&Literal('a'), &["a"], &["", "b", "aa", "ab"]);

        // The character 'ε' is not an epsilon transition.
        assert_language(&Literal('ε'), &["ε"], &["", "a", "εε"]);
    }

    // 4. Union: a|b|c
    #[test]
    fn test_union() {
        let regex = Union(vec![Literal('a'), Literal('b'), Literal('c')]);

        assert_language(&regex, &["a", "b", "c"], &["", "ab", "abc", "d"]);
    }

    // 5. Concatenation: abc
    #[test]
    fn test_concat() {
        let regex = Concat(vec![Literal('a'), Literal('b'), Literal('c')]);

        assert_language(&regex, &["abc"], &["", "a", "ab", "ac", "cba", "abcc"]);
    }

    // 6. Kleene star: a*
    #[test]
    fn test_star() {
        let regex = Star(Box::new(Literal('a')));

        assert_language(
            &regex,
            &["", "a", "aa", "aaa", "aaaaaa"],
            &["b", "ab", "aba", "aab"],
        );
    }

    // 7. Empty and singleton combinators
    #[test]
    fn test_combinator_boundaries() {
        assert_language(&Union(vec![]), &[], &["", "a"]);

        assert_language(&Concat(vec![]), &[""], &["a", "ab"]);

        assert_language(&Union(vec![Literal('a')]), &["a"], &["", "aa", "b"]);

        assert_language(&Concat(vec![Literal('a')]), &["a"], &["", "aa", "b"]);
    }

    // 8. Epsilon cycles and empty-language repetition
    #[test]
    fn test_star_edge_cases() {
        assert_language(&Star(Box::new(Empty)), &[""], &["a", "abc"]);

        assert_language(&Star(Box::new(Epsilon)), &[""], &["a", "abc"]);

        // (a*)*
        assert_language(
            &Star(Box::new(Star(Box::new(Literal('a'))))),
            &["", "a", "aa", "aaaa"],
            &["b", "ab"],
        );
    }

    // 9. Composition with Empty and Epsilon
    #[test]
    fn test_empty_and_epsilon_composition() {
        // a|∅ = a
        assert_language(&Union(vec![Literal('a'), Empty]), &["a"], &["", "aa", "b"]);

        // a∅b = ∅
        assert_language(
            &Concat(vec![Literal('a'), Empty, Literal('b')]),
            &[],
            &["", "a", "b", "ab", "aab"],
        );

        // aεb = ab
        assert_language(
            &Concat(vec![Literal('a'), Epsilon, Literal('b')]),
            &["ab"],
            &["", "a", "b", "aab"],
        );
    }

    // 10. Complex expression: (a|b)*abb
    #[test]
    fn test_complex_regex() {
        let regex = Concat(vec![
            Star(Box::new(Union(vec![Literal('a'), Literal('b')]))),
            Literal('a'),
            Literal('b'),
            Literal('b'),
        ]);

        assert_language(
            &regex,
            &["abb", "aabb", "babb", "abababb", "bbabb"],
            &["", "a", "ab", "aba", "abba", "abbb", "abcabb"],
        );

        // Exhaustively test binary strings of length 0..=10.
        let nfa = to_nfa(&regex).unwrap();
        let dfa = nfa.to_dfa().unwrap();
        let minimal = dfa.minimize().unwrap();

        for len in 0..=10 {
            for bits in 0..(1usize << len) {
                let input: String = (0..len)
                    .map(|i| if bits & (1usize << i) == 0 { 'a' } else { 'b' })
                    .collect();

                let expected = input.ends_with("abb");

                assert_eq!(nfa.recognize(&input), expected);

                assert_eq!(dfa.recognize(&input), expected);

                assert_eq!(minimal.recognize(&input), expected);
            }
        }
    }

    // ==========================================
    // Multi-regex compilation
    // ==========================================

    #[test]
    fn test_compile_many_empty() {
        let result = compile_many(&[]).unwrap();

        assert!(result.accepting_states.is_empty());

        assert!(!result.nfa.recognize(""));
        assert!(!result.nfa.recognize("a"));

        let dfa = result.nfa.to_dfa().unwrap();

        assert!(!dfa.recognize(""));
        assert!(!dfa.recognize("a"));
    }

    #[test]
    fn test_compile_many_single_regex() {
        let regex = Literal('a');

        let result = compile_many(&[&regex]).unwrap();

        assert_eq!(result.accepting_states.len(), 1);

        assert!(result.nfa.recognize("a"));
        assert!(!result.nfa.recognize(""));
        assert!(!result.nfa.recognize("b"));
        assert!(!result.nfa.recognize("aa"));
    }

    #[test]
    fn test_compile_many_union_language() {
        let first = Literal('a');

        let second = Concat(vec![Literal('b'), Literal('c')]);

        let third = Plus(Box::new(Literal('d')));

        let result = compile_many(&[&first, &second, &third]).unwrap();

        for input in ["a", "bc", "d", "dd", "ddd"] {
            assert!(result.nfa.recognize(input));
        }

        for input in ["", "b", "c", "ab", "ad", "bcd"] {
            assert!(!result.nfa.recognize(input));
        }
    }

    #[test]
    fn test_compile_many_distinct_accepting_states() {
        let regex = Literal('a');

        // Identical regexes must still have distinct labels.
        let result = compile_many(&[&regex, &regex, &regex]).unwrap();

        assert_eq!(result.accepting_states.len(), 3);

        let unique: HashSet<StateId> = result.accepting_states.iter().copied().collect();

        assert_eq!(unique.len(), 3);
    }

    #[test]
    fn test_compile_many_nullable_regex() {
        let first = Epsilon;
        let second = Literal('a');
        let third = Empty;

        let result = compile_many(&[&first, &second, &third]).unwrap();

        let determinized = result.nfa.determinize().unwrap();
        let initial_subset = &determinized.subsets[0];

        assert!(determinized.dfa.recognize(""));

        // Only the Epsilon rule accepts empty input.
        assert!(initial_subset.contains(&result.accepting_states[0]));

        assert!(!initial_subset.contains(&result.accepting_states[1]));

        assert!(!initial_subset.contains(&result.accepting_states[2]));
    }

    // Returns all rule IDs matching the entire input.
    fn matching_rules(result: &MultiRegexResult, input: &str) -> Vec<usize> {
        let determinized = result.nfa.determinize().unwrap();

        let mut state = 0;

        for symbol in input.chars() {
            match determinized.dfa.transition(state, symbol) {
                Some(next) => state = next,
                None => return Vec::new(),
            }
        }

        let subset = &determinized.subsets[state];

        result
            .accepting_states
            .iter()
            .enumerate()
            .filter_map(|(rule_id, accepting_state)| {
                subset.contains(accepting_state).then_some(rule_id)
            })
            .collect()
    }

    #[test]
    fn test_compile_many_rule_mapping() {
        let first = Literal('a');
        let second = Literal('b');
        let third = Literal('c');

        let result = compile_many(&[&first, &second, &third]).unwrap();

        assert_eq!(matching_rules(&result, "a"), vec![0]);
        assert_eq!(matching_rules(&result, "b"), vec![1]);
        assert_eq!(matching_rules(&result, "c"), vec![2]);

        assert!(matching_rules(&result, "").is_empty());
        assert!(matching_rules(&result, "x").is_empty());
        assert!(matching_rules(&result, "ab").is_empty());
    }

    #[test]
    fn test_compile_many_overlapping_rules() {
        use crate::regex::parser::parse;

        let keyword = parse("int").unwrap();

        let identifier = parse("[a-zA-Z_][a-zA-Z0-9_]*").unwrap();

        let integer = parse("[0-9]+").unwrap();

        let result = compile_many(&[&keyword, &identifier, &integer]).unwrap();

        // Both keyword and identifier match "int".
        assert_eq!(matching_rules(&result, "int"), vec![0, 1]);

        assert_eq!(matching_rules(&result, "integer"), vec![1]);
        assert_eq!(matching_rules(&result, "int123"), vec![1]);
        assert_eq!(matching_rules(&result, "_count"), vec![1]);

        assert_eq!(matching_rules(&result, "123"), vec![2]);

        assert!(matching_rules(&result, "").is_empty());
        assert!(matching_rules(&result, "123abc").is_empty());
    }

    #[test]
    fn test_compile_many_identical_rules() {
        let regex = Literal('a');

        let result = compile_many(&[&regex, &regex]).unwrap();

        assert_eq!(matching_rules(&result, "a"), vec![0, 1]);
        assert!(matching_rules(&result, "b").is_empty());
    }

    #[test]
    fn test_compile_many_prefix_overlap() {
        use crate::regex::parser::parse;

        let assign = parse("=").unwrap();
        let equal = parse("==").unwrap();

        let result = compile_many(&[&assign, &equal]).unwrap();

        assert_eq!(matching_rules(&result, "="), vec![0]);
        assert_eq!(matching_rules(&result, "=="), vec![1]);

        assert!(matching_rules(&result, "===").is_empty());
    }
}
