use mini_compiler::{
    grammar::{
        Grammar, Production as P, ProductionId,
        Symbol::{Nonterminal as N, Terminal as T},
    },
    lr::{
        Lookahead::{Eof, Terminal},
        Lr0Automaton, LrParseError, LrParser, ParseTable, Rhs, SemanticActions,
        TableStrategy::{Lr0, Slr1},
    },
};

#[test]
fn both_strategies_handle_deep_reductions_and_reuse_after_failure() {
    let g = Grammar::new('S', [P::new('S', [T('a'), N('S')]), P::new('S', [T('$')])]).unwrap();
    let lr = Lr0Automaton::new(&g).unwrap();
    for strategy in [Lr0, Slr1] {
        let table = ParseTable::new(&lr, strategy);
        let parser = LrParser::new(&table).unwrap();
        assert!(parser.parse([]).is_err());
        assert!(parser.parse(['$', '$']).is_err());
        assert!(parser.parse(['$']).is_ok());
        let input = std::iter::repeat_n('a', 10_000).chain(['$']);
        assert!(parser.parse(input).is_ok());
    }
}

#[test]
fn syntax_error_reports_the_current_row_without_reading_past_the_bad_token() {
    let g = Grammar::new(
        'S',
        [P::new('S', [T('x'), T('z')]), P::new('S', [T('x'), T('a')])],
    )
    .unwrap();
    let lr = Lr0Automaton::new(&g).unwrap();
    let state = lr.transition(lr.start(), &T('x')).unwrap();
    for strategy in [Lr0, Slr1] {
        let table = ParseTable::new(&lr, strategy);
        let parser = LrParser::new(&table).unwrap();
        let expected_error = |found| LrParseError::Unexpected {
            state,
            position: 1,
            found,
            expected: vec![Terminal('z'), Terminal('a')],
        };
        assert_eq!(parser.parse(['x']), Err(expected_error(Eof)));
        let input = ['x', '?']
            .into_iter()
            .chain(std::iter::once_with(|| panic!("extra read")));
        assert_eq!(parser.parse(input), Err(expected_error(Terminal('?'))));
        assert!(
            matches!(parser.parse(['x', 'z', 'x']), Err(LrParseError::Unexpected {
            position: 2, found: Terminal('x'), expected, ..
        }) if expected == [Eof])
        );
    }
}

#[test]
fn conflicted_table_returns_all_conflicts_before_parsing() {
    let g = Grammar::new(
        'S',
        [
            P::new('S', [N('S'), T('+'), N('S')]),
            P::new('S', [N('S'), T('*'), N('S')]),
            P::new('S', [T('n')]),
        ],
    )
    .unwrap();
    let lr = Lr0Automaton::new(&g).unwrap();
    for strategy in [Lr0, Slr1] {
        let table = ParseTable::new(&lr, strategy);
        assert!(table.conflicts().len() > 1);
        assert_eq!(LrParser::new(&table).err(), Some(table.conflicts()));
    }
}

struct Eval;

impl SemanticActions<char, char> for Eval {
    type Payload = i64;
    type Value = i64;
    type Error = &'static str;

    fn shift(&mut self, t: char, value: i64) -> Result<i64, Self::Error> {
        if t == 'n' && value < 0 {
            return Err("negative literal");
        }
        Ok(value)
    }

    fn reduce(
        &mut self,
        id: ProductionId<char, char>,
        rhs: Rhs<'_, i64>,
    ) -> Result<i64, Self::Error> {
        match (id.index(), rhs.as_slice()) {
            (0, [l, _, r]) => Ok(l - r),
            (2, [l, _, r]) => l.checked_mul(*r).ok_or("overflow"),
            (1 | 3 | 5, [v]) | (4, [_, v, _]) => Ok(*v),
            _ => panic!("unexpected reduction"),
        }
    }
}

fn expression_table() -> ParseTable<char, char> {
    let g = Grammar::new(
        'E',
        [
            P::new('E', [N('E'), T('-'), N('T')]),
            P::new('E', [N('T')]),
            P::new('T', [N('T'), T('*'), N('F')]),
            P::new('T', [N('F')]),
            P::new('F', [T('('), N('E'), T(')')]),
            P::new('F', [T('n')]),
        ],
    )
    .unwrap();
    ParseTable::new(&Lr0Automaton::new(&g).unwrap(), Slr1)
}

#[test]
fn slr_evaluates_precedence_associativity_and_parentheses() {
    let table = expression_table();
    let parser = LrParser::new(&table).unwrap();
    let input = [
        ('n', 20),
        ('-', 0),
        ('n', 3),
        ('*', 0),
        ('n', 4),
        ('-', 0),
        ('n', 2),
    ];
    assert_eq!(parser.parse_with(input, &mut Eval), Ok(6));
    let grouped = [
        ('(', 0),
        ('n', 20),
        ('-', 0),
        ('n', 3),
        (')', 0),
        ('*', 0),
        ('n', 4),
    ];
    assert_eq!(parser.parse_with(grouped, &mut Eval), Ok(68));
}

#[test]
fn semantic_failure_preserves_the_error_and_input_position() {
    let table = expression_table();
    let parser = LrParser::new(&table).unwrap();
    let input = [('n', 1), ('-', 0), ('n', -1)]
        .into_iter()
        .chain(std::iter::once_with(|| panic!("extra read")));
    assert_eq!(
        parser.parse_with(input, &mut Eval),
        Err(LrParseError::Semantic {
            position: 2,
            error: "negative literal",
        })
    );
    let input = [('n', i64::MAX), ('*', 0), ('n', 2)];
    assert_eq!(
        parser.parse_with(input, &mut Eval),
        Err(LrParseError::Semantic {
            position: 3,
            error: "overflow",
        })
    );
}

struct List;
struct Text(String);

impl SemanticActions<char, char> for List {
    type Payload = Text;
    type Value = Text;
    type Error = std::convert::Infallible;

    fn shift(&mut self, t: char, payload: Text) -> Result<Text, Self::Error> {
        assert_eq!(t, 'i');
        Ok(payload)
    }

    fn reduce(
        &mut self,
        id: ProductionId<char, char>,
        mut rhs: Rhs<'_, Text>,
    ) -> Result<Text, Self::Error> {
        match (id.index(), rhs.len()) {
            (0, 0) => Ok(Text(String::new())),
            (1, 2) => {
                let mut list = rhs.next().unwrap();
                list.0.push_str(&rhs.next().unwrap().0);
                Ok(list)
            }
            _ => panic!("unexpected reduction"),
        }
    }
}

#[test]
fn epsilon_and_move_only_values_work_with_both_strategies() {
    let g = Grammar::new('S', [P::new('S', []), P::new('S', [N('S'), T('i')])]).unwrap();
    let lr = Lr0Automaton::new(&g).unwrap();
    for strategy in [Lr0, Slr1] {
        let table = ParseTable::new(&lr, strategy);
        let parser = LrParser::new(&table).unwrap();
        assert_eq!(parser.parse_with([], &mut List).unwrap().0, "");
        let input = ["one", "two", "three"].map(|s| ('i', Text(s.into())));
        assert_eq!(
            parser.parse_with(input, &mut List).unwrap().0,
            "onetwothree"
        );
    }
}
