use mini_compiler::{
    interner::StringInterner,
    minic::{
        diagnostic::DiagnosticRenderer,
        frontend::{Frontend, FrontendError},
    },
};
use std::process::Command;

fn errors(source: &str) -> Vec<FrontendError> {
    Frontend::new()
        .unwrap()
        .parse(source, &mut StringInterner::new())
        .errors
}

#[test]
fn mixed_errors_in_source_order() {
    let source = include_str!("fixtures/recovery.mc");
    let renderer = DiagnosticRenderer::new("example.mc", source);
    let errors = errors(source);
    let original = errors.clone();
    assert_eq!(
        renderer.render_all(&errors),
        "\
error: missing ';'
  --> example.mc:2:15
  |
2 |     int x = 10
  |               ^

error: invalid number '1.2e+'
  --> example.mc:3:13
  |
3 |     int y = 1.2e+;
  |             ^^^^^

error: expected expression, found ';'
  --> example.mc:4:16
  |
4 |     return x + ;
  |                ^

3 errors generated."
    );
    assert_eq!(errors, original);
}

#[test]
fn utf8_columns_and_display_width_are_distinct() {
    let source = "int f() {\r\n\t/*中文*/ @;\r\n}";
    let renderer = DiagnosticRenderer::new("test.mc", source);
    let errors = errors(source);
    assert_eq!(errors.len(), 1);
    assert_eq!(
        renderer.render(&errors[0]),
        "\
error: unexpected character '@'
  --> test.mc:2:9
  |
2 |     /*中文*/ @;
  |              ^"
    );
    assert!(renderer.render_all(&errors).ends_with("1 error generated."));
}

#[test]
fn eof_and_zero_width_insertions() {
    let source = "int f() { return 42";
    let rendered = DiagnosticRenderer::new("f.mc", source).render_all(&errors(source));
    assert_eq!(rendered.matches("f.mc:1:20").count(), 2);
    assert!(rendered.starts_with("error: missing ';'"));
    assert!(rendered.contains("expected '}', found end of file"));

    let source = "int f() {\r\nreturn 42;\r\n";
    let rendered = DiagnosticRenderer::new("f.mc", source).render_all(&errors(source));
    assert!(rendered.contains("f.mc:3:1\n  |\n3 | \n  | ^"));
}

#[test]
fn multiline_comment_marks_only_the_first_line() {
    let source = "/* open\nnext line";
    let rendered = DiagnosticRenderer::new("f.mc", source).render_all(&errors(source));
    assert!(rendered.contains("unterminated block comment"));
    assert!(rendered.contains("1 | /* open\n  | ^^^^^^^"));
    assert!(!rendered.contains("next line"));
    assert_eq!(DiagnosticRenderer::new("empty.mc", "").render_all(&[]), "");
}

#[test]
fn both_cli_modes_report_to_stderr() {
    let path = "tests/fixtures/recovery.mc";
    for quads in [false, true] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mini_compiler"));
        if quads {
            cmd.arg("--quads");
        }
        let output = cmd.arg(path).output().unwrap();
        assert!(!output.status.success());
        let report = String::from_utf8(output.stderr).unwrap();
        assert!(report.contains("tests/fixtures/recovery.mc:3:13"));
        if quads {
            assert!(output.stdout.is_empty());
            assert!(report.contains("3 errors generated."));
        } else {
            assert!(String::from_utf8_lossy(&output.stdout).contains("KeywordReturn"));
            assert!(report.contains("1 error generated."));
        }
    }
}
