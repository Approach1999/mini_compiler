use mini_compiler::{
    grammar::{
        Grammar, GrammarError, Production as P,
        Symbol::{Nonterminal as N, Terminal as T},
        TerminalSet,
    },
    lexer::token::TokenKind,
};

fn chars(set: &TerminalSet<char>) -> String {
    set.iter().copied().collect()
}

#[test]
fn nullable_chain_and_sequence_first() {
    let g = Grammar::new(
        'S',
        [
            P::new('S', [N('A'), N('B'), N('C')]),
            P::new('A', [T('a')]),
            P::new('A', []),
            P::new('B', [T('b')]),
            P::new('B', []),
            P::new('C', [T('c')]),
            P::new('C', []),
        ],
    )
    .unwrap();
    let sets = g.analyze();
    for n in g.nonterminals() {
        assert_eq!(sets.nullable(n), Some(true));
        assert!(sets.follow(n).unwrap().eof);
    }
    assert_eq!(chars(&sets.first(&'S').unwrap().terminals), "abc");
    for (n, expected) in [('S', ""), ('A', "bc"), ('B', "c"), ('C', "")] {
        assert_eq!(chars(&sets.follow(&n).unwrap().terminals), expected);
    }
    let empty = sets.first_of(&[]).unwrap();
    assert!(empty.nullable && empty.terminals.is_empty());
    let prefix = sets.first_of(&[N('B'), T('a'), N('C')]).unwrap();
    assert!(!prefix.nullable);
    assert_eq!(chars(&prefix.terminals), "ab");
    assert!(sets.first_of(&[T('a'), T('?')]).is_none());
    assert!(sets.first_of(&[N('X')]).is_none());
    assert!(sets.follow(&'X').is_none());
}

#[test]
fn left_recursive_expression_grammar() {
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
    let sets = g.analyze();
    for (n, follow) in [('E', "+)"), ('T', "+*)"), ('F', "+*)")] {
        assert_eq!(sets.nullable(&n), Some(false));
        assert_eq!(chars(&sets.first(&n).unwrap().terminals), "(i");
        let actual = sets.follow(&n).unwrap();
        assert_eq!(chars(&actual.terminals), follow);
        assert!(actual.eof);
    }
}

#[test]
fn mutual_recursion_and_eof_are_independent_of_literal_dollar() {
    // 将开始产生式放在最后，确保 FOLLOW 需要多轮传播。
    let g = Grammar::new(
        'S',
        [
            P::new('A', [N('B')]),
            P::new('B', [N('A')]),
            P::new('A', []),
            P::new('B', [T('x')]),
            P::new('S', [N('A'), T('$')]),
        ],
    )
    .unwrap();
    let sets = g.analyze();
    for n in ['A', 'B'] {
        let first = sets.first(&n).unwrap();
        assert!(first.nullable);
        assert_eq!(chars(&first.terminals), "x");
        let follow = sets.follow(&n).unwrap();
        assert!(!follow.eof);
        assert_eq!(chars(&follow.terminals), "$");
    }
    assert_eq!(sets.nullable(&'S'), Some(false));
    assert_eq!(chars(&sets.first(&'S').unwrap().terminals), "x$");
    assert!(sets.follow(&'S').unwrap().eof);
}

#[test]
fn no_terminals_and_unproductive_cycle() {
    let g = Grammar::<char, _>::new(
        'S',
        [
            P::new('S', [N('A')]),
            P::new('A', []),
            P::new('X', [N('X')]),
        ],
    )
    .unwrap();
    let sets = g.analyze();
    assert!(g.terminals().is_empty());
    assert_eq!(sets.nullable(&'S'), Some(true));
    assert!(sets.follow(&'A').unwrap().eof);
    assert_eq!(sets.nullable(&'X'), Some(false));
    assert!(sets.first(&'X').unwrap().terminals.is_empty());
    assert!(!sets.follow(&'X').unwrap().eof);
}

#[test]
fn large_alphabet_and_many_nonterminals() {
    let mut rules = vec![P::new(0, [N(1), N(2)]), P::new(1, [])];
    for t in 0..300 {
        rules.push(P::new(2, [N(t + 3)]));
        rules.push(P::new(t + 3, [T(t)]));
    }
    let g = Grammar::new(0, rules).unwrap();
    let sets = g.analyze();
    assert_eq!(g.nonterminals().len(), 303);
    let first = &sets.first(&0).unwrap().terminals;
    let follow = &sets.follow(&1).unwrap().terminals;
    assert_eq!(first.len(), 300);
    assert!(first.iter().copied().eq(0..300));
    assert!(follow.iter().copied().eq(0..300));
    assert!(follow.contains(&128) && follow.contains(&299));
    assert!(!follow.contains(&300));
    assert!(!sets.follow(&1).unwrap().eof);
    assert!(sets.follow(&302).unwrap().eof);
}

#[test]
fn token_kinds_and_production_ids() {
    use TokenKind::{Float, Integer, Minus};
    let g = Grammar::new(
        "expr",
        [
            P::new("expr", [N("atom")]),
            P::new("atom", [T(Integer)]),
            P::new("expr", [T(Minus), N("expr")]),
            P::new("atom", [T(Float)]),
        ],
    )
    .unwrap();
    assert_eq!(g.productions().len(), 4);
    assert_eq!(g.nonterminals(), &["expr", "atom"]);
    assert_eq!(g.terminals(), &[Integer, Minus, Float]);
    assert!(g.productions_for(&"unknown").is_empty());
    let ids = g.productions_for(&"atom");
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0].index(), 1);
    assert_eq!(ids[1].index(), 3);
    assert_eq!(g.production(ids[1]).rhs, [T(Float)]);
    let sets = g.analyze();
    let first = &sets.first(&"expr").unwrap().terminals;
    assert!(first.iter().copied().eq([Integer, Minus, Float]));
    assert!(!first.contains(&TokenKind::KeywordIf));
}

#[test]
fn undefined_symbols_are_rejected() {
    assert!(matches!(
        Grammar::<char, _>::new('S', []),
        Err(GrammarError::UndefinedStart('S'))
    ));
    assert!(matches!(
        Grammar::new('S', [P::new('S', [T('X'), N('X')])]),
        Err(GrammarError::UndefinedNonterminal('X'))
    ));
}
