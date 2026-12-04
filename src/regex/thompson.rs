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
    fn finish(self, fragment: Fragment) -> Result<Nfa, NfaError> {
        Nfa::new(
            self.state_count,
            self.alphabet,
            self.transitions,
            fragment.start,
            HashSet::from([fragment.end]),
        )
    }
}

pub fn to_nfa(regex: &Regex) -> Result<Nfa, NfaError> {
    let mut builder = NfaBuilder::new();

    let fragment = builder.build(regex);

    builder.finish(fragment)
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
}
