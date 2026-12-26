use mini_compiler::{
    grammar::{
        Grammar, Production as P, ProductionId,
        Symbol::{Nonterminal as N, Terminal as T},
    },
    lr::{
        ErrorRecovery,
        Lookahead::{Eof, Terminal},
        Lr0Automaton, LrParseError, LrParser, ParseTable,
        ProbeResult::{Accepted, Rejected, Shifted},
        Recovery, RecoveryContext, Rhs, SemanticActions,
        TableStrategy::{self, Lr0, Slr1},
    },
};

fn build(
    rules: impl IntoIterator<Item = P<char, char>>,
    strategy: TableStrategy,
) -> ParseTable<char, char> {
    let grammar = Grammar::new('S', rules).unwrap();
    ParseTable::new(&Lr0Automaton::new(&grammar).unwrap(), strategy)
}

// 故意不实现 Clone。真实移进、归约的计数可检测试探是否触发了语义动作。
#[derive(Debug, PartialEq, Eq)]
struct Text(String);

#[derive(Default)]
struct Trace {
    shifts: Vec<char>,
    reductions: Vec<usize>,
}

impl SemanticActions<char, char> for Trace {
    type Payload = Text;
    type Value = Text;
    type Error = &'static str;

    fn shift(&mut self, token: char, payload: Text) -> Result<Text, Self::Error> {
        self.shifts.push(token);
        if payload.0 == "fail" {
            return Err("bad payload");
        }
        Ok(payload)
    }

    fn reduce(
        &mut self,
        id: ProductionId<char, char>,
        rhs: Rhs<'_, Text>,
    ) -> Result<Text, Self::Error> {
        self.reductions.push(id.index());
        Ok(Text(rhs.map(|v| v.0).collect()))
    }
}

type Context<'a> = RecoveryContext<'a, char, char, Text, Text>;
fn input(s: &str) -> impl Iterator<Item = (char, Text)> + '_ {
    s.chars().map(|t| (t, Text(t.to_string())))
}

#[test]
fn probe_handles_epsilon_and_chained_reductions_for_both_tables() {
    for strategy in [Lr0, Slr1] {
        let table = build(
            [
                P::new('S', [N('A'), T('a')]),
                P::new('A', [N('B')]),
                P::new('B', []),
            ],
            strategy,
        );
        let parser = LrParser::new(&table).unwrap();
        let mut probe = parser.probe();
        assert_eq!(probe.states(), &[table.start()]);
        assert!(!probe.pop(1));
        assert_eq!(probe.step(&Terminal('a')), Shifted);
        assert_eq!(probe.states().len(), 3);
        assert_eq!(probe.step(&Eof), Accepted);
        assert_eq!(parser.probe().step(&Eof), Rejected);
        assert!(parser.parse(['a']).is_ok());
    }
}

#[test]
fn insertion_reuses_real_lookahead_and_probes_have_no_side_effects() {
    for strategy in [Lr0, Slr1] {
        let table = build(
            [P::new('S', [N('A'), T(';'), T('b')]), P::new('A', [T('a')])],
            strategy,
        );
        let parser = LrParser::new(&table).unwrap();
        let mut trace = Trace::default();
        let mut repair = |ctx: &Context<'_>| {
            assert_eq!(ctx.position, 1);
            assert_eq!(ctx.payload.unwrap().0, "b");
            assert_eq!(ctx.expected(), [Terminal(';')]);
            assert_eq!(ctx.probe().step(&Terminal('!')), Rejected);
            let mut probe = ctx.probe();
            assert_eq!(probe.step(&Terminal(';')), Shifted);
            assert_eq!(probe.step(ctx.lookahead), Shifted);
            assert_eq!(probe.step(&Eof), Accepted);
            Recovery::Insert(';', Text("<;>".into()))
        };
        assert_eq!(
            parser.parse_with_recovery(input("ab"), &mut trace, &mut repair),
            Ok(Text("a<;>b".into()))
        );
        assert_eq!(trace.shifts, ['a', ';', 'b']);
        assert_eq!(trace.reductions, [1, 0]);
        assert!(parser.parse(['a', 'b']).is_err());
    }
}

#[test]
fn rollback_discards_matching_values_and_retries_the_current_symbol() {
    for strategy in [Lr0, Slr1] {
        let table = build(
            [
                P::new('S', [T('a'), N('X'), T('y'), T('b')]),
                P::new('S', [T('a'), T('c')]),
                P::new('X', [T('x')]),
            ],
            strategy,
        );
        let parser = LrParser::new(&table).unwrap();
        let mut trace = Trace::default();
        let mut repair = |ctx: &Context<'_>| {
            assert_eq!(ctx.position, 3);
            assert_eq!(ctx.states.len(), 4);
            assert_eq!(ctx.values.len(), 3);
            let mut probe = ctx.probe();
            assert!(!probe.pop(4));
            assert_eq!(probe.states(), ctx.states);
            assert!(probe.pop(2));
            assert_eq!(probe.step(ctx.lookahead), Shifted);
            assert_eq!(probe.step(&Eof), Accepted);
            assert_eq!(ctx.values[2].0, "y");
            Recovery::Pop(2)
        };
        assert_eq!(
            parser.parse_with_recovery(input("axyc"), &mut trace, &mut repair),
            Ok(Text("ac".into()))
        );
        assert_eq!(trace.shifts, ['a', 'x', 'y', 'c']);
        assert_eq!(trace.reductions, [2, 1]);
    }
}

#[test]
fn skip_and_multiple_eof_insertions_preserve_real_positions() {
    let table = build([P::new('S', [T('a'), T(';'), T('}')])], Slr1);
    let parser = LrParser::new(&table).unwrap();
    let mut trace = Trace::default();
    let mut seen = Vec::new();
    let mut repair = |ctx: &Context<'_>| {
        seen.push((ctx.position, ctx.repairs));
        if ctx.payload.is_some() {
            return Recovery::Skip;
        }
        let t = if ctx.repairs == 0 { ';' } else { '}' };
        Recovery::Insert(t, Text(t.to_string()))
    };
    let mut stream = input("?a!");
    let mut ended = false;
    let once = std::iter::from_fn(|| {
        assert!(!ended, "polled input again after EOF");
        let item = stream.next();
        ended = item.is_none();
        item
    });
    assert_eq!(
        parser.parse_with_recovery(once, &mut trace, &mut repair),
        Ok(Text("a;}".into()))
    );
    assert_eq!(seen, [(0, 0), (2, 0), (3, 0), (3, 1)]);
    assert_eq!(trace.shifts, ['a', ';', '}']);
}

#[test]
fn invalid_repairs_stop_without_consuming_or_running_speculative_reductions() {
    // FOLLOW(A) 中有 b，但 n 归约之后只有 a 能移进。
    let table = build(
        [
            P::new('S', [N('A'), T('a')]),
            P::new('S', [T('x'), N('A'), T('b')]),
            P::new('A', [T('n')]),
        ],
        Slr1,
    );
    let parser = LrParser::new(&table).unwrap();
    for op in [
        Recovery::Pop(0),
        Recovery::Pop(2),
        Recovery::Skip,
        Recovery::Abort,
        Recovery::Insert('b', Text("b".into())),
    ] {
        let mut trace = Trace::default();
        let mut choice = Some(op);
        let mut repair = |ctx: &Context<'_>| {
            assert!(ctx.expected().contains(&Terminal('b')));
            assert_eq!(ctx.probe().step(&Terminal('b')), Rejected);
            choice.take().unwrap()
        };
        let result = parser.parse_with_recovery(input("n"), &mut trace, &mut repair);
        assert!(matches!(
            result,
            Err(LrParseError::Unexpected {
                position: 1,
                found: Eof,
                ..
            })
        ));
        assert!(trace.reductions.is_empty());
        assert_eq!(trace.shifts, ['n']);
    }
}

#[test]
fn repeated_insertions_at_eof_are_bounded() {
    struct Repeat(usize);
    impl ErrorRecovery<char, char> for Repeat {
        fn recover(&mut self, ctx: &RecoveryContext<'_, char, char>) -> Recovery<char> {
            assert_eq!(ctx.repairs, self.0);
            self.0 += 1;
            assert!(self.0 <= 3);
            Recovery::Insert('a', ())
        }
        fn max_repairs_per_position(&self) -> usize {
            3
        }
    }
    let table = build([P::new('S', [T('a'), N('S')]), P::new('S', [T('b')])], Lr0);
    let parser = LrParser::new(&table).unwrap();
    let mut repeat = Repeat(0);
    assert!(matches!(
        parser.parse_recovering([], &mut repeat),
        Err(LrParseError::Unexpected {
            position: 0,
            found: Eof,
            ..
        })
    ));
    assert_eq!(repeat.0, 3);
}

#[test]
fn failure_in_synthetic_shift_is_fatal_and_does_not_read_ahead() {
    let table = build([P::new('S', [T('a'), T('b')])], Slr1);
    let parser = LrParser::new(&table).unwrap();
    let mut trace = Trace::default();
    let stream = input("b").chain(std::iter::once_with(|| panic!("read past lookahead")));
    let mut repair = |_: &Context<'_>| Recovery::Insert('a', Text("fail".into()));
    assert_eq!(
        parser.parse_with_recovery(stream, &mut trace, &mut repair),
        Err(LrParseError::Semantic {
            position: 0,
            error: "bad payload"
        })
    );
    assert_eq!(trace.shifts, ['a']);
}

#[test]
fn synchronize_pops_and_discards_input_before_the_next_lookup() {
    for strategy in [Lr0, Slr1] {
        let table = build(
            [
                P::new('S', [T('a'), T('x'), T('b')]),
                P::new('S', [T('a'), T('c')]),
            ],
            strategy,
        );
        let parser = LrParser::new(&table).unwrap();
        let mut trace = Trace::default();
        let mut positions = Vec::new();
        let mut repair = |ctx: &Context<'_>| {
            positions.push(ctx.position);
            match ctx.position {
                // 跳过的片段中含有可以移进的 c，也不能执行语义动作。
                2 => Recovery::Synchronize { pop: 1, skip: 3 },
                5 => Recovery::Skip,
                _ => Recovery::Abort,
            }
        };
        let result = parser.parse_with_recovery(input("ax?cb!c"), &mut trace, &mut repair);
        assert_eq!(result, Ok(Text("ac".into())));
        assert_eq!(positions, [2, 5]);
        // x 在发现错误之前已经移进，回退会丢弃它的值，但不会撤销移进记录。
        assert_eq!(trace.shifts, ['a', 'x', 'c']);
        assert_eq!(trace.reductions, [1]);
    }
}

#[test]
fn invalid_synchronization_cannot_pop_the_start_or_skip_past_eof() {
    let table = build([P::new('S', [T('a')])], Slr1);
    let parser = LrParser::new(&table).unwrap();
    for (pop, skip) in [(1, 1), (0, 0), (0, 2)] {
        let mut repair = |_: &RecoveryContext<'_, char, char>| Recovery::Synchronize { pop, skip };
        assert_eq!(
            parser.parse_recovering(['?'], &mut repair),
            parser.parse(['?'])
        );
    }
}
