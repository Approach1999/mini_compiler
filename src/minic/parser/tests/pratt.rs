use super::super::lexer_adapter::LexerAdapter;
use super::super::op::{InfixOp, PostfixOp, PrefixOp};
use super::super::token_set::TokenSet;
use super::super::{Expected, ParseError, ParseErrorKind, Parser};
use crate::interner::StringInterner;
use crate::lexer::token::{Token, TokenKind as K};
use crate::minic::ast::{Ast, ExprId, ExprKind, LiteralKind};
use crate::minic::lexer::MiniCLexer;
use crate::source::Span;

// 同一个测试线程复用已编译的词法规则。每个用例都新建 runner 和 parser。
thread_local! {
    static LEXER: MiniCLexer = MiniCLexer::new()
        .unwrap_or_else(|_| panic!("MiniC lexer construction failed"));
}

fn parser_for<'src, 'ctx>(
    source: &'src str,
    names: &'ctx mut StringInterner,
) -> Parser<'src, 'ctx, std::vec::IntoIter<Token>> {
    let tokens = LEXER.with(|lexer| {
        let mut adapter = LexerAdapter::new(lexer.runner(source));
        let tokens: Vec<Token> = adapter.by_ref().collect();
        assert!(
            adapter.errors().is_empty(),
            "unexpected lexical errors in {source:?}: {:?}",
            adapter.errors()
        );
        tokens
    });

    Parser::new(source, tokens.into_iter(), names)
}

// 只在要求整个输入恰好是一条表达式的用例里检查 EOF。
// 正常的 parse_expr() 还要给调用者留下分号、逗号、右括号等分隔符。
fn parse_all(source: &str) -> (Ast, StringInterner, ExprId) {
    let mut names = StringInterner::new();
    let mut parser = parser_for(source, &mut names);
    let root = parser
        .parse_expr()
        .unwrap_or_else(|err| panic!("failed to parse {source:?}: {err:?}"));

    assert!(
        parser.is_eof(),
        "unconsumed token in {source:?}: {:?}",
        parser.current()
    );

    assert!(
        parser.errors.is_empty(),
        "unexpected diagnostics for {source:?}: {:?}",
        parser.errors
    );
    (parser.ast, names, root.id)
}

// 将实际 AST 打印为前缀形式。通过 ExprId 遍历，测试不依赖 Arena 分配顺序。
// 标识符通过 NameId 反查，整数字面量通过 Span 取原文。
fn shape(ast: &Ast, names: &StringInterner, source: &str, id: ExprId) -> String {
    let node = ast.expr(id);
    let child = |id| shape(ast, names, source, id);

    #[allow(unreachable_patterns)]
    match &node.kind {
        ExprKind::Literal(_) => source[node.span.start..node.span.end].to_owned(),
        ExprKind::Identifier(name) => names.resolve(*name).to_owned(),
        ExprKind::Unary { op, operand } => format!("({op:?} {})", child(*operand)),
        ExprKind::Binary { op, lhs, rhs } => {
            format!("({op:?} {} {})", child(*lhs), child(*rhs))
        }
        ExprKind::Assign { target, value } => {
            format!("(Assign {} {})", child(*target), child(*value))
        }
        ExprKind::Call { callee, args } => {
            let mut parts = vec!["Call".to_owned(), child(*callee)];
            parts.extend(args.iter().map(|arg| child(*arg)));
            format!("({})", parts.join(" "))
        }
        ExprKind::Error => format!("<error@{}..{}>", node.span.start, node.span.end),
        other => panic!("unexpected expression node: {other:?}"),
    }
}

// 每条用例展开为一个独立测试，方便用 cargo test 单独重跑。
macro_rules! expr_cases {
    ($($name:ident: $source:literal => $expected:literal),+ $(,)?) => {
        $(
            #[test]
            fn $name() {
                let (ast, names, root) = parse_all($source);
                assert_eq!(shape(&ast, &names, $source, root), $expected, "{}", $source);
            }
        )+
    };
}

expr_cases! {
    integer_literal: "123" => "123",
    float_precedence: "2.5 + x * -1E-3" => "(Add 2.5 (Mul x (Neg 1E-3)))",
    identifier: "value_2" => "value_2",
    nested_group: "(((a)))" => "a",
    unary_plus: "+a" => "(Pos a)",
    unary_minus: "-123" => "(Neg 123)",
    logical_not: "!a" => "(Not a)",
    chained_prefix: "!-+x" => "(Not (Neg (Pos x)))",
    prefix_after_infix: "a - -b" => "(Sub a (Neg b))",
    prefix_before_mul: "-a * b" => "(Mul (Neg a) b)",
    prefix_on_group: "-(a + b)" => "(Neg (Add a b))",

    multiply_before_add: "a + b * c" => "(Add a (Mul b c))",
    multiply_before_sub: "a * b - c" => "(Sub (Mul a b) c)",
    left_assoc_sub: "a - b - c" => "(Sub (Sub a b) c)",
    same_level_add_sub: "a - b + c" => "(Add (Sub a b) c)",
    same_level_mul_div_rem: "a / b * c % d" => "(Rem (Mul (Div a b) c) d)",
    group_overrides_precedence: "(a + b) * c" => "(Mul (Add a b) c)",
    group_resets_min_bp: "a * (b + c)" => "(Mul a (Add b c))",
    group_overrides_associativity: "a - (b - c)" => "(Sub a (Sub b c))",
    return_to_outer_loop: "a + b * c - d" => "(Sub (Add a (Mul b c)) d)",

    comparison_operators: "a < b <= c > d >= e" => "(Ge (Gt (Le (Lt a b) c) d) e)",
    equality_operators: "a == b != c" => "(Ne (Eq a b) c)",
    comparison_before_equality: "a < b == c >= d" => "(Eq (Lt a b) (Ge c d))",
    logical_precedence: "a || b && !c" => "(Or a (And b (Not c)))",
    equality_before_and: "a && b != c" => "(And a (Ne b c))",
    assignment_after_or: "a = b || c" => "(Assign a (Or b c))",
    right_assoc_assignment: "a = b = c" => "(Assign a (Assign b c))",
    assignment_and_sub: "a = b = c - d - e" => "(Assign a (Assign b (Sub (Sub c d) e)))",
    // 当前 MiniC 约定把可修改左值检查留给语义分析。
    defer_target_check: "a + b = 42" => "(Assign (Add a b) 42)",

    empty_call: "foo()" => "(Call foo)",
    call_with_args: "f(a, b + c, 123)" => "(Call f a (Add b c) 123)",
    nested_call: "foo(a, bar(1, 2), g())" => "(Call foo a (Call bar 1 2) (Call g))",
    chained_call: "f()(x)(y)" => "(Call (Call (Call f) x) y)",
    parenthesized_callee: "(f)(x)" => "(Call f x)",
    call_before_prefix: "-f(x)" => "(Neg (Call f x))",
    assignment_in_arg: "f(a = b, c)" => "(Call f (Assign a b) c)",
    all_operator_positions: "a = b + c * -f(x)" => "(Assign a (Add b (Mul c (Neg (Call f x)))))",
    lexer_comments: "a/* hello */+// line\n b" => "(Add a b)",
}

// ---------- Span 与字符串驻留 ----------

#[test]
fn float_literals_keep_kind_and_span() {
    for literal in ["0.25", "2E3", "1.0e-02"] {
        let source = format!("(({literal}))");
        let (ast, _, root) = parse_all(&source);
        let node = ast.expr(root);
        assert_eq!(node.kind, ExprKind::Literal(LiteralKind::Float));
        assert_eq!(&source[node.span.start..node.span.end], literal);
    }
}

#[test]
fn grouped_literal_keeps_its_own_span() {
    let (ast, _, root) = parse_all("((123))");
    assert_eq!(ast.expr(root).span, Span { start: 2, end: 5 });
}

#[test]
fn unary_includes_closing_paren_but_literal_does_not() {
    let (ast, _, root) = parse_all("-(123)");
    let outer = ast.expr(root);
    assert_eq!(outer.span, Span { start: 0, end: 6 });
    let ExprKind::Unary { operand, .. } = &outer.kind else {
        panic!("expected unary expression");
    };
    assert_eq!(ast.expr(*operand).span, Span { start: 2, end: 5 });
}

#[test]
fn binary_spans_include_both_group_delimiters() {
    let (ast, _, root) = parse_all(" (a) * (b + c) ");
    let outer = ast.expr(root);
    assert_eq!(outer.span, Span { start: 1, end: 14 });
    let ExprKind::Binary { lhs, rhs, .. } = &outer.kind else {
        panic!("expected binary expression");
    };
    assert_eq!(ast.expr(*lhs).span, Span { start: 2, end: 3 });
    assert_eq!(ast.expr(*rhs).span, Span { start: 8, end: 13 });
}

#[test]
fn call_span_starts_at_grouped_callee() {
    let (ast, _, root) = parse_all("(foo)(123)");
    let call = ast.expr(root);
    assert_eq!(call.span, Span { start: 0, end: 10 });
    let ExprKind::Call { callee, args } = &call.kind else {
        panic!("expected a call");
    };
    assert_eq!(ast.expr(*callee).span, Span { start: 1, end: 4 });
    assert_eq!(args.len(), 1);
    assert_eq!(ast.expr(args[0]).span, Span { start: 6, end: 9 });
}

#[test]
fn chained_call_spans_grow_from_the_same_start() {
    let (ast, _, root) = parse_all("foo()(123)");
    let call = ast.expr(root);
    assert_eq!(call.span, Span { start: 0, end: 10 });
    let ExprKind::Call { callee, .. } = &call.kind else {
        panic!("expected a call");
    };
    assert_eq!(ast.expr(*callee).span, Span { start: 0, end: 5 });
}

#[test]
fn assignment_covers_both_operands() {
    let (ast, _, root) = parse_all("  a = (b + c)  ");
    assert_eq!(ast.expr(root).span, Span { start: 2, end: 13 });
}

#[test]
fn same_name_has_one_name_id_and_two_expr_ids() {
    let (ast, names, root) = parse_all("x + x");
    let ExprKind::Binary { lhs, rhs, .. } = &ast.expr(root).kind else {
        panic!("expected binary expression");
    };
    assert_ne!(lhs, rhs);
    assert_eq!(names.len(), 1);
    assert_eq!(ast.expr(*lhs).kind, ast.expr(*rhs).kind);
    assert_eq!(ast.expr(*lhs).span, Span { start: 0, end: 1 });
    assert_eq!(ast.expr(*rhs).span, Span { start: 4, end: 5 });
}

#[test]
fn utf8_comments_preserve_byte_offsets() {
    let source = "/*中文*/ -x";
    let (ast, _, root) = parse_all(source);
    let span = ast.expr(root).span;
    assert_eq!(span.start, "/*中文*/ ".len());
    assert_eq!(&source[span.start..span.end], "-x");
}

// ---------- 错误类别、错误范围与未消费的 Token ----------

fn assert_parse_error(source: &str, expected: Expected, found: Option<K>, span: Span) {
    let mut names = StringInterner::new();
    let mut parser = parser_for(source, &mut names);
    let err = parser
        .parse_expr()
        .expect_err("expected an expression error");
    assert_eq!(
        err,
        ParseError {
            kind: ParseErrorKind::UnexpectedToken { expected, found },
            span,
        },
        "{source:?}"
    );
    // 出错的 Token 应留给调用者。仅比较 kind 无法发现连续两个逗号被误消费。
    assert_eq!(
        parser.current().map(|t| (t.kind, t.span)),
        found.map(|kind| (kind, span))
    );
}

// 对可恢复错误，同时核对树形、缺失位置、诊断序列和调用者看到的分隔符。
// 这些用例从字节 0 开始，表达式后面只有 EOF 或单个分号。
fn assert_recovered(
    source: &str,
    expected_shape: &str,
    diagnostics: &[(Option<K>, Span)],
) {
    let mut names = StringInterner::new();
    let mut parser = parser_for(source, &mut names);
    let root = parser.parse_expr().expect("expected a recovered expression");

    let end = source.strip_suffix(';').unwrap_or(source).len();
    assert_eq!(root.span, Span { start: 0, end }, "{source:?}");
    assert_eq!(
        shape(&parser.ast, &*parser.interner, source, root.id),
        expected_shape,
        "{source:?}"
    );

    let expected_errors: Vec<_> = diagnostics
        .iter()
        .map(|&(found, span)| ParseError {
            kind: ParseErrorKind::UnexpectedToken {
                expected: Expected::Expression,
                found,
            },
            span,
        })
        .collect();
    assert_eq!(parser.errors, expected_errors, "{source:?}");

    if end < source.len() {
        let semi = parser.expect(K::Semicolon).expect("lost the semicolon");
        assert_eq!(semi.span, Span { start: end, end: end + 1 });
    }
    assert!(parser.is_eof(), "{source:?}");
}

#[test]
fn empty_input_needs_an_expression() {
    assert_recovered("", "<error@0..0>", &[(None, Span::empty(0))]);
}

#[test]
fn missing_operand_at_eof_includes_trailing_whitespace() {
    assert_recovered("a +  ", "(Add a <error@5..5>)", &[(None, Span::empty(5))]);
}

#[test]
fn prefix_without_operand() {
    assert_recovered("-", "(Neg <error@1..1>)", &[(None, Span::empty(1))]);
}

#[test]
fn unexpected_semicolon_after_assignment() {
    assert_recovered(
        "a = ;",
        "(Assign a <error@4..4>)",
        &[(Some(K::Semicolon), Span { start: 4, end: 5 })],
    );
}

#[test]
fn empty_group_is_not_an_expression() {
    // 外层 ParsedExpr 覆盖整个 ()，缺失的内部表达式位于右括号之前。
    assert_recovered(
        "()",
        "<error@1..1>",
        &[(Some(K::RightParen), Span { start: 1, end: 2 })],
    );
}

#[test]
fn missing_group_closer() {
    assert_parse_error(
        "(a + b",
        Expected::Token(K::RightParen),
        None,
        Span::empty(6),
    );
}

#[test]
fn missing_call_closer() {
    assert_parse_error(
        "foo(1",
        Expected::Token(K::RightParen),
        None,
        Span::empty(5),
    );
}

#[test]
fn leading_comma_in_call() {
    assert_recovered(
        "f(,x)",
        "(Call f <error@2..2> x)",
        &[(Some(K::Comma), Span { start: 2, end: 3 })],
    );
}

#[test]
fn trailing_comma_in_call() {
    assert_recovered(
        "f(x,)",
        "(Call f x <error@4..4>)",
        &[(Some(K::RightParen), Span { start: 4, end: 5 })],
    );
}

#[test]
fn consecutive_commas_in_call() {
    assert_recovered(
        "f(x,,,y)",
        "(Call f x <error@4..4> <error@5..5> y)",
        &[
            (Some(K::Comma), Span { start: 4, end: 5 }),
            (Some(K::Comma), Span { start: 5, end: 6 }),
        ],
    );
}

#[test]
fn missing_separator_in_call() {
    // 当前 parse_call() 读到非逗号时会尝试匹配右括号。
    assert_parse_error(
        "f(x y)",
        Expected::Token(K::RightParen),
        Some(K::Identifier),
        Span { start: 4, end: 5 },
    );
}

// ---------- Parser 基础操作与同步 ----------

#[test]
fn check_and_failed_eat_do_not_consume() {
    let mut names = StringInterner::new();
    let mut parser = parser_for("x;", &mut names);
    assert!(parser.check(K::Identifier));
    assert!(!parser.check(K::Integer));
    assert!(parser.eat(K::Integer).is_none());
    assert_eq!(parser.cursor.position(), 0);
    assert_eq!(
        parser.eat(K::Identifier).unwrap().span,
        Span { start: 0, end: 1 }
    );
    assert_eq!(parser.cursor.position(), 1);
    assert_eq!(parser.current_kind(), Some(K::Semicolon));
}

#[test]
fn expect_on_mismatch_and_eof_does_not_advance() {
    let mut names = StringInterner::new();
    let mut parser = parser_for("x", &mut names);
    assert!(parser.expect(K::Integer).is_err());
    assert_eq!(parser.cursor.position(), 0);
    assert_eq!(parser.expect(K::Identifier).unwrap().kind, K::Identifier);
    let err = parser.expect(K::Semicolon).unwrap_err();
    assert_eq!(err.span, Span::empty(1));
    assert_eq!(parser.cursor.position(), 1);
}

#[test]
fn delimiters_belong_to_the_caller() {
    for (source, delim) in [
        ("a+b;", K::Semicolon),
        ("a+b,", K::Comma),
        ("a+b)", K::RightParen),
    ] {
        let mut names = StringInterner::new();
        let mut parser = parser_for(source, &mut names);
        let root = parser.parse_expr().unwrap();
        assert_eq!(parser.ast.expr(root.id).span, Span { start: 0, end: 3 });
        assert_eq!(parser.current_kind(), Some(delim), "{source:?}");
        assert_eq!(parser.cursor.position(), 3);
    }
}

#[test]
fn prefix_parse_success_does_not_mean_full_input_success() {
    let mut names = StringInterner::new();
    let mut parser = parser_for("a b", &mut names);
    let root = parser.parse_expr().unwrap();
    assert_eq!(parser.ast.expr(root.id).span, Span { start: 0, end: 1 });
    assert_eq!(parser.current().unwrap().span, Span { start: 2, end: 3 });
}

#[test]
fn recover_then_parse_the_next_expression() {
    let source = "a + * 3; f(2);";
    let mut names = StringInterner::new();
    let mut parser = parser_for(source, &mut names);
    let first = parser.parse_expr().expect("recover the missing operand");
    assert_eq!(first.span, Span { start: 0, end: 7 });
    assert_eq!(
        shape(&parser.ast, &*parser.interner, source, first.id),
        "(Add a (Mul <error@4..4> 3))"
    );
    assert_eq!(
        parser.errors,
        vec![ParseError {
            kind: ParseErrorKind::UnexpectedToken {
                expected: Expected::Expression,
                found: Some(K::Star),
            },
            span: Span { start: 4, end: 5 },
        }]
    );
    // 表达式已局部恢复，直接消费分号，无须语句同步。
    assert_eq!(parser.expect(K::Semicolon).unwrap().span, Span { start: 7, end: 8 });
    let second = parser.parse_expr().unwrap();
    assert_eq!(second.span, Span { start: 9, end: 13 });
    assert_eq!(parser.ast.expr(second.id).span, second.span);
    assert_eq!(
        shape(&parser.ast, &*parser.interner, source, second.id),
        "(Call f 2)"
    );
    parser.expect(K::Semicolon).unwrap();
    assert!(parser.is_eof());
    assert_eq!(parser.errors.len(), 1);
}

#[test]
fn recover_missing_operand_preserves_left_associativity() {
    assert_recovered(
        "1 * / 2;",
        "(Div (Mul 1 <error@4..4>) 2)",
        &[(Some(K::Slash), Span { start: 4, end: 5 })],
    );
}

#[test]
fn unrecoverable_call_can_still_synchronize_at_semicolon() {
    let mut names = StringInterner::new();
    let mut parser = parser_for("f(x y); f(2);", &mut names);
    let err = parser.parse_expr().expect_err("expected a missing separator");
    assert_eq!(err.span, Span { start: 4, end: 5 });
    assert!(parser.check(K::Identifier));
    parser.synchronize_stmt();
    assert_eq!(parser.current().unwrap().span, Span { start: 8, end: 9 });
    let root = parser.parse_expr().unwrap();
    assert_eq!(root.span, Span { start: 8, end: 12 });
    assert!(matches!(&parser.ast.expr(root.id).kind, ExprKind::Call { .. }));
    parser.expect(K::Semicolon).unwrap();
    assert!(parser.is_eof());
}

#[test]
fn lexical_placeholder_keeps_its_span_without_a_duplicate_diagnostic() {
    LEXER.with(|lexer| {
        let source = "123abc + 2;";
        let mut names = StringInterner::new();
        let mut adapter = LexerAdapter::new(lexer.runner(source));
        {
            let mut parser = Parser::new(source, &mut adapter, &mut names);
            let root = parser.parse_expr().unwrap();
            assert_eq!(
                shape(&parser.ast, &*parser.interner, source, root.id),
                "(Add <error@0..6> 2)"
            );
            assert!(parser.errors.is_empty());
            parser.expect(K::Semicolon).unwrap();
            assert!(parser.is_eof());
        }
        assert_eq!(adapter.errors().len(), 1);
        assert_eq!(adapter.errors()[0].span(), Span { start: 0, end: 6 });
    });
}

#[test]
fn synchronize_preserves_block_closer() {
    let mut names = StringInterner::new();
    let mut parser = parser_for("* 3 }", &mut names);
    parser.synchronize_stmt();
    assert_eq!(parser.cursor.position(), 2);
    assert!(parser.check(K::RightBrace));
}

#[test]
fn synchronize_preserves_next_statement_start() {
    for (source, kind) in [
        ("* return", K::KeywordReturn),
        ("* if", K::KeywordIf),
        ("* while", K::KeywordWhile),
        ("* int", K::KeywordInt),
    ] {
        let mut names = StringInterner::new();
        let mut parser = parser_for(source, &mut names);
        parser.synchronize_stmt();
        assert_eq!(parser.cursor.position(), 1, "{source:?}");
        assert!(parser.check(kind));
    }
}

#[test]
fn synchronize_stops_at_eof() {
    let mut names = StringInterner::new();
    let mut parser = parser_for("* 3", &mut names);
    parser.synchronize_stmt();
    assert!(parser.is_eof());
    parser.synchronize_stmt();
    assert_eq!(parser.cursor.position(), 2);
}

// 在这个用例中保留完整的惰性链，确认一个错误占位符不会吞掉下一条表达式。
// 不要求 parse_expr() 对 Error 立即报错，兼容后续增加的错误占位节点。
#[test]
fn streaming_lexer_error_recovery() {
    LEXER.with(|lexer| {
        let source = "123abc; x + 1;";
        let mut names = StringInterner::new();
        let mut adapter = LexerAdapter::new(lexer.runner(source));
        {
            let mut parser = Parser::new(source, &mut adapter, &mut names);
            assert_eq!(parser.current_kind(), Some(K::Error));
            parser.synchronize_stmt();
            let root = parser.parse_expr().unwrap();
            assert_eq!(parser.ast.expr(root.id).span, Span { start: 8, end: 13 });
            parser.expect(K::Semicolon).unwrap();
            assert!(parser.is_eof());
        }
        assert_eq!(adapter.errors().len(), 1);
        assert_eq!(adapter.errors()[0].span(), Span { start: 0, end: 6 });
    });
}

// ---------- TokenKind、TokenSet 和运算符表 ----------

#[test]
fn token_kind_round_trip() {
    assert_eq!(K::ALL.len(), K::COUNT);
    for (i, &kind) in K::ALL.iter().enumerate() {
        assert_eq!(kind.index(), i);
        assert_eq!(K::from_index(i), Some(kind));
    }
    assert_eq!(K::from_index(K::COUNT), None);
    assert_eq!(K::from_index(usize::MAX), None);
}

#[test]
fn token_set_algebra_and_const_evaluation() {
    const A: TokenSet = TokenSet::singleton(K::Plus).with(K::Minus);
    const B: TokenSet = TokenSet::singleton(K::Minus).with(K::Star);
    const C: TokenSet = A.union(B);
    assert!(TokenSet::empty().is_empty());
    assert_eq!(C.len(), 3);
    assert_eq!(C.without(K::Star), A);
    assert_eq!(C.with(K::Plus), C);
    assert_eq!(A.intersection(B), TokenSet::singleton(K::Minus));
    assert_eq!(A.difference(B), TokenSet::singleton(K::Plus));
    assert!(!C.contains(K::Integer));
}

#[test]
fn token_set_iteration_round_trips_all_kinds() {
    let set = K::ALL
        .iter()
        .rev()
        .fold(TokenSet::empty(), |s, &k| s.with(k));
    assert_eq!(set.len(), K::COUNT);
    let ordered: Vec<_> = set.into_iter().collect();
    assert_eq!(ordered.as_slice(), K::ALL);
}

#[test]
fn infix_precedence_and_associativity() {
    // 验证相对关系，不固定具体数字。以后在枚举中插入新优先级也能复用。
    let table: &[&[K]] = &[
        &[K::Assign],
        &[K::Or],
        &[K::And],
        &[K::Equal, K::NotEqual],
        &[K::Less, K::LessEqual, K::Greater, K::GreaterEqual],
        &[K::Plus, K::Minus],
        &[K::Star, K::Slash, K::Percent],
    ];
    let mut previous = None;
    for &level in table {
        let bp = InfixOp::from_token(level[0]).unwrap().binding_power();
        if let Some((prev_left, prev_right)) = previous {
            assert!(bp.0 > prev_left && bp.0.satisfies(prev_right));
        }
        for &kind in level {
            assert_eq!(InfixOp::from_token(kind).unwrap().binding_power(), bp);
        }
        if level[0] == K::Assign {
            assert_eq!(bp.1, std::ops::Bound::Included(bp.0));
        } else {
            assert_eq!(bp.1, std::ops::Bound::Excluded(bp.0));
        }
        previous = Some(bp);
    }
}

#[test]
fn call_binds_inside_prefix_but_multiplication_does_not() {
    let mul = InfixOp::from_token(K::Star).unwrap().binding_power().0;
    let call = PostfixOp::from_token(K::LeftParen)
        .unwrap()
        .left_binding_power();
    for kind in [K::Minus, K::Plus, K::Not] {
        let prefix = PrefixOp::from_token(kind).unwrap().right_binding_power();
        assert!(matches!(prefix, std::ops::Bound::Included(p) if mul < p && p <= call));
        assert!(!mul.satisfies(prefix));
        assert!(call.satisfies(prefix));
    }
    for delimiter in [K::RightParen, K::Comma, K::Semicolon] {
        assert!(InfixOp::from_token(delimiter).is_none());
        assert!(PostfixOp::from_token(delimiter).is_none());
    }
}
