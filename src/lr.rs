//! LR(0) 项目集、LR(0)/SLR(1) 分析表和通用移进归约驱动。
//! 输入原始文法，拓广产生式 S′ → S 由构造器添加。
//!
//! ```
//! use mini_compiler::grammar::{Grammar, Production, Symbol::{Terminal as T, Nonterminal as N}};
//! use mini_compiler::lr::Lr0Automaton;
//!
//! let grammar = Grammar::new("S", [Production::new("S", [T('a')])]).unwrap();
//! let lr = Lr0Automaton::new(&grammar).unwrap();
//! let start = lr.start();
//! let reduced = lr.transition(start, &T('a')).unwrap();
//! assert_eq!(lr.reductions(reduced).count(), 1);
//! let accept = lr.transition(start, &N("S")).unwrap();
//! assert!(lr.is_accepting(accept));
//! assert_eq!(lr.reductions(accept).count(), 0);
//!
//! use mini_compiler::lr::{Action, Lookahead, ParseTable, TableStrategy};
//! let table = ParseTable::new(&lr, TableStrategy::Slr1);
//! assert!(table.conflicts().is_empty());
//! assert_eq!(table.action(start, &Lookahead::Terminal('a')), Ok(Some(&Action::Shift(reduced))));
//! assert_eq!(table.go_to(start, &"S"), Some(accept));
//! assert_eq!(table.action(accept, &Lookahead::Eof), Ok(Some(&Action::Accept)));
//!
//! let parser = mini_compiler::lr::LrParser::new(&table).unwrap();
//! assert!(parser.parse(['a']).is_ok());
//! assert!(parser.parse(['a', 'a']).is_err());
//!
//! // 只在补入 'a' 后能接受 EOF 时执行修复。诊断由策略记录。
//! use mini_compiler::lr::{ProbeResult, Recovery, RecoveryContext};
//! let mut missing = Vec::new();
//! let mut recover = |ctx: &RecoveryContext<'_, char, &str>| {
//!     let mut probe = ctx.probe();
//!     if ctx.lookahead == &Lookahead::Eof
//!         && probe.step(&Lookahead::Terminal('a')) == ProbeResult::Shifted
//!         && probe.step(ctx.lookahead) == ProbeResult::Accepted
//!     {
//!         missing.push(ctx.position);
//!         Recovery::Insert('a', ())
//!     } else {
//!         Recovery::Abort
//!     }
//! };
//! assert!(parser.parse_recovering([], &mut recover).is_ok());
//! assert_eq!(missing, [0]);
//! ```

mod automaton;
mod parser;
mod recovery;
mod table;

pub use automaton::{Lr0Automaton, Lr0BuildError, Lr0State};
pub use parser::{LrParseError, LrParser, Rhs, SemanticActions};
pub use recovery::{ErrorRecovery, ProbeResult, Recovery, RecoveryContext, StateProbe};
pub use table::{Action, Conflict, ConflictKind, Lookahead, ParseTable, TableStrategy};

use crate::grammar::{Grammar, ProductionId, Symbol};

/// 拓广项目独立表示，不占用用户的非终结符或产生式编号。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lr0Item<T, N> {
    /// S′ → · S
    Start,
    /// S′ → S ·
    Accept,
    /// A → α · β，dot 为 α 的符号数。空产生式的 dot 为 0 且项目已完成。
    Rule {
        production: ProductionId<T, N>,
        dot: usize,
    },
}

impl<T, N> Lr0Item<T, N> {
    pub fn is_complete(&self, grammar: &Grammar<T, N>) -> bool {
        match self {
            Self::Start => false,
            Self::Accept => true,
            Self::Rule { production, dot } => *dot == grammar.production(*production).rhs.len(),
        }
    }

    pub fn next_symbol(&self, grammar: &Grammar<T, N>) -> Option<Symbol<T, N>>
    where
        T: Clone,
        N: Clone,
    {
        match self {
            Self::Start => Some(Symbol::Nonterminal(grammar.start().clone())),
            Self::Accept => None,
            Self::Rule { production, dot } => {
                grammar.production(*production).rhs.get(*dot).cloned()
            }
        }
    }
}
