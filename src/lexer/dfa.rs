use std::collections::HashSet;

use super::rule::RuleId;
use crate::automata::StateId;
use crate::automata::dfa::{Dfa, DfaRunner, MinimizationResult};
use crate::automata::nfa::DeterminizationResult;
use crate::lexer::LexerBuildError;

/// accepting_rules.len() 等于 DFA 的状态数量;
///
/// accepting_rules[state].is_some() 当且仅当该状态是接受状态;
///
/// 保存的 RuleId 是该状态所有匹配规则中优先级最高的规则
pub struct LexerDfa {
    dfa: Dfa,
    accepting_rules: Vec<Option<RuleId>>,
}

impl LexerDfa {
    pub(super) fn from_parts(dfa: Dfa, accepting_rules: Vec<Option<RuleId>>) -> Self {
        Self {
            dfa,
            accepting_rules,
        }
    }

    pub fn accepting_rule(&self, state: StateId) -> Option<RuleId> {
        self.accepting_rules.get(state).copied().flatten()
    }

    pub fn minimize(&self) -> Result<Self, LexerBuildError> {
        // 1. 根据规则标签建立初始划分
        let initial_partition: Vec<usize> = self
            .accepting_rules
            .iter()
            .map(|rule| rule.map_or(0, |id| id + 1))
            .collect();

        // 2. 执行带自定义划分的 DFA 最小化
        let MinimizationResult { dfa, old_to_new } =
            self.dfa.minimize_with_partition(&initial_partition)?;

        // 3. 为新的 DFA 分配标签表
        let mut accepting_rules = vec![None; dfa.state_count()];

        // 4. 根据状态映射迁移规则标签
        for (old_state, new_state) in old_to_new.into_iter().enumerate() {
            if let Some(new_state) = new_state {
                accepting_rules[new_state] = self.accepting_rules[old_state];
            }
        }

        // 5. 构造最小化后的 LexerDfa
        Ok(Self::from_parts(dfa, accepting_rules))
    }

    pub(super) fn dead_states(&self) -> HashSet<StateId> {
        self.dfa.dead_states()
    }

    pub(super) fn runner(&self) -> DfaRunner<'_> {
        self.dfa.runner()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::nfa::LexerNfa;
    use crate::lexer::rule::LexerRule;
    use crate::lexer::token::TokenKind;

    fn rule(kind: TokenKind, pattern: &str) -> LexerRule {
        LexerRule::new(kind, pattern, false).unwrap()
    }

    fn build(rules: &[LexerRule]) -> LexerDfa {
        LexerNfa::new(rules).unwrap().to_dfa().unwrap()
    }

    // Returns the DFA state after consuming the entire input.
    fn state_after(lexer_dfa: &LexerDfa, input: &str) -> Option<StateId> {
        let mut runner = lexer_dfa.dfa.runner();

        for symbol in input.chars() {
            runner.step(symbol).ok()?;
        }

        Some(runner.current_state())
    }

    // Returns the winning rule for an entire input.
    fn matching_rule(lexer_dfa: &LexerDfa, input: &str) -> Option<RuleId> {
        let state = state_after(lexer_dfa, input)?;
        lexer_dfa.accepting_rule(state)
    }

    #[test]
    fn test_single_rule() {
        let lexer_dfa = build(&[rule(TokenKind::Integer, "[0-9]+")]);

        assert_eq!(matching_rule(&lexer_dfa, "123"), Some(0));
        assert_eq!(matching_rule(&lexer_dfa, "0"), Some(0));

        assert_eq!(matching_rule(&lexer_dfa, ""), None);
        assert_eq!(matching_rule(&lexer_dfa, "abc"), None);
        assert_eq!(matching_rule(&lexer_dfa, "12a"), None);
    }

    #[test]
    fn test_non_accepting_prefix() {
        let lexer_dfa = build(&[rule(TokenKind::KeywordInt, "int")]);

        let state = state_after(&lexer_dfa, "in").unwrap();

        assert!(!lexer_dfa.dfa.is_accepting(state));
        assert_eq!(lexer_dfa.accepting_rule(state), None);

        assert_eq!(matching_rule(&lexer_dfa, "int"), Some(0));
    }

    #[test]
    fn test_keyword_priority() {
        let lexer_dfa = build(&[
            rule(TokenKind::KeywordInt, "int"),
            rule(TokenKind::Identifier, "[a-z]+"),
        ]);

        assert_eq!(matching_rule(&lexer_dfa, "int"), Some(0));
        assert_eq!(matching_rule(&lexer_dfa, "integer"), Some(1));
        assert_eq!(matching_rule(&lexer_dfa, "abc"), Some(1));
    }

    #[test]
    fn test_reversed_priority() {
        let lexer_dfa = build(&[
            rule(TokenKind::Identifier, "[a-z]+"),
            rule(TokenKind::KeywordInt, "int"),
        ]);

        assert_eq!(matching_rule(&lexer_dfa, "int"), Some(0));
        assert_eq!(matching_rule(&lexer_dfa, "integer"), Some(0));
    }

    #[test]
    fn test_identical_rules() {
        let lexer_dfa = build(&[
            rule(TokenKind::KeywordInt, "int"),
            rule(TokenKind::Identifier, "int"),
        ]);

        assert_eq!(matching_rule(&lexer_dfa, "int"), Some(0));
        assert_eq!(matching_rule(&lexer_dfa, "in"), None);
    }

    #[test]
    fn test_overlapping_operators() {
        let lexer_dfa = build(&[rule(TokenKind::Assign, "="), rule(TokenKind::Equal, "==")]);

        assert_eq!(matching_rule(&lexer_dfa, "="), Some(0));
        assert_eq!(matching_rule(&lexer_dfa, "=="), Some(1));
        assert_eq!(matching_rule(&lexer_dfa, "==="), None);
    }

    #[test]
    fn test_dead_state_has_no_rule() {
        let lexer_dfa = build(&[rule(TokenKind::Identifier, "ab")]);

        // Both characters belong to the alphabet,
        // but "aa" cannot lead to an accepting state.
        let state = state_after(&lexer_dfa, "aa").unwrap();

        assert!(!lexer_dfa.dfa.is_accepting(state));
        assert_eq!(lexer_dfa.accepting_rule(state), None);

        assert_eq!(matching_rule(&lexer_dfa, "aab"), None);
    }

    #[test]
    fn test_unicode_rules() {
        let lexer_dfa = build(&[
            rule(TokenKind::Identifier, "你好"),
            rule(TokenKind::Identifier, "你"),
        ]);

        assert_eq!(matching_rule(&lexer_dfa, "你好"), Some(0));
        assert_eq!(matching_rule(&lexer_dfa, "你"), Some(1));
        assert_eq!(matching_rule(&lexer_dfa, "好"), None);
    }

    #[test]
    fn test_accepting_rules_invariants() {
        let rules = [
            rule(TokenKind::KeywordInt, "int"),
            rule(TokenKind::Identifier, "[a-zA-Z_][a-zA-Z0-9_]*"),
            rule(TokenKind::Integer, "[0-9]+"),
            rule(TokenKind::Assign, "="),
            rule(TokenKind::Equal, "=="),
        ];

        let lexer_dfa = build(&rules);
        let state_count = lexer_dfa.dfa.state_count();

        assert_eq!(lexer_dfa.accepting_rules.len(), state_count);

        for state in 0..state_count {
            let rule_id = lexer_dfa.accepting_rule(state);

            assert_eq!(lexer_dfa.dfa.is_accepting(state), rule_id.is_some());

            if let Some(id) = rule_id {
                assert!(id < rules.len());
            }
        }
    }

    // ==========================================
    // Labeled DFA minimization
    // ==========================================

    #[test]
    fn test_minimize_distinct_rules() {
        let original = build(&[
            rule(TokenKind::Identifier, "a"),
            rule(TokenKind::Identifier, "b"),
        ]);

        let minimized = original.minimize().unwrap();

        assert_eq!(matching_rule(&minimized, "a"), Some(0));
        assert_eq!(matching_rule(&minimized, "b"), Some(1));

        // Different rule labels must prevent merging.
        assert_ne!(state_after(&minimized, "a"), state_after(&minimized, "b"),);

        assert_eq!(matching_rule(&minimized, ""), None);
        assert_eq!(matching_rule(&minimized, "ab"), None);
    }

    #[test]
    fn test_minimize_equivalent_states() {
        let original = build(&[rule(TokenKind::Identifier, "a|b")]);

        let minimized = original.minimize().unwrap();

        // Equivalent states with the same output may merge.
        assert_eq!(state_after(&minimized, "a"), state_after(&minimized, "b"),);

        assert!(minimized.dfa.state_count() < original.dfa.state_count());

        assert_eq!(matching_rule(&minimized, "a"), Some(0));
        assert_eq!(matching_rule(&minimized, "b"), Some(0));
    }

    #[test]
    fn test_minimize_propagates_label_distinctions() {
        let original = build(&[
            rule(TokenKind::Identifier, "ab"),
            rule(TokenKind::Identifier, "cb"),
        ]);

        let minimized = original.minimize().unwrap();

        // Both prefix states have no output.
        assert_eq!(matching_rule(&minimized, "a"), None);
        assert_eq!(matching_rule(&minimized, "c"), None);

        // But their future outputs differ.
        assert_ne!(state_after(&minimized, "a"), state_after(&minimized, "c"),);

        assert_eq!(matching_rule(&minimized, "ab"), Some(0));
        assert_eq!(matching_rule(&minimized, "cb"), Some(1));
    }

    #[test]
    fn test_minimize_preserves_priority() {
        let original = build(&[
            rule(TokenKind::KeywordInt, "int"),
            rule(TokenKind::Identifier, "[a-z]+"),
            rule(TokenKind::Integer, "[0-9]+"),
        ]);

        let minimized = original.minimize().unwrap();

        assert_eq!(matching_rule(&minimized, "int"), Some(0));
        assert_eq!(matching_rule(&minimized, "in"), Some(1));
        assert_eq!(matching_rule(&minimized, "integer"), Some(1));
        assert_eq!(matching_rule(&minimized, "123"), Some(2));

        assert_eq!(matching_rule(&minimized, ""), None);
        assert_eq!(matching_rule(&minimized, "123abc"), None);
    }

    #[test]
    fn test_minimize_accepting_rules_invariants() {
        let original = build(&[
            rule(TokenKind::KeywordInt, "int"),
            rule(TokenKind::Identifier, "[a-z]+"),
            rule(TokenKind::Integer, "[0-9]+"),
        ]);

        let minimized = original.minimize().unwrap();

        assert_eq!(minimized.accepting_rules.len(), minimized.dfa.state_count(),);

        for state in 0..minimized.dfa.state_count() {
            let output = minimized.accepting_rule(state);

            assert_eq!(minimized.dfa.is_accepting(state), output.is_some(),);

            if let Some(rule_id) = output {
                assert!(rule_id < 3);
            }
        }
    }

    #[test]
    fn test_minimize_preserves_outputs_exhaustively() {
        let original = build(&[
            rule(TokenKind::Identifier, "ab"),
            rule(TokenKind::Identifier, "a+b"),
            rule(TokenKind::Identifier, "b+"),
            rule(TokenKind::Identifier, "a"),
        ]);

        let minimized = original.minimize().unwrap();

        // Generate all strings of length 0..=5
        // over the alphabet {a, b, x}.
        let mut inputs = vec![String::new()];

        for _ in 0..5 {
            let next: Vec<String> = inputs
                .iter()
                .flat_map(|prefix| {
                    ['a', 'b', 'x'].into_iter().map(move |ch| {
                        let mut input = prefix.clone();
                        input.push(ch);
                        input
                    })
                })
                .collect();

            inputs.extend(next);
        }

        for input in inputs {
            assert_eq!(
                matching_rule(&original, &input),
                matching_rule(&minimized, &input),
                "Output changed for input {input:?}",
            );
        }
    }

    #[test]
    fn test_minimize_idempotent() {
        let original = build(&[
            rule(TokenKind::KeywordInt, "int"),
            rule(TokenKind::Identifier, "[a-z]+"),
            rule(TokenKind::Integer, "[0-9]+"),
        ]);

        let first = original.minimize().unwrap();
        let second = first.minimize().unwrap();

        assert_eq!(first.dfa.state_count(), second.dfa.state_count(),);

        for input in ["", "int", "in", "integer", "abc", "123", "12a", "@"] {
            assert_eq!(matching_rule(&first, input), matching_rule(&second, input),);
        }
    }

    #[test]
    fn test_minimize_removes_unreachable_labels() {
        use std::collections::{HashMap, HashSet};

        let dfa = Dfa::new(
            4,
            HashSet::from(['a']),
            HashMap::from([((0, 'a'), 1), ((1, 'a'), 2), ((2, 'a'), 2), ((3, 'a'), 3)]),
            0,
            HashSet::from([1, 3]),
        )
        .unwrap();

        let original = LexerDfa::from_parts(dfa, vec![None, Some(0), None, Some(1)]);

        let minimized = original.minimize().unwrap();

        assert_eq!(minimized.dfa.state_count(), 3);

        assert!(!minimized.accepting_rules.contains(&Some(1)));

        assert_eq!(matching_rule(&minimized, "a"), Some(0));
        assert_eq!(matching_rule(&minimized, ""), None);
        assert_eq!(matching_rule(&minimized, "aa"), None);
    }
}
