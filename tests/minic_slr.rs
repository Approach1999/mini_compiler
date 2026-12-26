use mini_compiler::{
    interner::StringInterner,
    lexer::token::TokenKind,
    lr::{Lr0Automaton, ParseTable, TableStrategy},
    minic::{
        diagnostic::DiagnosticRenderer,
        frontend::{Frontend, FrontendError},
        ir::{LowerErrorKind, lower_program},
        parser::{Expected, ParseErrorKind, slr},
    },
    source::Span,
};

#[test]
fn minic_is_slr_but_not_lr0() {
    let grammar = slr::grammar();
    assert_eq!(grammar.start(), &slr::Nonterminal::Program);
    let lr = Lr0Automaton::new(grammar).unwrap();
    assert!(
        !ParseTable::new(&lr, TableStrategy::Lr0)
            .conflicts()
            .is_empty()
    );
    let table = slr::table();
    assert_eq!(table.strategy(), TableStrategy::Slr1);
    assert_eq!(table.state_count(), lr.state_count());
    assert!(table.conflicts().is_empty());
}

#[test]
fn existing_backend_accepts_slr_trees_and_checks_assignment_targets() {
    let front = Frontend::new().unwrap();
    for src in [
        include_str!("../examples/arithmetic.mc"),
        include_str!("../examples/control_flow.mc"),
        include_str!("../examples/factorial.mc"),
    ] {
        let old = front.parse(src, &mut StringInterner::new());
        let slr = front.parse_slr(src, &mut StringInterner::new());
        assert!(old.errors.is_empty() && slr.errors.is_empty());
        assert_eq!(
            lower_program(&old.ast).unwrap(),
            lower_program(&slr.ast).unwrap()
        );
    }
    let src = "int main() { a + b = 42; }";
    let result = front.parse_slr(src, &mut StringInterner::new());
    assert!(result.errors.is_empty());
    let err = lower_program(&result.ast).unwrap_err();
    assert_eq!(err.kind, LowerErrorKind::InvalidAssignmentTarget);
    assert_eq!(&src[err.span.start..err.span.end], "a + b");
}

#[test]
fn slr_requires_complete_programs_and_braced_bodies() {
    let front = Frontend::new().unwrap();
    for src in [
        "a + b",
        "int a;",
        "int f(void) {}",
        "int f(int x,) {}",
        "void f() { if (a) return; }",
        "void f() { while(a) a = 1; }",
        "void f() { if (x) {} else y; }",
        "int f(){return foo(1,);}",
        "int f(){ return a[1]; }",
        "int f() {} ;",
    ] {
        let result = front.parse_slr(src, &mut StringInterner::new());
        assert!(
            matches!(result.errors.as_slice(), [FrontendError::Syntax(_)]),
            "{src}"
        );
    }
}

#[test]
fn syntax_diagnostics_point_to_the_lookahead_or_eof() {
    let front = Frontend::new().unwrap();
    let src = "int ok() {} int bad() { return x + ; }";
    let result = front.parse_slr(src, &mut StringInterner::new());
    assert_eq!(result.ast.program().functions.len(), 2);
    let [FrontendError::Syntax(error)] = result.errors.as_slice() else {
        panic!()
    };
    assert_eq!(&src[error.span.start..error.span.end], ";");
    assert!(matches!(
        &error.kind,
        ParseErrorKind::UnexpectedToken {
            expected: Expected::Expression,
            found: Some(TokenKind::Semicolon),
        }
    ));
    let text = DiagnosticRenderer::new("test.mc", src).render_all(&result.errors);
    assert!(text.contains("found ';'"));

    let src = "int f() /* 缺少块 */  ";
    let result = front.parse_slr(src, &mut StringInterner::new());
    assert_eq!(result.errors[0].span(), Span::empty(src.len()));
    let text = DiagnosticRenderer::new("test.mc", src).render_all(&result.errors);
    assert!(text.contains("expected '{', found end of file"), "{text}");
}

#[test]
fn lexical_error_is_not_reported_twice_and_default_parser_still_recovers() {
    let front = Frontend::new().unwrap();
    let src = "int f(){return 1.2e+;}";
    let result = front.parse_slr(src, &mut StringInterner::new());
    assert!(matches!(
        result.errors.as_slice(),
        [FrontendError::Lexical(_)]
    ));
    let span = result.errors[0].span();
    assert_eq!(&src[span.start..span.end], "1.2e+");
    let src = include_str!("fixtures/recovery.mc");
    let old = front.parse(src, &mut StringInterner::new());
    assert!(old.errors.len() > 1);
    assert_eq!(old.ast.program().functions.len(), 1);
    let slr = front.parse_slr(src, &mut StringInterner::new());
    assert_eq!(slr.errors, old.errors);
    assert_eq!(slr.ast.program().functions.len(), 1);
}

fn compare_recovery(sources: &[&str]) {
    let front = Frontend::new().unwrap();
    for &src in sources {
        let mut names = StringInterner::new();
        let mut slr_names = StringInterner::new();
        let old = front.parse(src, &mut names);
        let slr = front.parse_slr(src, &mut slr_names);
        assert!(!old.errors.is_empty(), "expected an invalid input: {src}");
        assert_eq!(slr.errors, old.errors, "{src}");
        assert_eq!(
            slr.ast.format_tree(src, &slr_names),
            old.ast.format_tree(src, &names),
            "{src}"
        );
    }
}

#[test]
fn missing_delimiters_preserve_the_next_statement_and_nested_blocks() {
    compare_recovery(&[
        "int f(){ int x = 1 /* 中文 */ int y = 2 return x + y }",
        "void f( { return; } int g(int a, int b { return a; }",
        "int f(){ int n=1\nif(n {return n} else if(n>0 {return 0;} }",
        "int f(){ f() while(n > 0 {n=n-1} return n; }",
        "int f(){ if(a){ while(b){return 42  \n",
        "int f(){return a +   ",
        "int f(){return }",
        "int f(){ int x= return 1; }",
    ]);
}

#[test]
fn eof_recovery_closes_each_open_block_once() {
    let src = format!("int f(){}return 42  ", "{".repeat(48));
    compare_recovery(&[&src]);
}

#[test]
fn statement_sync_discards_only_the_damaged_statement() {
    compare_recovery(&[
        "int f(){ int x=1; int ; x = 2; return x; }",
        "int f(){ int a,; int b; f(1; return b; }",
        "int f(){ x y; f(x y); return z; }",
        "int f(){ int + return 1; }",
        "int f(){ if(a){ int + } else { int ; } return 3; }",
        "int f(){ if(a){ int ; return 2; } return 1; }",
        "int f(){ if(a){} else x; return 0; }",
        "int f(){ if(a){} else{} else{} return 0; }",
        "int f(){ if(a){} *; else{} return 0; }",
        "int f(){ if(a) return 1; else return 0; }",
        "int f(){ else else else; return 0; }",
        "int f(){ @ abc; @ + 1; return 猫; }",
        "int f(){ int a=1+; int ; return 2 }",
        "int f(){ f( ; int a; return a; }",
        "int f(){ int a=(1 + , 2); f((,2)); return 3; }",
        "int f(){ return (1 + , 2); }",
        "int f(){ if(x){ f(a b)",
        "int f(){ return (",
    ]);
}

#[test]
fn function_sync_skips_balanced_bodies_and_keeps_complete_neighbors() {
    compare_recovery(&[
        "junk int first(){return 1;} bad void last(){}",
        "int first(){} ; int last(){}",
        "int first(){} int bad(int) {int local; { void hidden(){} }} void ok(){return;}",
        "int a; int f(int x,){ int hidden; {int deep;} } void good(){}",
        "int bad(int a void good(){return;}",
        "int f(){} int bad void ok(){}",
        "int bad(int a x { int local; } int ok(){}",
        "int f(){} ; { int hidden; } void good(){}",
        "int f(){} @ int g(){ int ; return 5; }",
        "int f(){int ; return 1;} void bad( xxx ){ @; } int g(){x y; return 2;}",
        "int f(){} int bad(int x,){int hidden; {int deep;}",
        "int f(){} int broken(",
        "int f(){} int bad()",
    ]);
}

#[test]
fn many_errors_reach_the_last_statement_and_the_next_function() {
    let src = format!("int f(){{{}return 42;}} void ok(){{}}", "else;".repeat(128));
    compare_recovery(&[&src]);
    let mut names = StringInterner::new();
    let parsed = Frontend::new().unwrap().parse_slr(&src, &mut names);
    assert_eq!(parsed.errors.len(), 128);
    assert_eq!(parsed.ast.program().functions.len(), 2);
    assert!(parsed.ast.format_tree(&src, &names).contains("Integer: 42"));
}

#[test]
fn error_operands_keep_precedence_and_argument_positions() {
    compare_recovery(&[
        "int f(){ int a, b=, c=3; return b; }",
        "int f(){ int a=f(1,,3), b; g(,a,,,b,); return a; }",
        "int f(){ if(){} while(){} return (); }",
        "int f(){ a = ; b = 1+ * 2; return a < < b; }",
        "int f(){ return 1+; } void ok(){ return; }",
        "int f(){ int x=123abc int y=2; return 猫; }",
        "int f(){ @; (@); return 1; }",
        "int f(){ x; /* unfinished",
        include_str!("fixtures/recovery.mc"),
    ]);
}

#[test]
fn unrelated_syntax_errors_do_not_trigger_speculative_insertions() {
    let front = Frontend::new().unwrap();
    for src in [
        "int f(){x y;}",
        "int f(){return f(x y);}",
        "int f(){int a,;}",
        "int f(){*x;}",
    ] {
        let result = front.parse_slr(src, &mut StringInterner::new());
        let [FrontendError::Syntax(error)] = result.errors.as_slice() else {
            panic!("{src}: {:?}", result.errors)
        };
        assert!(
            !matches!(
                error.kind,
                ParseErrorKind::MissingToken { .. }
                    | ParseErrorKind::UnexpectedToken {
                        expected: Expected::Expression,
                        ..
                    }
            ),
            "{src}"
        );
        let rendered = DiagnosticRenderer::new("test.mc", src).render_all(&result.errors);
        assert!(!rendered.contains("invalid token"), "{rendered}");
    }
}

#[test]
fn slr_cli_shows_recovered_tree_and_refuses_to_lower_it() {
    use std::process::Command;
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mini_compiler"))
            .args(args)
            .arg("tests/fixtures/recovery.mc")
            .output()
            .unwrap()
    };
    let old = run(&["--ast"]);
    let slr = run(&["--slr", "--ast"]);
    assert!(!slr.status.success());
    assert!(!slr.stdout.is_empty());
    assert_eq!(slr.stdout, old.stdout);
    assert_eq!(slr.stderr, old.stderr);
    let quads = run(&["--slr", "--quads"]);
    assert!(!quads.status.success());
    assert!(quads.stdout.is_empty());
    assert_eq!(quads.stderr, old.stderr);
}
