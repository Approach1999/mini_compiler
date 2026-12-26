use mini_compiler::{
    grammar::{
        Grammar, Production as P,
        Symbol::{Nonterminal as N, Terminal as T},
    },
    lr::{
        Action::{Accept, Reduce, Shift},
        ConflictKind::{AcceptReduce, ReduceReduce, ShiftReduce},
        Lookahead::{Eof, Terminal},
        Lr0Automaton, ParseTable,
        TableStrategy::{Lr0, Slr1},
    },
};

#[test]
fn shift_goto_and_accept_match_the_automaton() {
    // '$' 是普通终结符，在两种策略中都必须与 EOF 区分。
    let g = Grammar::new('S', [P::new('S', [T('$')])]).unwrap();
    let lr = Lr0Automaton::new(&g).unwrap();
    let start = lr.start();
    let shifted = lr.transition(start, &T('$')).unwrap();
    let accepted = lr.transition(start, &N('S')).unwrap();
    let reduction = Reduce(g.productions_for(&'S')[0]);
    for strategy in [Lr0, Slr1] {
        let table = ParseTable::new(&lr, strategy);
        assert_eq!(table.strategy(), strategy);
        assert_eq!(table.state_count(), lr.state_count());
        assert!(table.conflicts().is_empty());
        assert_eq!(
            table.action(start, &Terminal('$')),
            Ok(Some(&Shift(shifted)))
        );
        assert_eq!(table.action(start, &Eof), Ok(None));
        assert_eq!(table.go_to(start, &'S'), Some(accepted));
        assert_eq!(table.go_to(start, &'X'), None);
        assert_eq!(table.action(accepted, &Eof), Ok(Some(&Accept)));
        assert_eq!(table.action(accepted, &Terminal('$')), Ok(None));
        assert_eq!(table.action(shifted, &Eof), Ok(Some(&reduction)));
        assert_eq!(
            table.action(shifted, &Terminal('$')),
            Ok((strategy == Lr0).then_some(&reduction))
        );
        assert_eq!(table.action(shifted, &Terminal('x')), Ok(None));
        assert_eq!(table.go_to(shifted, &'S'), None);
    }
}

#[test]
fn expression_grammar_slr_removes_exactly_two_shift_reduce_conflicts() {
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
    let lr = Lr0Automaton::new(&g).unwrap();
    let full = ParseTable::new(&lr, Lr0);
    let slr = ParseTable::new(&lr, Slr1);
    assert_eq!(full.conflicts().len(), 2);
    assert!(slr.conflicts().is_empty());
    for c in full.conflicts() {
        assert_eq!(c.kinds(), [ShiftReduce]);
        assert_eq!(c.lookahead, Terminal('*'));
        assert_eq!(full.action(c.state, &c.lookahead), Err(c));
        let target = lr.transition(c.state, &T('*')).unwrap();
        let reduction = lr.reductions(c.state).next().unwrap();
        assert_eq!(g.production(reduction).lhs, 'E');
        assert_eq!(c.actions, [Shift(target), Reduce(reduction)]);
        assert_eq!(slr.action(c.state, &c.lookahead), Ok(Some(&Shift(target))));
        for t in [Terminal('+'), Terminal(')'), Eof] {
            assert_eq!(slr.action(c.state, &t), Ok(Some(&Reduce(reduction))));
        }
    }
    for (state, _) in lr.states() {
        for n in g.nonterminals() {
            let target = lr.transition(state, &N(*n));
            assert_eq!(full.go_to(state, n), target);
            assert_eq!(slr.go_to(state, n), target);
        }
    }
}

#[test]
fn disjoint_follow_sets_separate_two_reductions() {
    let g = Grammar::new(
        'S',
        [
            P::new('S', [N('A'), T('a')]),
            P::new('S', [N('B'), T('b')]),
            P::new('A', [T('x')]),
            P::new('B', [T('x')]),
        ],
    )
    .unwrap();
    let lr = Lr0Automaton::new(&g).unwrap();
    let state = lr.transition(lr.start(), &T('x')).unwrap();
    let full = ParseTable::new(&lr, Lr0);
    let slr = ParseTable::new(&lr, Slr1);
    assert_eq!(full.conflicts().len(), 4);
    assert!(slr.conflicts().is_empty());
    let a = Reduce(g.productions_for(&'A')[0]);
    let b = Reduce(g.productions_for(&'B')[0]);
    for c in full.conflicts() {
        assert_eq!(c.state, state);
        assert_eq!(c.kinds(), [ReduceReduce]);
        assert_eq!(c.actions, [a, b]);
    }
    assert_eq!(slr.action(state, &Terminal('a')), Ok(Some(&a)));
    assert_eq!(slr.action(state, &Terminal('b')), Ok(Some(&b)));
    assert_eq!(slr.action(state, &Terminal('x')), Ok(None));
    assert_eq!(slr.action(state, &Eof), Ok(None));
}

#[test]
fn ambiguous_slr_cell_preserves_shift_and_both_epsilon_reductions() {
    let g = Grammar::new(
        'S',
        [
            P::new('S', [T('x')]),
            P::new('S', [N('A'), T('x')]),
            P::new('S', [N('B'), T('x')]),
            P::new('A', []),
            P::new('B', []),
        ],
    )
    .unwrap();
    let lr = Lr0Automaton::new(&g).unwrap();
    let table = ParseTable::new(&lr, Slr1);
    let start = lr.start();
    let conflict = table.action(start, &Terminal('x')).unwrap_err();
    assert_eq!(table.conflicts(), std::slice::from_ref(conflict));
    assert_eq!(conflict.kinds(), [ShiftReduce, ReduceReduce]);
    assert_eq!(
        conflict.actions,
        [
            Shift(lr.transition(start, &T('x')).unwrap()),
            Reduce(g.productions_for(&'A')[0]),
            Reduce(g.productions_for(&'B')[0]),
        ]
    );
    assert_eq!(table.action(start, &Eof), Ok(None));
}

#[test]
fn accept_does_not_hide_a_reduction_on_eof() {
    let g = Grammar::<char, _>::new('S', [P::new('S', [N('S')]), P::new('S', [])]).unwrap();
    let lr = Lr0Automaton::new(&g).unwrap();
    for strategy in [Lr0, Slr1] {
        let table = ParseTable::new(&lr, strategy);
        let accept = table.go_to(lr.start(), &'S').unwrap();
        let conflict = table.action(accept, &Eof).unwrap_err();
        assert_eq!(conflict.kinds(), [AcceptReduce]);
        assert_eq!(
            conflict.actions,
            [Accept, Reduce(g.productions_for(&'S')[0])]
        );
        assert_eq!(
            table.action(lr.start(), &Eof),
            Ok(Some(&Reduce(g.productions_for(&'S')[1])))
        );
    }
}

#[test]
fn owned_symbols_and_identical_rhs_keep_distinct_productions() {
    let s = String::from("start");
    let id = String::from("identifier");
    let rule = P::new(s.clone(), [T(id.clone())]);
    let g = Grammar::new(s.clone(), [rule.clone(), rule]).unwrap();
    let lr = Lr0Automaton::new(&g).unwrap();
    let table = ParseTable::new(&lr, Slr1);
    let state = lr.transition(lr.start(), &T(id)).unwrap();
    let c = table.action(state, &Eof).unwrap_err();
    let ids = g.productions_for(&s);
    assert_eq!(c.actions, [Reduce(ids[0]), Reduce(ids[1])]);
    assert_eq!(c.kinds(), [ReduceReduce]);
    let rebuilt = ParseTable::new(&Lr0Automaton::new(&g).unwrap(), Slr1);
    assert_eq!(rebuilt.conflicts(), table.conflicts());
}
