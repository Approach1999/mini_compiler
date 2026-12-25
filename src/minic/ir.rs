//! MiniC 四元式。名字尚未做作用域绑定，字面量保留源码位置。

mod display;
mod lower;

pub use lower::{LowerError, LowerErrorKind, lower_program};

use crate::{
    interner::NameId,
    minic::ast::{BinaryOp, LiteralKind, UnaryOp},
    source::Span,
};

/// 临时变量在每个函数内独立编号，从 1 开始。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TempId(pub usize);

/// 跳转只引用当前函数内的标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LabelId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Operand {
    Name(NameId),
    Literal(LiteralKind, Span),
    Bool(bool),
    Temp(TempId),
}

/// 各变体只保存对应指令需要的字段，输出时用 _ 补齐空位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quad {
    Binary {
        op: BinaryOp,
        lhs: Operand,
        rhs: Operand,
        result: TempId,
    },
    Unary {
        op: UnaryOp,
        operand: Operand,
        result: TempId,
    },
    Assign {
        value: Operand,
        target: NameId,
    },
    Copy {
        value: Operand,
        result: TempId,
    },
    Label(LabelId),
    Jump(LabelId),
    Branch {
        condition: Operand,
        when_true: bool,
        target: LabelId,
    },
    /// 从左到右压入实参的当前值。嵌套调用只取走栈顶的 argc 项。
    Arg(Operand),
    Call {
        callee: Operand,
        argc: usize,
        result: Option<TempId>,
    },
    Return(Option<Operand>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionIr {
    pub name: NameId,
    pub params: Vec<NameId>,
    pub quads: Vec<Quad>,
}
