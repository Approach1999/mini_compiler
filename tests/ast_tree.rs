use mini_compiler::{interner::StringInterner, minic::frontend::Frontend};
use std::process::Command;

#[test]
fn recovered_tree_and_diagnostics_use_separate_streams() {
    let output = Command::new(env!("CARGO_BIN_EXE_mini_compiler"))
        .args(["--ast", "tests/fixtures/recovery.mc"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        r#"Program
└── Function: main -> int
    └── Block
        ├── VarDecl: int
        │   └── Variable: x
        │       └── Integer: 10
        ├── VarDecl: int
        │   └── Variable: y
        │       └── Error: invalid expression "1.2e+"
        └── Return
            └── Binary: Add
                ├── Identifier: x
                └── Error: missing expression
"#
    );
    let diagnostics = String::from_utf8(output.stderr).unwrap();
    assert!(diagnostics.contains("missing ';'"));
    assert!(diagnostics.contains("3 errors generated."));
}

#[test]
fn whole_program_preserves_branch_and_call_structure() {
    let output = Command::new(env!("CARGO_BIN_EXE_mini_compiler"))
        .args(["--ast", "examples/control_flow.mc"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let tree = String::from_utf8(output.stdout).unwrap();
    assert!(tree.starts_with("Program\n├── Function: score -> int\n│   ├── Param: int n\n"));
    assert!(tree.contains("├── While"));
    assert!(tree.contains("├── Else If"));
    assert!(tree.contains("└── Else\n"));
    assert!(tree.contains("└── Function: main -> int"));
    assert!(tree.contains(
        "└── Assign
        │       ├── Identifier: x
        │       └── Assign
        │           ├── Identifier: y
        │           └── Call
        │               ├── Identifier: score
        │               └── Integer: 5"
    ));
}

#[test]
fn syntax_error_does_not_hide_later_functions() {
    let source = "int bad() { return 1 + ; } void ok() { ; -2.50e+3; ping(); return; }";
    let mut names = StringInterner::new();
    let parsed = Frontend::new().unwrap().parse(source, &mut names);
    assert_eq!(parsed.errors.len(), 1);
    let tree = parsed.ast.format_tree(source, &names);
    assert!(tree.contains("└── Error: missing expression\n└── Function: ok -> void"));
    assert!(tree.ends_with(
        "
    └── Block
        ├── Empty
        ├── ExprStmt
        │   └── Unary: Neg
        │       └── Float: 2.50e+3
        ├── ExprStmt
        │   └── Call
        │       └── Identifier: ping
        └── Return
"
    ));
}
