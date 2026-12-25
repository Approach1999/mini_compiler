use super::{FunctionIr, Operand, Quad};
use crate::{
    interner::StringInterner,
    minic::ast::{BinaryOp, UnaryOp},
};
use std::fmt::Write;

impl FunctionIr {
    /// 使用解析该程序时的源码和驻留表还原操作数。% 前缀区分临时量和用户变量。
    pub fn format(&self, source: &str, names: &StringInterner) -> String {
        let show = |operand: Operand| match operand {
            Operand::Name(name) => names.resolve(name).to_owned(),
            Operand::Literal(_, span) => source[span.start..span.end].to_owned(),
            Operand::Bool(value) => u8::from(value).to_string(),
            Operand::Temp(id) => format!("%t{}", id.0),
        };
        let mut out = names.resolve(self.name).to_owned();
        if !self.params.is_empty() {
            let params = self
                .params
                .iter()
                .map(|&id| names.resolve(id))
                .collect::<Vec<_>>();
            write!(out, "({})", params.join(", ")).unwrap();
        }
        out.push_str(":\n");
        let blank = || "_".to_owned();
        let temp = |id| show(Operand::Temp(id));
        let label = |id: super::LabelId| format!("L{}", id.0);
        for &quad in &self.quads {
            let (op, arg1, arg2, result) = match quad {
                Quad::Binary {
                    op,
                    lhs,
                    rhs,
                    result,
                } => {
                    use BinaryOp::*;
                    let symbol = match op {
                        Add => "+",
                        Sub => "-",
                        Mul => "*",
                        Div => "/",
                        Rem => "%",
                        Eq => "==",
                        Ne => "!=",
                        Lt => "<",
                        Le => "<=",
                        Gt => ">",
                        Ge => ">=",
                        And => "&&",
                        Or => "||",
                    };
                    (symbol, show(lhs), show(rhs), temp(result))
                }
                Quad::Unary {
                    op,
                    operand,
                    result,
                } => {
                    let symbol = match op {
                        UnaryOp::Pos => "pos",
                        UnaryOp::Neg => "neg",
                        UnaryOp::Not => "!",
                    };
                    (symbol, show(operand), blank(), temp(result))
                }
                Quad::Assign { value, target } => {
                    ("=", show(value), blank(), show(Operand::Name(target)))
                }
                Quad::Copy { value, result } => ("=", show(value), blank(), temp(result)),
                Quad::Label(id) => ("label", blank(), blank(), label(id)),
                Quad::Jump(id) => ("jmp", blank(), blank(), label(id)),
                Quad::Branch {
                    condition,
                    when_true,
                    target,
                } => (
                    if when_true { "jnz" } else { "jz" },
                    show(condition),
                    blank(),
                    label(target),
                ),
                Quad::Arg(value) => ("arg", show(value), blank(), blank()),
                Quad::Call {
                    callee,
                    argc,
                    result,
                } => (
                    "call",
                    show(callee),
                    argc.to_string(),
                    result.map(temp).unwrap_or_else(blank),
                ),
                Quad::Return(value) => (
                    "ret",
                    value.map(show).unwrap_or_else(blank),
                    blank(),
                    blank(),
                ),
            };
            writeln!(out, "  ({op}, {arg1}, {arg2}, {result})").unwrap();
        }
        out
    }
}
