//! MiniC 语句、Block 和恢复测试。每个用例都从源码进入真实 Lexer。
//! 用前缀表示法比较可达的 AST，不依赖 Arena 分配顺序或具体的 Id。
use std::sync::OnceLock;

use super::super::lexer_adapter::LexerAdapter;
use super::super::sets::{CONDITION_RECOVERY, SEMICOLON_RECOVERY};
use super::super::{Expected, ParseError, ParseErrorKind, Parser, TokenSet};
use crate::interner::StringInterner;
use crate::lexer::token::{Token, TokenKind as K};
use crate::minic::ast::{Ast, BlockId, ExprId, ExprKind, StmtId, StmtKind, TypeKind};
use crate::minic::lexer::{MiniCLexer, MiniCLexerError};
use crate::source::Span;

// 共享不可变的 DFA。每次解析都新建 runner、Cursor、名字表与 AST。
fn lexer() -> &'static MiniCLexer {
    static LEXER: OnceLock<MiniCLexer> = OnceLock::new();
    LEXER.get_or_init(|| MiniCLexer::new().expect("build MiniC lexer"))
}

fn parser_for<'src, 'ctx>(
    source: &'src str,
    names: &'ctx mut StringInterner,
) -> Parser<'src, 'ctx, std::vec::IntoIter<Token>> {
    let tokens = lexer()
        .runner(source)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    Parser::new(source, tokens.into_iter(), names)
}

fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn missing(expected: K, at: usize) -> ParseError {
    ParseError {
        kind: ParseErrorKind::MissingToken { expected },
        span: Span::empty(at),
    }
}

fn unexpected(expected: Expected, found: Option<K>, span: Span) -> ParseError {
    ParseError {
        kind: ParseErrorKind::UnexpectedToken { expected, found },
        span,
    }
}

fn missing_expr(found: K, at: usize) -> ParseError {
    // 这些用例中触发诊断的分隔符或运算符均为单字节。
    unexpected(Expected::Expression, Some(found), span(at, at + 1))
}

fn unclosed_block(eof: usize) -> ParseError {
    unexpected(Expected::Token(K::RightBrace), None, Span::empty(eof))
}

struct Tree<'src> {
    source: &'src str,
    ast: Ast,
    names: StringInterner,
    root: StmtId,
}

impl Tree<'_> {
    fn slice(&self, s: Span) -> &str {
        &self.source[s.start..s.end]
    }

    fn expr(&self, id: ExprId) -> String {
        let node = self.ast.expr(id);
        match &node.kind {
            ExprKind::Identifier(name) => self.names.resolve(*name).to_owned(),
            ExprKind::Literal(_) => self.slice(node.span).to_owned(),
            ExprKind::Unary { op, operand } => format!("({op:?} {})", self.expr(*operand)),
            ExprKind::Binary { op, lhs, rhs } => {
                format!("({op:?} {} {})", self.expr(*lhs), self.expr(*rhs))
            }
            ExprKind::Assign { target, value } => {
                format!("(= {} {})", self.expr(*target), self.expr(*value))
            }
            ExprKind::Call { callee, args } => {
                let mut parts = vec!["call".to_owned(), self.expr(*callee)];
                parts.extend(args.iter().map(|&arg| self.expr(arg)));
                format!("({})", parts.join(" "))
            }
            ExprKind::Error => "<error>".into(),
        }
    }

    fn block(&self, id: BlockId) -> String {
        let items = &self.ast.block(id).statements;
        let body: Vec<_> = items.iter().map(|&s| self.stmt(s)).collect();
        format!("[{}]", body.join(" "))
    }

    fn stmt(&self, id: StmtId) -> String {
        match &self.ast.stmt(id).kind {
            StmtKind::Empty => ";".into(),
            StmtKind::Expr(e) => format!("(expr {})", self.expr(*e)),
            StmtKind::Return(None) => "(return)".into(),
            StmtKind::Return(Some(e)) => format!("(return {})", self.expr(*e)),
            StmtKind::Block(b) => self.block(*b),
            StmtKind::VarDecl { ty, declarators } => {
                let mut parts = vec![format!("{:?}", ty.kind)];
                for decl in declarators {
                    let name = self.names.resolve(decl.ident.name);
                    parts.push(match decl.initializer {
                        None => name.to_owned(),
                        Some(e) => format!("({name} {})", self.expr(e)),
                    });
                }
                format!("({})", parts.join(" "))
            }
            StmtKind::While { condition, body } => {
                format!("(while {} {})", self.expr(*condition), self.block(*body))
            }
            StmtKind::If { branches, else_branch } => {
                let mut parts = vec!["if".to_owned()];
                for b in branches {
                    parts.push(format!("({} {})", self.expr(b.condition), self.block(b.body)));
                }
                if let Some(b) = else_branch {
                    parts.push(format!("(else {})", self.block(*b)));
                }
                format!("({})", parts.join(" "))
            }
            StmtKind::Error => "<stmt-error>".into(),
        }
    }
}

// 保留惰性输入链，分别检查两层诊断，并确保所有输入都已消费。
fn parse<'a>(source: &'a str, errors: &[ParseError], lexical: &[Span]) -> Tree<'a> {
    let mut names = StringInterner::new();
    let mut adapter = LexerAdapter::new(lexer().runner(source));
    let (ast, root) = {
        let mut p = Parser::new(source, &mut adapter, &mut names);
        let root = p.parse_stmt().unwrap_or_else(|e| panic!("{source:?}: {e:?}"));
        assert!(p.is_eof(), "{source:?}: remaining token {:?}", p.current());
        assert_eq!(p.errors.as_slice(), errors, "{source:?}");
        (p.ast, root)
    };
    let spans: Vec<_> = adapter.errors().iter().map(MiniCLexerError::span).collect();
    assert_eq!(spans.as_slice(), lexical, "{source:?}");
    Tree {
        source,
        ast,
        names,
        root,
    }
}

macro_rules! cases {
    ($($name:ident: $src:literal => $tree:literal $(, $diag:expr)*;)+) => {
        $(
            #[test]
            fn $name() {
                let tree = parse($src, &[$($diag),*], &[]);
                assert_eq!(tree.stmt(tree.root), $tree, "{}", $src);
            }
        )+
    };
}

// 正常输入要同时满足 AST 正确、没有诊断、恰好到 EOF。
cases! {
    empty_stmt: ";" => ";";
    literal_stmt: "42;" => "(expr 42)";
    float_stmt: "1.5e+2 / 3;" => "(expr (Div 1.5e+2 3))";
    identifier_stmt: "value_2;" => "(expr value_2)";
    grouped_stmt: "((a+b));" => "(expr (Add a b))";
    positive_stmt: "+n;" => "(expr (Pos n))";
    negative_call_stmt: "-f(1);" => "(expr (Neg (call f 1)))";
    logical_not_stmt: "!done;" => "(expr (Not done))";
    chained_assign_stmt: "a=b=1;" => "(expr (= a (= b 1)))";
    chained_call_stmt: "choose()(x);" => "(expr (call (call choose) x))";
    call_argument_resets_precedence: "a*f(b+c,d);" => "(expr (Mul a (call f (Add b c) d)))";
    return_void: "return;" => "(return)";
    return_constant: "return 0;" => "(return 0)";
    return_precedence: "return a+b*c;" => "(return (Add a (Mul b c)))";
    return_assignment: "return x=f(2);" => "(return (= x (call f 2)))";
    return_group: "return (a+b)*c;" => "(return (Mul (Add a b) c))";
    return_after_line_comment: "return // 中文\n x;" => "(return x)";
    decl_no_initializer: "int x;" => "(Int x)";
    decl_initializer: "int n=12;" => "(Int (n 12))";
    void_is_parsed_before_semantic_checks: "void x;" => "(Void x)";
    decl_several_names: "int a,b,c;" => "(Int a b c)";
    decl_mixed: "int a,b=1,c;" => "(Int a (b 1) c)";
    decl_sequential_references: "int a=1,b=a+1,c=b+1;" => "(Int (a 1) (b (Add a 1)) (c (Add b 1)))";
    decl_assignment_is_in_initializer: "int a=b=3,c=4;" => "(Int (a (= b 3)) (c 4))";
    decl_call_commas: "int a=f(1,2),b=3;" => "(Int (a (call f 1 2)) (b 3))";
    decl_nested_commas: "int a=f(g(1,2),h()),b;" => "(Int (a (call f (call g 1 2) (call h))) b)";
    decl_comment_before_comma: "int x=1/*,y*/,z;" => "(Int (x 1) z)";
    empty_block: "{}" => "[]";
    block_comments_only: "{ /* } */ // {\n }" => "[]";
    empty_statements_are_preserved: "{;;;}" => "[; ; ;]";
    nested_empty_blocks: "{{}{}}" => "[[] []]";
    block_item_order: "{int a; a=3; return a;}" => "[(Int a) (expr (= a 3)) (return a)]";
    block_distinguishes_shadowed_decls: "{int x=1;{int x=2;}return x;}" => "[(Int (x 1)) [(Int (x 2))] (return x)]";
    while_empty: "while(1){}" => "(while 1 [])";
    while_empty_stmt: "while(x){;}" => "(while x [;])";
    while_condition: "while(x>0){x=x-1;}" => "(while (Gt x 0) [(expr (= x (Sub x 1)))])";
    while_nested: "while(a){while(b){f();}}" => "(while a [(while b [(expr (call f))])])";
    while_assignment_condition: "while(x=read()){}" => "(while (= x (call read)) [])";
    if_no_else: "if(x){}" => "(if (x []))";
    if_else: "if(x){return 1;}else{return 0;}" => "(if (x [(return 1)]) (else [(return 0)]))";
    if_empty_else_is_present: "if(x){}else{}" => "(if (x []) (else []))";
    else_if_flat: "if(a){}else if(b){}" => "(if (a []) (b []))";
    else_if_order: "if(a){f();}else if(b){g();}else if(c){h();}else{;}" =>
        "(if (a [(expr (call f))]) (b [(expr (call g))]) (c [(expr (call h))]) (else [;]))";
    else_block_containing_if_is_nested: "if(a){}else{if(b){}}" => "(if (a []) (else [(if (b []))]))";
    inner_and_outer_else: "if(a){if(b){}else{;}}else{}" => "(if (a [(if (b []) (else [;]))]) (else []))";
    if_after_comment: "if(a){}/* else */else if(b){}" => "(if (a []) (b []))";
    if_calls_and_logic: "if(f(a,b)&&!c){}" => "(if ((And (call f a b) (Not c)) []))";
    if_in_while: "while(x){if(y){return;}x=0;}" => "(while x [(if (y [(return)])) (expr (= x 0))])";
    statement_after_control_flow: "{if(a){}while(b){}return;}" => "[(if (a [])) (while b []) (return)]";
}

// 插入分隔符时，既要保留当前语句，也要让下一个 Token 归它的调用者处理。
cases! {
    expr_semi_at_eof: "x=1" => "(expr (= x 1))", missing(K::Semicolon, 3);
    return_semi_at_eof: "return 42  " => "(return 42)", missing(K::Semicolon, 9);
    decl_semi_at_eof: "int x" => "(Int x)", missing(K::Semicolon, 5);
    decl_before_int: "{int a=1 int b=2;}" => "[(Int (a 1)) (Int (b 2))]", missing(K::Semicolon, 8);
    decl_before_void: "{int a=1 void b;}" => "[(Int (a 1)) (Void b)]", missing(K::Semicolon, 8);
    expr_before_return: "{x=1 return x;}" => "[(expr (= x 1)) (return x)]", missing(K::Semicolon, 4);
    return_before_decl: "{return x int y;}" => "[(return x) (Int y)]", missing(K::Semicolon, 9);
    expr_before_if: "{x if(a){}}" => "[(expr x) (if (a []))]", missing(K::Semicolon, 2);
    call_before_while: "{f() while(a){}}" => "[(expr (call f)) (while a [])]", missing(K::Semicolon, 4);
    return_before_block: "{return 1 {;}}" => "[(return 1) [;]]", missing(K::Semicolon, 9);
    decl_before_close: "{int x}" => "[(Int x)]", missing(K::Semicolon, 6);
    expr_before_close: "{x}" => "[(expr x)]", missing(K::Semicolon, 2);
    return_before_close: "{return x}" => "[(return x)]", missing(K::Semicolon, 9);
    if_missing_close: "if(x {}" => "(if (x []))", missing(K::RightParen, 4);
    while_missing_close: "while(a>1 {}" => "(while (Gt a 1) [])", missing(K::RightParen, 9);
    else_if_missing_close: "if(a){}else if(b {}" => "(if (a []) (b []))", missing(K::RightParen, 16);
    condition_without_value: "if(){}" => "(if (<error> []))", missing_expr(K::RightParen, 3);
    while_without_value: "while(){}" => "(while <error> [])", missing_expr(K::RightParen, 6);
    missing_initializer_before_comma: "int a=,b=2;" => "(Int (a <error>) (b 2))", missing_expr(K::Comma, 6);
    initializer_with_missing_arg: "int a=f(1,,3),b;" =>
        "(Int (a (call f 1 <error> 3)) b)", missing_expr(K::Comma, 10);
    recovered_decl_keeps_name: "{int a=;int b=2;return b;}" =>
        "[(Int (a <error>)) (Int (b 2)) (return b)]", missing_expr(K::Semicolon, 7);
    missing_operands_in_two_statements: "{int a=1+; f(,x);return 2;}" =>
        "[(Int (a (Add 1 <error>))) (expr (call f <error> x)) (return 2)]",
        missing_expr(K::Semicolon, 9), missing_expr(K::Comma, 13);
    three_insertions_in_order: "{int n=1\nif(n {return n}}" => "[(Int (n 1)) (if (n [(return n)]))]",
        missing(K::Semicolon, 8), missing(K::RightParen, 13), missing(K::Semicolon, 23);
}

// 94edf1b 的缺失右花括号仍通过 UnexpectedToken 在 EOF 报告。
// 不可恢复的语句由 Block 跳过，已解析的相邻语句必须保留。
cases! {
    eof_after_open: "{" => "[]", unclosed_block(1);
    eof_in_if_body: "if (x) { return 1;" => "(if (x [(return 1)]))", unclosed_block(18);
    eof_in_two_blocks: "{while(x){return 1;" =>
        "[(while x [(return 1)])]", unclosed_block(19), unclosed_block(19);
    missing_semi_and_brace: "{x" => "[(expr x)]", missing(K::Semicolon, 2), unclosed_block(2);
    skip_bad_decl: "{int ; return 1;}" => "[(return 1)]",
        unexpected(Expected::Token(K::Identifier), Some(K::Semicolon), span(5, 6));
    skip_trailing_decl_comma: "{int a,; int b;}" => "[(Int b)]",
        unexpected(Expected::Token(K::Identifier), Some(K::Semicolon), span(7, 8));
    retain_return_after_bad_call: "{f(1;return 2;}" => "[(return 2)]",
        unexpected(Expected::Token(K::RightParen), Some(K::Semicolon), span(4, 5));
    no_insertion_before_arbitrary_identifier: "{x y;return z;}" => "[(return z)]",
        unexpected(Expected::Token(K::Semicolon), Some(K::Identifier), span(3, 4));
    skip_orphan_else: "{else; int a;}" => "[(Int a)]",
        unexpected(Expected::Statement, Some(K::KeywordElse), span(1, 5));
    repeated_invalid_tokens_reach_sync: "{else else else;return 0;}" => "[(return 0)]",
        unexpected(Expected::Statement, Some(K::KeywordElse), span(1, 5));
    duplicate_else_never_overwrites_first: "{if(x){}else{}else{}return;}" =>
        "[(if (x []) (else [])) [] (return)]",
        unexpected(Expected::Statement, Some(K::KeywordElse), span(14, 18));
    sync_at_keyword_without_eating_it: "{int + return 1;}" => "[(return 1)]",
        unexpected(Expected::Token(K::Identifier), Some(K::Plus), span(5, 6));
    sync_at_enclosing_brace: "{int + }" => "[]",
        unexpected(Expected::Token(K::Identifier), Some(K::Plus), span(5, 6));
    nested_error_stays_in_its_block: "{if(x){int ;}return;}" => "[(if (x [])) (return)]",
        unexpected(Expected::Token(K::Identifier), Some(K::Semicolon), span(11, 12));
    three_distinct_recovery_paths: "{int a=1+;int ;return 2}" => "[(Int (a (Add 1 <error>))) (return 2)]",
        missing_expr(K::Semicolon, 9),
        unexpected(Expected::Token(K::Identifier), Some(K::Semicolon), span(14, 15)),
        missing(K::Semicolon, 23);
}

// 单独调用 parse_stmt 时，无法恢复的错误应交给外层。检查出错的 Token 没有被消费。
macro_rules! rejects {
    ($($name:ident: $src:literal => $expected:expr, $found:expr, $span:expr;)+) => {
        $(
            #[test]
            fn $name() {
                let mut names = StringInterner::new();
                let mut p = parser_for($src, &mut names);
                let error = p.parse_stmt().expect_err("statement must fail");
                let found: Option<K> = $found;
                assert_eq!(error, unexpected($expected, found, $span));
                assert_eq!(p.current().map(|t| (t.kind, t.span)), found.map(|k| (k, $span)));
                assert!(p.errors.is_empty(), "propagated error was reported twice");
            }
        )+
    };
}

rejects! {
    stmt_at_eof: "" => Expected::Statement, None, Span::empty(0);
    right_brace_belongs_to_block: "}" => Expected::Statement, Some(K::RightBrace), span(0, 1);
    unmatched_else: "else{}" => Expected::Statement, Some(K::KeywordElse), span(0, 4);
    comma_cannot_begin_stmt: ",x;" => Expected::Statement, Some(K::Comma), span(0, 1);
    declaration_needs_name: "int ;" => Expected::Token(K::Identifier), Some(K::Semicolon), span(4, 5);
    second_name_is_required: "int x,;" => Expected::Token(K::Identifier), Some(K::Semicolon), span(6, 7);
    decl_cannot_start_with_number: "int 3;" => Expected::Token(K::Identifier), Some(K::Integer), span(4, 5);
    if_needs_open_paren: "if x {}" => Expected::Token(K::LeftParen), Some(K::Identifier), span(3, 4);
    while_needs_open_paren: "while x {}" => Expected::Token(K::LeftParen), Some(K::Identifier), span(6, 7);
    if_requires_braces: "if(a)x;" => Expected::Token(K::LeftBrace), Some(K::Identifier), span(5, 6);
    while_rejects_bare_semi: "while(1);" => Expected::Token(K::LeftBrace), Some(K::Semicolon), span(8, 9);
    else_requires_block_or_if: "if(a){}else x;" => Expected::Token(K::LeftBrace), Some(K::Identifier), span(12, 13);
    missing_else_at_eof: "if(a){}else" => Expected::Token(K::LeftBrace), None, Span::empty(11);
    bad_condition_closer: "if(a x){}" => Expected::Token(K::RightParen), Some(K::Identifier), span(5, 6);
    no_semi_insert_before_comma: "x,y;" => Expected::Token(K::Semicolon), Some(K::Comma), span(1, 2);
}

// Span 使用 UTF-8 字节偏移，范围左闭右开。
#[test]
fn grouped_stmt_and_literal_have_different_spans() {
    let src = "/*中文*/ ((123));  ";
    let t = parse(src, &[], &[]);
    let stmt = t.ast.stmt(t.root);
    let StmtKind::Expr(e) = &stmt.kind else {
        panic!("expected expression statement")
    };
    assert_eq!(stmt.span.start, src.find('(').unwrap());
    assert_eq!(t.slice(stmt.span), "((123));");
    assert_eq!(t.slice(t.ast.expr(*e).span), "123");
}

#[test]
fn declarator_spans_exclude_separators() {
    let t = parse(" int a, b = ((123)), c = foo(1, 2); ", &[], &[]);
    let stmt = t.ast.stmt(t.root);
    let StmtKind::VarDecl { ty, declarators } = &stmt.kind else {
        panic!("expected declaration")
    };
    assert_eq!(t.slice(stmt.span), t.source.trim());
    assert_eq!(ty.kind, TypeKind::Int);
    assert_eq!(t.slice(ty.span), "int");
    let parts: Vec<_> = declarators.iter().map(|d| t.slice(d.span)).collect();
    assert_eq!(parts, ["a", "b = ((123))", "c = foo(1, 2)"]);
    let init = declarators[1].initializer.unwrap();
    assert_eq!(t.slice(t.ast.expr(init).span), "123");
}

#[test]
fn declaration_and_reference_share_a_name_id() {
    let t = parse("int x=x;", &[], &[]);
    let StmtKind::VarDecl { declarators, .. } = &t.ast.stmt(t.root).kind else {
        panic!("expected declaration")
    };
    let decl = &declarators[0];
    assert_eq!(t.names.len(), 1);
    assert_eq!(t.names.resolve(decl.ident.name), "x");
    let init = t.ast.expr(decl.initializer.unwrap());
    assert_eq!(init.kind, ExprKind::Identifier(decl.ident.name));
}

#[test]
fn if_chain_spans_start_at_each_if() {
    let t = parse(" if (x) {;} else if(y) {} else {return;} ", &[], &[]);
    let stmt = t.ast.stmt(t.root);
    let StmtKind::If {
        branches,
        else_branch,
    } = &stmt.kind
    else {
        panic!("expected if")
    };
    assert_eq!(branches.len(), 2);
    assert_eq!(t.slice(stmt.span), t.source.trim());
    assert_eq!(t.slice(branches[0].span), "if (x) {;}");
    assert_eq!(t.slice(branches[1].span), "if(y) {}");
    assert_eq!(t.slice(t.ast.block(else_branch.unwrap()).span), "{return;}");
}

#[test]
fn while_span_includes_body_and_excludes_trivia() {
    let t = parse(" while ((n)) { return n; } // tail", &[], &[]);
    let stmt = t.ast.stmt(t.root);
    let StmtKind::While { condition, body } = &stmt.kind else {
        panic!("expected while")
    };
    let block = t.ast.block(*body);
    assert_eq!(t.slice(stmt.span), "while ((n)) { return n; }");
    assert_eq!(t.slice(t.ast.expr(*condition).span), "n");
    assert_eq!(t.slice(block.span), "{ return n; }");
    assert_eq!(t.slice(t.ast.stmt(block.statements[0]).span), "return n;");
}

#[test]
fn missing_initializer_is_distinct_from_absent_initializer() {
    let t = parse("int a, b=;", &[missing_expr(K::Semicolon, 9)], &[]);
    let StmtKind::VarDecl { declarators, .. } = &t.ast.stmt(t.root).kind else {
        panic!("expected declaration")
    };
    assert_eq!(declarators.len(), 2);
    assert!(declarators[0].initializer.is_none());
    let error = t.ast.expr(declarators[1].initializer.unwrap());
    assert_eq!(error.kind, ExprKind::Error);
    assert_eq!(error.span, Span::empty(9));
}

#[test]
fn inserted_semi_ends_stmt_before_comment() {
    let src = "{x /* 中文 */ return 1;}";
    let t = parse(src, &[missing(K::Semicolon, 2)], &[]);
    let StmtKind::Block(b) = &t.ast.stmt(t.root).kind else {
        panic!("expected block")
    };
    let items = &t.ast.block(*b).statements;
    assert_eq!(items.len(), 2);
    assert_eq!(t.ast.stmt(items[0]).span, span(1, 2));
    assert_eq!(t.slice(t.ast.stmt(items[1]).span), "return 1;");
}

#[test]
fn unterminated_block_extends_through_trailing_whitespace() {
    let src = " {return 1;\n\n";
    let t = parse(src, &[unclosed_block(src.len())], &[]);
    let stmt = t.ast.stmt(t.root);
    let StmtKind::Block(b) = &stmt.kind else {
        panic!("expected block")
    };
    assert_eq!(stmt.span, span(1, src.len()));
    assert_eq!(t.ast.block(*b).span, stmt.span);
    assert_eq!(t.block(*b), "[(return 1)]");
}

// 只有真实输入会推进 Cursor。合成 Token 仅交给当前调用者。
#[test]
fn real_token_takes_priority_over_insertion() {
    let mut names = StringInterner::new();
    let mut p = parser_for(" ;x", &mut names);
    let semi = p
        .expect_or_insert(K::Semicolon, TokenSet::singleton(K::Semicolon))
        .unwrap();
    assert!(!semi.is_synthetic());
    assert_eq!(semi.span, span(1, 2));
    assert_eq!(p.previous(), Some(semi));
    assert_eq!(p.cursor.position(), 1);
    assert_eq!(p.current_kind(), Some(K::Identifier));
    assert!(p.errors.is_empty());
}

#[test]
fn insertion_before_first_token_uses_zero() {
    let mut names = StringInterner::new();
    let mut p = parser_for("  {", &mut names);
    let close = p.expect_or_insert(K::RightParen, CONDITION_RECOVERY).unwrap();
    assert!(close.is_synthetic());
    assert_eq!(close.kind, K::RightParen);
    assert_eq!(close.span, Span::empty(0));
    assert_eq!(p.errors, [missing(K::RightParen, 0)]);
    assert_eq!(p.cursor.position(), 0);
    assert_eq!(p.previous(), None);
    assert_eq!(p.current_kind(), Some(K::LeftBrace));
}

#[test]
fn insertion_preserves_previous_and_buffered_lookahead() {
    let mut names = StringInterner::new();
    let mut p = parser_for("x /* 文 */ return 3;", &mut names);
    let x = p.expect(K::Identifier).unwrap();
    let next = p.current().unwrap();
    let after = p.cursor.lookahead(1).unwrap();
    let semi = p.expect_or_insert(K::Semicolon, SEMICOLON_RECOVERY).unwrap();
    assert!(semi.is_synthetic());
    assert_eq!(semi.kind, K::Semicolon);
    assert_eq!(semi.span, Span::empty(1));
    assert_eq!(p.errors, [missing(K::Semicolon, 1)]);
    assert_eq!(p.cursor.position(), 1);
    assert_eq!(p.previous(), Some(x));
    assert_eq!(p.previous_kind(), Some(K::Identifier));
    assert_eq!(p.previous_end(), 1);
    assert_eq!(p.bump(), Some(next));
    assert_eq!(p.bump(), Some(after));
    assert_eq!(p.current_kind(), Some(K::Semicolon));
}

#[test]
fn insertion_at_eof_works_even_with_empty_recovery_set() {
    let mut names = StringInterner::new();
    let mut p = parser_for("x  ", &mut names);
    let x = p.bump().unwrap();
    let semi = p.expect_or_insert(K::Semicolon, TokenSet::empty()).unwrap();
    assert_eq!(semi.span, Span::empty(1));
    assert!(semi.is_synthetic());
    assert_eq!(p.previous(), Some(x));
    assert_eq!(p.cursor.position(), 1);
    assert!(p.is_eof());
    assert_eq!(p.errors, [missing(K::Semicolon, 1)]);
}

#[test]
fn failed_insertion_neither_reports_nor_consumes() {
    let mut names = StringInterner::new();
    let mut p = parser_for("a b", &mut names);
    let a = p.bump().unwrap();
    let b = p.current().unwrap();
    let err = p
        .expect_or_insert(K::Semicolon, SEMICOLON_RECOVERY)
        .unwrap_err();
    assert_eq!(err, unexpected(Expected::Token(K::Semicolon), Some(K::Identifier), b.span));
    assert_eq!(p.previous(), Some(a));
    assert_eq!(p.current(), Some(b));
    assert_eq!(p.cursor.position(), 1);
    assert!(p.errors.is_empty());
}

#[test]
fn parse_type_consumes_only_the_type() {
    let mut names = StringInterner::new();
    let mut p = parser_for(" void name", &mut names);
    let ty = p.parse_type().unwrap();
    assert_eq!(ty.kind, TypeKind::Void);
    assert_eq!(ty.span, span(1, 5));
    assert_eq!(p.current_kind(), Some(K::Identifier));
    let err = p.parse_type().unwrap_err();
    assert_eq!(err, unexpected(Expected::Type, Some(K::Identifier), span(6, 10)));
    assert_eq!(p.cursor.position(), 1);
    assert!(p.errors.is_empty());
}

#[test]
fn parse_type_at_eof_reports_the_source_end() {
    let mut names = StringInterner::new();
    let mut p = parser_for("  ", &mut names);
    let err = p.parse_type().unwrap_err();
    assert_eq!(err, unexpected(Expected::Type, None, Span::empty(2)));
    assert_eq!(p.cursor.position(), 0);
}

// LexerAdapter 已收集词法错误，Parser 只报告独立的语法错误。
#[test]
fn invalid_number_keeps_initializer_and_next_statement() {
    let src = "{int a=123abc int b=2;return b;}";
    let end = src.find(" int b").unwrap();
    let t = parse(src, &[missing(K::Semicolon, end)], &[span(7, end)]);
    assert_eq!(t.stmt(t.root), "[(Int (a <error>)) (Int (b 2)) (return b)]");
}

#[test]
fn lexical_error_in_return_covers_a_whole_utf8_character() {
    let t = parse("return 猫;", &[], &[span(7, 10)]);
    let StmtKind::Return(Some(e)) = &t.ast.stmt(t.root).kind else {
        panic!("expected return with a placeholder")
    };
    let node = t.ast.expr(*e);
    assert_eq!(node.kind, ExprKind::Error);
    assert_eq!(t.slice(node.span), "猫");
}

#[test]
fn lexical_error_starting_stmt_is_not_reported_twice() {
    let t = parse("{@;return 1;}", &[], &[span(1, 2)]);
    assert_eq!(t.stmt(t.root), "[(return 1)]");
}

#[test]
fn unterminated_comment_and_missing_brace_are_independent() {
    let src = "{x;/* unfinished";
    let t = parse(src, &[unclosed_block(src.len())], &[span(3, src.len())]);
    assert_eq!(t.stmt(t.root), "[(expr x)]");
}

#[test]
fn long_else_if_chain_remains_flat() {
    let mut src = String::from("if(x){}");
    src.push_str(&"else if(y){}".repeat(256));
    src.push_str("else{}");
    let t = parse(&src, &[], &[]);
    let StmtKind::If {
        branches,
        else_branch,
    } = &t.ast.stmt(t.root).kind
    else {
        panic!("expected if")
    };
    assert_eq!(branches.len(), 257);
    assert!(else_branch.is_some());
    assert_eq!(t.slice(branches[256].span), "if(y){}");
}

#[test]
fn repeated_statement_errors_still_reach_the_last_return() {
    let mut src = String::from("{");
    let mut errors = Vec::new();
    for _ in 0..128 {
        let start = src.len();
        src.push_str("else;");
        errors.push(unexpected(
            Expected::Statement,
            Some(K::KeywordElse),
            span(start, start + 4),
        ));
    }
    src.push_str("return 42;}");
    let t = parse(&src, &errors, &[]);
    assert_eq!(t.stmt(t.root), "[(return 42)]");
}
