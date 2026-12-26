use mini_compiler::automata::{
    dfa::{Dfa, DfaRunError},
    nfa::{Nfa, NfaRunError},
};
use std::collections::{HashMap, HashSet};

// 同一编号的终结符和非终结符必须能在同一字母表里区分。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Symbol {
    Terminal(u16),
    Nonterminal(u16),
}

#[test]
fn grammar_symbols_preserve_epsilon_closure_and_item_sets() {
    let t = Symbol::Terminal(1);
    let n = Symbol::Nonterminal(1);
    let nfa = Nfa::new(
        4,
        HashSet::from([t, n]),
        HashMap::from([
            ((0, None), HashSet::from([1])),
            ((0, Some(n)), HashSet::from([2])),
            ((1, Some(t)), HashSet::from([3])),
        ]),
        0,
        HashSet::from([2, 3]),
    )
    .unwrap();
    let result = nfa.determinize().unwrap();
    let dfa = result.dfa;
    let initial = dfa.runner().current_state();
    assert_eq!(result.subsets[initial], HashSet::from([0, 1]));
    let after_t = dfa.transition(initial, t).unwrap();
    let after_n = dfa.transition(initial, n).unwrap();
    assert_eq!(result.subsets[after_t], HashSet::from([3]));
    assert_eq!(result.subsets[after_n], HashSet::from([2]));

    let minimal = dfa.minimize_with_mapping().unwrap();
    assert_eq!(minimal.old_to_new[after_t], minimal.old_to_new[after_n]);
    assert_eq!(minimal.dfa.state_count(), 3);
    let mut partition = vec![0; dfa.state_count()];
    partition[after_n] = 1;
    let separate = dfa.minimize_with_partition(&partition).unwrap();
    assert_ne!(separate.old_to_new[after_t], separate.old_to_new[after_n]);
    for input in [
        vec![],
        vec![t],
        vec![n],
        vec![n, t],
        vec![Symbol::Terminal(2)],
    ] {
        let expected = input == [t] || input == [n];
        assert_eq!(nfa.recognize_symbols(input.iter().copied()), expected);
        assert_eq!(dfa.recognize_symbols(input.iter().copied()), expected);
        assert_eq!(minimal.dfa.recognize_symbols(input), expected);
    }
}

#[test]
fn owned_symbols_survive_conversion_and_runner_errors() {
    let id = String::from("identifier");
    let nfa = Nfa::new(
        2,
        HashSet::from([id.clone()]),
        HashMap::from([((0, Some(id.clone())), HashSet::from([1]))]),
        0,
        HashSet::from([1]),
    )
    .unwrap();
    let dfa: Dfa<String> = nfa.to_dfa().unwrap().minimize().unwrap();
    let mut a = nfa.runner();
    let mut b = dfa.runner();
    a.step(id.clone()).unwrap();
    b.step(id).unwrap();
    assert_eq!(
        a.step("bad".into()),
        Err(NfaRunError::InvalidSymbol("bad".into()))
    );
    assert_eq!(
        b.step("bad".into()),
        Err(DfaRunError::InvalidSymbol("bad".into()))
    );
    assert!(a.is_accepting() && b.is_accepting());
    a.reset();
    b.reset();
    assert!(!a.is_accepting() && !b.is_accepting());
}

#[test]
fn running_an_automaton_does_not_require_clone() {
    #[derive(Debug, PartialEq, Eq, Hash)]
    struct SymbolId(usize);
    let dfa = Dfa::new(
        1,
        HashSet::from([SymbolId(7)]),
        HashMap::from([((0, SymbolId(7)), 0)]),
        0,
        HashSet::from([0]),
    )
    .unwrap();
    let nfa = Nfa::new(
        1,
        HashSet::from([SymbolId(7)]),
        HashMap::from([((0, Some(SymbolId(7))), HashSet::from([0]))]),
        0,
        HashSet::from([0]),
    )
    .unwrap();
    assert!(dfa.recognize_symbols([SymbolId(7)]));
    assert!(nfa.recognize_symbols([SymbolId(7)]));
}
