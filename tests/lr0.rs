use mini_compiler::{
    grammar::{
        Grammar, Production as P,
        Symbol::{self, Nonterminal as N, Terminal as T},
    },
    lr::{Lr0Automaton, Lr0Item},
};
use std::collections::HashSet;

type Item = Lr0Item<char, char>;
type Cfg = Grammar<char, char>;

// 仅用于对照测试。直接按文法展开项目，不依赖 NFA、项目编号或 DFA。
fn closure(g: &Cfg, mut set: HashSet<Item>) -> HashSet<Item> {
    let mut pending: Vec<_> = set.iter().copied().collect();
    while let Some(item) = pending.pop() {
        let n = match item {
            Item::Start => *g.start(),
            Item::Rule { production, dot } => match g.production(production).rhs.get(dot) {
                Some(N(n)) => *n,
                _ => continue,
            },
            Item::Accept => continue,
        };
        for (production, rule) in g.productions() {
            let next = Item::Rule { production, dot: 0 };
            if rule.lhs == n && set.insert(next) {
                pending.push(next);
            }
        }
    }
    set
}

fn goto_set(g: &Cfg, set: &[Item], symbol: Symbol<char, char>) -> HashSet<Item> {
    let mut moved = HashSet::new();
    for &item in set {
        match item {
            Item::Start if symbol == N(*g.start()) => {
                moved.insert(Item::Accept);
            }
            Item::Rule { production, dot }
                if g.production(production).rhs.get(dot) == Some(&symbol) =>
            {
                moved.insert(Item::Rule {
                    production,
                    dot: dot + 1,
                });
            }
            _ => {}
        }
    }
    closure(g, moved)
}

fn check_collection(g: &Cfg) -> Lr0Automaton<'_, char, char> {
    let lr = Lr0Automaton::new(g).unwrap();
    let items = |id| lr.state(id).items.iter().copied().collect::<HashSet<_>>();
    assert_eq!(items(lr.start()), closure(g, HashSet::from([Item::Start])));
    let mut seen = HashSet::new();
    let mut pending = vec![lr.start()];
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let state = lr.state(id);
        let actual = items(id);
        assert!(!actual.is_empty());
        assert_eq!(actual.len(), state.items.len());
        for other in 0..id {
            assert_ne!(actual, items(other), "duplicate item set");
        }
        let mut edges = 0;
        for x in g
            .terminals()
            .iter()
            .copied()
            .map(T)
            .chain(g.nonterminals().iter().copied().map(N))
        {
            let expected = goto_set(g, &state.items, x);
            let target = lr.transition(id, &x);
            if expected.is_empty() {
                assert_eq!(target, None);
            } else {
                let target = target.unwrap();
                assert_eq!(items(target), expected, "GOTO({id}, {x:?})");
                pending.push(target);
                edges += 1;
            }
        }
        assert_eq!(state.transitions.len(), edges);
    }
    assert_eq!(seen.len(), lr.state_count());
    assert_eq!(
        lr.states().filter(|(id, _)| lr.is_accepting(*id)).count(),
        1
    );
    lr
}

#[test]
fn classic_expression_grammar_preserves_shift_and_reduction() {
    let g = Grammar::new(
        'E',
        [
            P::new('E', [N('E'), T('+'), N('T')]),
            P::new('E', [N('T')]),
            P::new('T', [N('T'), T('*'), N('F')]),
            P::new('T', [N('F')]),
            P::new('F', [T('('), N('E'), T(')')]),
            P::new('F', [T('i')]),
        ],
    )
    .unwrap();
    let lr = check_collection(&g);
    assert_eq!(lr.state_count(), 12);
    assert_eq!(lr.state(lr.start()).items.len(), 7);
    let accept = lr.transition(lr.start(), &N('E')).unwrap();
    assert!(lr.is_accepting(accept));
    assert_eq!(lr.reductions(accept).count(), 0);
    assert!(lr.transition(accept, &T('+')).is_some());
    let t = lr.transition(lr.start(), &N('T')).unwrap();
    assert_eq!(
        lr.reductions(t).collect::<Vec<_>>(),
        [g.productions_for(&'E')[1]]
    );
    assert!(lr.transition(t, &T('*')).is_some());
    let again = Lr0Automaton::new(&g).unwrap();
    assert!(lr.states().eq(again.states()));
}

#[test]
fn epsilon_is_a_reduction_not_a_free_dot_advance() {
    let g = Grammar::new(
        'S',
        [
            P::new('S', [N('A'), T('b')]),
            P::new('A', []),
            P::new('A', [N('B')]),
            P::new('B', [N('A')]),
        ],
    )
    .unwrap();
    let lr = check_collection(&g);
    let start = lr.start();
    assert_eq!(
        lr.reductions(start).collect::<Vec<_>>(),
        [g.productions_for(&'A')[0]]
    );
    assert_eq!(lr.transition(start, &T('b')), None);
    let a = lr.transition(start, &N('A')).unwrap();
    assert!(lr.transition(a, &T('b')).is_some());
}

#[test]
fn empty_language_alphabet_and_unreachable_rules() {
    let g = Grammar::<char, _>::new('S', [P::new('Z', [N('Z')]), P::new('S', [])]).unwrap();
    let lr = check_collection(&g);
    assert_eq!(lr.state_count(), 2);
    assert_eq!(lr.state(lr.start()).items.len(), 2);
    assert_eq!(lr.transition(lr.start(), &N('Z')), None);
    assert_eq!(lr.reductions(lr.start()).count(), 1);
    assert!(!lr.is_accepting(lr.start()));
}

#[test]
fn duplicate_productions_retain_distinct_reduction_ids() {
    let g = Grammar::new('S', [P::new('S', [T('S')]), P::new('S', [T('S')])]).unwrap();
    let lr = check_collection(&g);
    let t = lr.transition(lr.start(), &T('S')).unwrap();
    assert!(!lr.is_accepting(t));
    assert_eq!(
        lr.reductions(t).collect::<Vec<_>>(),
        g.productions_for(&'S')
    );
    assert_eq!(lr.state_count(), 3);
}

#[test]
fn owned_symbols_and_nonproductive_cycles_keep_nonempty_states() {
    let g = Grammar::new(
        String::from("S"),
        [
            P::new(String::from("S"), [N(String::from("A"))]),
            P::new(
                String::from("A"),
                [T(String::from("id")), N(String::from("A"))],
            ),
        ],
    )
    .unwrap();
    let lr = Lr0Automaton::new(&g).unwrap();
    let id = T(String::from("id"));
    let next = lr.transition(lr.start(), &id).unwrap();
    assert_eq!(lr.transition(next, &id), Some(next));
    assert_eq!(lr.state_count(), 5);
}
