use std::collections::HashMap;

use crate::automata::StateId;
use crate::automata::nfa::{DeterminizationResult, Nfa};
use crate::lexer::dfa::LexerDfa;
use crate::regex::ast::Regex;
use crate::regex::thompson::{MultiRegexResult, compile_many};

use super::LexerBuildError;
use super::rule::{LexerRule, RuleId};

pub struct LexerNfa {
    nfa: Nfa,
    accepting_rules: HashMap<StateId, RuleId>,
}

impl LexerNfa {
    pub fn new(rules: &[LexerRule]) -> Result<Self, LexerBuildError> {
        // 1. 检查规则列表是否为空
        if rules.is_empty() {
            return Err(LexerBuildError::EmptyRules);
        }
        // 2. 提取 Regex 引用
        let regexes: Vec<&Regex> = rules.iter().map(|rule| &rule.regex).collect();

        // 3. 构造合并 NFA
        let MultiRegexResult {
            nfa,
            accepting_states,
        } = compile_many(&regexes)?;

        // 4. 获取初始 ε 闭包
        let initial_states = nfa.initial_states();

        // 5. 检查可空规则
        for rule_id in 0..accepting_states.len() {
            if initial_states.contains(&accepting_states[rule_id]) {
                return Err(LexerBuildError::NullableRule(rule_id));
            }
        }

        // 6. 建立接受状态到 RuleId 的映射
        let accepting_rules: HashMap<StateId, RuleId> = accepting_states
            .into_iter()
            .enumerate()
            .map(|(rule_id, state)| (state, rule_id))
            .collect();

        Ok(Self {
            nfa,
            accepting_rules,
        })
    }
    pub fn to_dfa(&self) -> Result<LexerDfa, LexerBuildError> {
        // 1. 执行子集构造
        let DeterminizationResult { dfa, subsets } = self.nfa.determinize()?;

        // 2. 为每个 DFA 状态选择优先级最高的规则
        let accepting_rules: Vec<Option<RuleId>> = subsets
            .iter()
            .map(|subset| {
                subset
                    .iter()
                    .filter_map(|state| self.accepting_rules.get(state).copied())
                    .min()
            })
            .collect();

        // 3. 构造 LexerDfa
        Ok(LexerDfa::from_parts(dfa, accepting_rules))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::token::TokenKind;

    fn rule(kind: TokenKind, pattern: &str) -> LexerRule {
        LexerRule::new(kind, pattern, false).unwrap()
    }

    #[test]
    fn test_empty_rules() {
        assert!(matches!(
            LexerNfa::new(&[]),
            Err(LexerBuildError::EmptyRules)
        ));
    }

    #[test]
    fn test_single_rule() {
        let rules = [rule(TokenKind::Integer, "[0-9]+")];

        let lexer_nfa = LexerNfa::new(&rules).unwrap();

        assert_eq!(lexer_nfa.accepting_rules.len(), 1);
        assert!(lexer_nfa.nfa.recognize("123"));
        assert!(!lexer_nfa.nfa.recognize(""));
        assert!(!lexer_nfa.nfa.recognize("abc"));
    }

    #[test]
    fn test_multiple_rules() {
        let rules = [
            rule(TokenKind::KeywordInt, "int"),
            rule(TokenKind::Identifier, "[a-zA-Z_][a-zA-Z0-9_]*"),
            rule(TokenKind::Integer, "[0-9]+"),
        ];

        let lexer_nfa = LexerNfa::new(&rules).unwrap();

        assert_eq!(lexer_nfa.accepting_rules.len(), 3);

        for input in ["int", "integer", "_count", "123"] {
            assert!(lexer_nfa.nfa.recognize(input));
        }

        for input in ["", "@", "123abc"] {
            assert!(!lexer_nfa.nfa.recognize(input));
        }

        let mut ids: Vec<RuleId> = lexer_nfa.accepting_rules.values().copied().collect();

        ids.sort_unstable();

        assert_eq!(ids, vec![0, 1, 2]);
    }

    #[test]
    fn test_nullable_rule() {
        let rules = [
            rule(TokenKind::Integer, "[0-9]+"),
            rule(TokenKind::Identifier, "a*"),
        ];

        assert!(matches!(
            LexerNfa::new(&rules),
            Err(LexerBuildError::NullableRule(1))
        ));
    }

    #[test]
    fn test_nullable_rule_variants() {
        for pattern in ["", "()", "a*", "a?", "a|", "(a?)+", "(a*)(b?)"] {
            let rules = [rule(TokenKind::Identifier, pattern)];

            assert!(
                matches!(LexerNfa::new(&rules), Err(LexerBuildError::NullableRule(0))),
                "Nullable pattern not rejected: {pattern:?}"
            );
        }
    }

    #[test]
    fn test_first_nullable_rule_reported() {
        let rules = [
            rule(TokenKind::Integer, "[0-9]+"),
            rule(TokenKind::Identifier, "a*"),
            rule(TokenKind::Whitespace, " *"),
        ];

        assert!(matches!(
            LexerNfa::new(&rules),
            Err(LexerBuildError::NullableRule(1))
        ));
    }

    #[test]
    fn test_nullable_skip_rule_rejected() {
        let rules = [LexerRule::new(TokenKind::Whitespace, r"[ \t\n]*", true).unwrap()];

        assert!(matches!(
            LexerNfa::new(&rules),
            Err(LexerBuildError::NullableRule(0))
        ));
    }

    #[test]
    fn test_identical_rules_keep_distinct_ids() {
        let rules = [
            rule(TokenKind::Identifier, "a"),
            rule(TokenKind::Identifier, "a"),
        ];

        let lexer_nfa = LexerNfa::new(&rules).unwrap();

        assert_eq!(lexer_nfa.accepting_rules.len(), 2);

        assert!(lexer_nfa.accepting_rules.values().any(|&id| id == 0));

        assert!(lexer_nfa.accepting_rules.values().any(|&id| id == 1));
    }

    #[test]
    fn test_accepting_rule_mapping() {
        let rules = [
            rule(TokenKind::KeywordInt, "int"),
            rule(TokenKind::Identifier, "[a-zA-Z_][a-zA-Z0-9_]*"),
            rule(TokenKind::Integer, "[0-9]+"),
        ];

        let lexer_nfa = LexerNfa::new(&rules).unwrap();
        let result = lexer_nfa.nfa.determinize().unwrap();

        // Every accepting DFA state must contain at least
        // one labeled NFA state, and vice versa.
        for (state, subset) in result.subsets.iter().enumerate() {
            let has_rule = subset
                .iter()
                .any(|nfa_state| lexer_nfa.accepting_rules.contains_key(nfa_state));

            assert_eq!(result.dfa.is_accepting(state), has_rule,);
        }

        // Verify the labels reached by concrete inputs.
        for (input, expected) in [("int", vec![0, 1]), ("integer", vec![1]), ("123", vec![2])] {
            let mut state = 0;

            for symbol in input.chars() {
                state = result.dfa.transition(state, symbol).unwrap();
            }

            let mut matched: Vec<RuleId> = result.subsets[state]
                .iter()
                .filter_map(|q| lexer_nfa.accepting_rules.get(q).copied())
                .collect();

            matched.sort_unstable();

            assert_eq!(matched, expected);
        }
    }
}
