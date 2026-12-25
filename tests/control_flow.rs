//! 测试专用的整数四元式解释器，用执行结果验证跳转、短路和调用约定。
use mini_compiler::{
    interner::{NameId, StringInterner},
    minic::{
        ast::{BinaryOp, LiteralKind, UnaryOp},
        frontend::Frontend,
        ir::{FunctionIr, Operand, Quad, lower_program},
    },
};
use std::collections::HashMap;

fn run(source: &str) -> i64 {
    let mut names = StringInterner::new();
    let parsed = Frontend::new().unwrap().parse(source, &mut names);
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    let functions = lower_program(&parsed.ast).unwrap();
    execute(source, &functions, names.get("main").unwrap(), vec![], 0)
}

fn execute(
    source: &str,
    functions: &[FunctionIr],
    name: NameId,
    args: Vec<i64>,
    depth: usize,
) -> i64 {
    assert!(depth < 32, "runaway recursion");
    let f = functions.iter().find(|f| f.name == name).unwrap();
    assert_eq!(args.len(), f.params.len());
    let mut values: HashMap<_, _> = f
        .params
        .iter()
        .copied()
        .map(Operand::Name)
        .zip(args)
        .collect();
    let mut pending = Vec::new();
    let mut labels = HashMap::new();
    for (i, &quad) in f.quads.iter().enumerate() {
        if let Quad::Label(id) = quad {
            assert!(labels.insert(id, i).is_none(), "duplicate label");
        }
    }
    let mut pc = 0;
    for _ in 0..10_000 {
        let read = |op: Operand| match op {
            Operand::Literal(LiteralKind::Integer, span) => {
                source[span.start..span.end].parse().unwrap()
            }
            Operand::Bool(b) => i64::from(b),
            _ => values[&op],
        };
        let quad = f.quads[pc];
        pc += 1;
        match quad {
            Quad::Label(_) => {}
            Quad::Jump(id) => pc = labels[&id],
            Quad::Branch {
                condition,
                when_true,
                target,
            } => {
                if (read(condition) != 0) == when_true {
                    pc = labels[&target];
                }
            }
            Quad::Assign { value, target } => {
                values.insert(Operand::Name(target), read(value));
            }
            Quad::Copy { value, result } => {
                values.insert(Operand::Temp(result), read(value));
            }
            Quad::Unary {
                op,
                operand,
                result,
            } => {
                let x = read(operand);
                let value = match op {
                    UnaryOp::Pos => x,
                    UnaryOp::Neg => -x,
                    UnaryOp::Not => i64::from(x == 0),
                };
                values.insert(Operand::Temp(result), value);
            }
            Quad::Binary {
                op,
                lhs,
                rhs,
                result,
            } => {
                use BinaryOp::*;
                let (a, b) = (read(lhs), read(rhs));
                let value = match op {
                    Add => a + b,
                    Sub => a - b,
                    Mul => a * b,
                    Div => a / b,
                    Rem => a % b,
                    Eq => i64::from(a == b),
                    Ne => i64::from(a != b),
                    Lt => i64::from(a < b),
                    Le => i64::from(a <= b),
                    Gt => i64::from(a > b),
                    Ge => i64::from(a >= b),
                    And | Or => panic!("logical operands must short-circuit"),
                };
                values.insert(Operand::Temp(result), value);
            }
            Quad::Arg(value) => pending.push(read(value)),
            Quad::Call {
                callee,
                argc,
                result,
            } => {
                let Operand::Name(name) = callee else {
                    panic!("expected named function")
                };
                let args = pending.split_off(pending.len() - argc);
                let value = execute(source, functions, name, args, depth + 1);
                if let Some(id) = result {
                    values.insert(Operand::Temp(id), value);
                }
            }
            Quad::Return(value) => {
                assert!(pending.is_empty());
                return value.map(read).unwrap_or(0);
            }
        }
    }
    panic!("loop did not terminate")
}

#[test]
fn recursive_factorial() {
    assert_eq!(run(include_str!("../examples/factorial.mc")), 120);
}

#[test]
fn nested_branches_and_loop() {
    assert_eq!(run(include_str!("../examples/control_flow.mc")), 1);
    assert_eq!(
        run("int main() {
        int n = 3, sum = 0;
        while (n) {
            int j = 0;
            while (j < n) { sum = sum + 1; j = j + 1; }
            n = n - 1;
        }
        while (0) { sum = 100; }
        return sum;
    }"),
        6
    );
}

#[test]
fn short_circuit_skips_side_effects_and_division() {
    assert_eq!(
        run("int main() {
        int x = 0;
        int a = 0 && (x = 10), b = 2 || (x = 20);
        if (x != 0 && 10 / x > 1) { return 99; }
        if (!(x == 0 || (x = 30))) { return 98; }
        return x + a + b;
    }"),
        1
    );
}

#[test]
fn mixed_logic_normalizes_values_and_takes_required_paths() {
    assert_eq!(
        run("int main() {
        int x = 0;
        int y = (0 || (x = 3)) && -4;
        if (!((x < 0 || x == 3) && y)) { return 0; }
        if (x > 0 || (x = 8)) { x = x + 1; }
        return 100 * y + 10 * x + !0;
    }"),
        141
    );
}

#[test]
fn nested_calls_and_assignments_preserve_left_to_right_values() {
    assert_eq!(
        run("
        void noop() {}
        int pair(int a, int b) { return 10 * a + b; }
        int main() {
            noop();
            int x, y;
            x = y = 2;
            int z = x + (x = 3);
            return pair(x, pair(y, x = 4)) + z;
        }
    "),
        59
    );
}
