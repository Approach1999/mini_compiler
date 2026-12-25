use mini_compiler::{
    interner::StringInterner,
    minic::{
        ast::{Ast, BinaryOp, LiteralKind},
        frontend::Frontend,
        ir::{LowerErrorKind, Operand, Quad, TempId, lower_program},
    },
};
use std::process::Command;

fn parse(source: &str) -> (Ast, StringInterner) {
    let mut names = StringInterner::new();
    let parsed = Frontend::new().unwrap().parse(source, &mut names);
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    (parsed.ast, names)
}

#[test]
fn precedence_and_postorder() {
    let source = "int f(int a, int b, int c, int d) { return a + b * (c - d); }";
    let (ast, names) = parse(source);
    let functions = lower_program(&ast).unwrap();
    let name = |s| Operand::Name(names.get(s).unwrap());
    assert_eq!(functions.len(), 1);
    assert_eq!(names.resolve(functions[0].name), "f");
    assert_eq!(
        functions[0].quads,
        [
            Quad::Binary {
                op: BinaryOp::Sub,
                lhs: name("c"),
                rhs: name("d"),
                result: TempId(1),
            },
            Quad::Binary {
                op: BinaryOp::Mul,
                lhs: name("b"),
                rhs: Operand::Temp(TempId(1)),
                result: TempId(2),
            },
            Quad::Binary {
                op: BinaryOp::Add,
                lhs: name("a"),
                rhs: Operand::Temp(TempId(2)),
                result: TempId(3),
            },
            Quad::Return(Some(Operand::Temp(TempId(3)))),
        ]
    );
}

#[test]
fn numeric_literals_keep_their_kind_and_source() {
    let source = "void f() { /* 数字 */ ((2.50E-03)) / 9; return; }";
    let (ast, names) = parse(source);
    let functions = lower_program(&ast).unwrap();
    let Quad::Binary {
        lhs: Operand::Literal(LiteralKind::Float, left),
        rhs: Operand::Literal(LiteralKind::Integer, right),
        ..
    } = functions[0].quads[0]
    else {
        panic!("expected a float and an integer");
    };
    assert_eq!(&source[left.start..left.end], "2.50E-03");
    assert_eq!(&source[right.start..right.end], "9");
    assert_eq!(
        functions[0].format(source, &names),
        "f:\n  (/, 2.50E-03, 9, %t1)\n  (ret, _, _, _)\n"
    );
}

#[test]
fn block_order_and_function_local_temps() {
    let source = "
        int first(int t1) {
            int x = +t1, y, z = -x;
            { ; y = z / 3 % 2; }
            return y;
        }
        int second() { return 8 - 3 - 1; }
    ";
    let (ast, names) = parse(source);
    let functions = lower_program(&ast).unwrap();
    assert_eq!(functions.len(), 2);
    assert_eq!(
        functions[0].format(source, &names),
        "first(t1):\n  (pos, t1, _, %t1)\n  (=, %t1, _, x)\n  (neg, x, _, %t2)\n  (=, %t2, _, z)\n  (/, z, 3, %t3)\n  (%, %t3, 2, %t4)\n  (=, %t4, _, y)\n  (ret, y, _, _)\n"
    );
    assert_eq!(
        functions[1].format(source, &names),
        "second:\n  (-, 8, 3, %t1)\n  (-, %t1, 1, %t2)\n  (ret, %t2, _, _)\n"
    );
}

#[test]
fn invalid_assignment_reports_the_offending_span() {
    for (statement, offending) in [
        ("a + b = 3;", "a + b"),
        ("x = f() = 1;", "f()"),
        ("if (x) { 3 = 4; }", "3"),
    ] {
        let source = format!("int ok() {{ return 42; }} void bad() {{ {statement} }}");
        let (ast, _) = parse(&source);
        let error = lower_program(&ast).unwrap_err();
        assert_eq!(error.kind, LowerErrorKind::InvalidAssignmentTarget);
        assert_eq!(&source[error.span.start..error.span.end], offending);
    }
}

#[test]
fn cli_accepts_programs_and_preserves_token_mode() {
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mini_compiler"))
            .args(args)
            .output()
            .unwrap()
    };
    let tokens = run(&["examples/arithmetic.mc"]);
    assert!(tokens.status.success());
    assert!(String::from_utf8_lossy(&tokens.stdout).contains("KeywordInt"));

    let ir = run(&["--quads", "examples/arithmetic.mc"]);
    assert!(ir.status.success());
    let output = String::from_utf8(ir.stdout).unwrap();
    assert!(output.contains("(-, c, d, %t1)"));
    assert!(output.contains("(*, 1.25e-3, %t1, %t2)"));

    let factorial = run(&["--quads", "examples/factorial.mc"]);
    assert!(factorial.status.success());
    let output = String::from_utf8(factorial.stdout).unwrap();
    assert!(output.contains("(jz, %t1, _, L1)"));
    assert!(output.contains("(call, factorial, 1, %t3)"));
}
