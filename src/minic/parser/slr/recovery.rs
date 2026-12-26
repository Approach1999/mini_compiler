use super::{Nonterminal, actions::Value, token_kind};
use crate::{
    lexer::token::{
        Token,
        TokenKind::{self, *},
    },
    lr::{
        ErrorRecovery,
        Lookahead::{Eof, Terminal},
        ProbeResult::{Accepted, Shifted},
        Recovery, RecoveryContext,
    },
    minic::parser::{
        Expected, ParseError, ParseErrorKind,
        cursor::TokenCursor,
        op::InfixOp,
        sets::{
            CONDITION_RECOVERY, EXPR_RECOVERY_BASE, PARAMETER_LIST_RECOVERY, SEMICOLON_RECOVERY,
            STMT_SYNC_START, TYPE_FIRST,
        },
    },
    source::Span,
};
use std::cell::{Cell, RefCell};

type Context<'a> = RecoveryContext<'a, TokenKind, Nonterminal, Span, Value>;

pub(super) struct MiniCRecovery<'a, I> {
    eof: Span,
    previous_end: &'a Cell<usize>,
    cursor: &'a RefCell<TokenCursor<I>>,
    errors: &'a mut Vec<ParseError>,
    repair_limit: usize,
    statement_restart: Option<usize>,
}

impl<'a, I: Iterator<Item = Token>> MiniCRecovery<'a, I> {
    pub(super) fn new(
        source_len: usize,
        previous_end: &'a Cell<usize>,
        cursor: &'a RefCell<TokenCursor<I>>,
        errors: &'a mut Vec<ParseError>,
    ) -> Self {
        Self {
            eof: Span::empty(source_len),
            previous_end,
            cursor,
            errors,
            repair_limit: 3,
            statement_restart: None,
        }
    }

    fn synchronize(
        &mut self,
        ctx: &Context<'_>,
        found: Option<TokenKind>,
        span: Span,
    ) -> Recovery<TokenKind, Span> {
        let (scope, pop) = boundary(ctx);
        let mut cursor = self.cursor.borrow_mut();
        // 第 0 个符号已在 LR 驱动手中，cursor.current() 从第 1 个开始。
        let mut peek = |n: usize| {
            if n == 0 {
                found
            } else {
                cursor.lookahead(n - 1).map(|t| t.kind)
            }
        };
        let skip = match scope {
            Scope::Block => skip_statement(&mut peek),
            Scope::Program => skip_function(&mut peek),
        };
        if pop == 0 && skip == 0 {
            return Recovery::Abort;
        }
        if matches!(scope, Scope::Block) {
            self.statement_restart = Some(ctx.position + skip);
        }

        // 词法器已报告的错误不再附加语法诊断。
        if found != Some(Error) {
            self.errors.push(ParseError {
                kind: ParseErrorKind::UnexpectedToken {
                    expected: expected(ctx, scope, pop),
                    found,
                },
                span,
            });
        }
        if skip == 0 {
            Recovery::Pop(pop)
        } else {
            Recovery::Synchronize { pop, skip }
        }
    }
}

#[derive(Clone, Copy)]
enum Scope {
    Block,
    Program,
}

// 非法的向前看符号可能挡住上一条语句或函数的最后几次归约。
// 能用 '}' 或 EOF 走到边界时保留整栈，让下一个合法输入触发这些归约。
fn boundary(ctx: &Context<'_>) -> (Scope, usize) {
    if shifts(ctx, &[RightBrace]) {
        return (Scope::Block, 0);
    }
    if ctx.probe().step(&Eof) == Accepted {
        return (Scope::Program, 0);
    }
    for (pop, value) in ctx.values.iter().rev().enumerate() {
        match value {
            Value::Stmts(_) => return (Scope::Block, pop),
            Value::Program => return (Scope::Program, pop),
            _ => {}
        }
    }
    (Scope::Program, ctx.values.len())
}

// 与递归下降的 synchronize_stmt 一致：分号属于坏语句，右花括号留给外层块。
fn skip_statement(peek: &mut impl FnMut(usize) -> Option<TokenKind>) -> usize {
    let mut n = 0;
    while let Some(t) = peek(n) {
        if t == Semicolon {
            return n + 1;
        }
        if t == RightBrace || STMT_SYNC_START.contains(t) {
            break;
        }
        n += 1;
    }
    n
}

// 与 looks_like_function 一样保留“类型 + 标识符”。坏函数体内的声明不能当作函数头。
fn skip_function(peek: &mut impl FnMut(usize) -> Option<TokenKind>) -> usize {
    let mut n = 0;
    let mut depth = 0;
    while let Some(t) = peek(n) {
        if depth == 0 && TYPE_FIRST.contains(t) && peek(n + 1) == Some(Identifier) {
            break;
        }
        n += 1;
        if t == LeftBrace {
            depth += 1;
        } else if t == RightBrace && depth > 0 {
            depth -= 1;
            if depth == 0 {
                break;
            }
        }
    }
    n
}

// 将表中的候选列折叠为递归下降在同一语法位置使用的期望项。
fn expected(ctx: &Context<'_>, scope: Scope, pop: usize) -> Expected {
    if pop == 0 {
        return match scope {
            Scope::Block => Expected::Statement,
            Scope::Program => Expected::Type,
        };
    }
    if let [Terminal(t)] = ctx.expected().as_slice() {
        return Expected::Token(*t);
    }
    if shifts(ctx, &[LeftBrace]) {
        return Expected::Token(LeftBrace);
    }
    if shifts(ctx, &[KeywordInt]) {
        return Expected::Type;
    }
    if shifts(ctx, &[Error]) {
        return Expected::Expression;
    }
    if shifts(ctx, &[RightParen]) {
        return Expected::Token(RightParen);
    }
    Expected::Token(Semicolon)
}

// 试探包含归约和 GOTO，不能仅凭 ACTION 行中存在某个终结符就插入它。
fn shifts(ctx: &Context<'_>, tokens: &[TokenKind]) -> bool {
    let mut probe = ctx.probe();
    tokens.iter().all(|&t| probe.step(&Terminal(t)) == Shifted)
}

// 与 ExprContext 一致，分组内部继承外层初始化器和实参列表的逗号边界。
fn comma_boundary(values: &[Value]) -> bool {
    let statement = values
        .rsplit(|v| matches!(v, Value::Stmts(_)))
        .next()
        .unwrap_or_default();
    matches!(statement.first(), Some(Value::Type(_)))
        || statement
            .windows(2)
            .any(|pair| matches!(pair, [Value::Expr(_), Value::Tok(t)] if t.kind == LeftParen))
}

fn repair(ctx: &Context<'_>, found: Option<TokenKind>) -> Option<TokenKind> {
    // 块内本来就允许空语句。EOF 时优先闭合块，避免不断插入分号。
    if shifts(ctx, &[RightBrace]) {
        return found.is_none().then_some(RightBrace);
    }

    let before_block =
        found.is_none_or(|t| CONDITION_RECOVERY.contains(t) || PARAMETER_LIST_RECOVERY.contains(t));
    // 函数头只读到左括号就到达 EOF 时，原解析器会先尝试解析形参类型。
    if found.is_none() && shifts(ctx, &[KeywordInt]) {
        return None;
    }
    if before_block && shifts(ctx, &[RightParen, LeftBrace]) {
        return Some(RightParen);
    }

    // 只在调用、初始化或分组等确实能接收该分隔符的上下文补操作数。
    // return 后若并非真实的 ';'，与递归下降一样先尝试恢复表达式。
    let needs_expr = found.is_none_or(|t| {
        EXPR_RECOVERY_BASE.contains(t)
            || matches!(t, Comma | RightParen)
            || InfixOp::from_token(t).is_some()
    });
    let before_stmt = found.is_none_or(|t| SEMICOLON_RECOVERY.contains(t));
    let next = found.unwrap_or(RightBrace);
    if needs_expr
        && (shifts(ctx, &[Error, next])
            || (before_stmt && shifts(ctx, &[Error, Semicolon, next]))
            || (found.is_none_or(|t| {
                EXPR_RECOVERY_BASE.contains(t) || (t == Comma && comma_boundary(ctx.values))
            }) && shifts(ctx, &[Error, RightParen])))
    {
        return Some(Error);
    }
    if before_stmt && shifts(ctx, &[Semicolon, next]) {
        return Some(Semicolon);
    }
    None
}

impl<I: Iterator<Item = Token>> ErrorRecovery<TokenKind, Nonterminal, Span, Value>
    for MiniCRecovery<'_, I>
{
    fn max_repairs_per_position(&self) -> usize {
        self.repair_limit
    }

    fn reject_lookahead(&self, ctx: &Context<'_>) -> bool {
        match ctx.lookahead {
            // 语句开头的词法错误应跳过整条语句，表达式内部则保留占位节点。
            Terminal(Error) => shifts(ctx, &[RightBrace]),
            // 同步后重新开始一条语句，不能跨过被跳过的语句把 else 接到前一个 if。
            Terminal(KeywordElse) => self.statement_restart == Some(ctx.position),
            _ => false,
        }
    }

    fn recover(&mut self, ctx: &Context<'_>) -> Recovery<TokenKind, Span> {
        let found = token_kind(*ctx.lookahead);
        let current = ctx.payload.copied().unwrap_or(self.eof);
        // 普通位置只需局部修复。EOF 还可能要逐层闭合嵌套块，以首次出错时的栈深为界。
        if found.is_none() && ctx.repairs == 0 {
            self.repair_limit += ctx.values.len();
        }
        let Some(token) = repair(ctx, found) else {
            return self.synchronize(ctx, found, current);
        };
        let (kind, span) = match token {
            Error => (
                ParseErrorKind::UnexpectedToken {
                    expected: Expected::Expression,
                    found,
                },
                current,
            ),
            RightBrace => (
                ParseErrorKind::UnexpectedToken {
                    expected: Expected::Token(RightBrace),
                    found: None,
                },
                self.eof,
            ),
            _ => (
                ParseErrorKind::MissingToken { expected: token },
                Span::empty(self.previous_end.get()),
            ),
        };
        self.errors.push(ParseError { kind, span });
        Recovery::Insert(token, Span::empty(span.start))
    }
}
