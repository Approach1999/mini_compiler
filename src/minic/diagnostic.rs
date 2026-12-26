//! 将已有的前端错误与源文件对应起来，不改变错误收集顺序或恢复策略。
use crate::{
    lexer::{LexerError, token::TokenKind},
    minic::{
        frontend::FrontendError,
        lexer::MiniCLexerError,
        parser::{Expected, ParseErrorKind},
    },
};
use std::fmt::Write;

pub struct DiagnosticRenderer<'a> {
    filename: &'a str,
    source: &'a str,
    line_starts: Vec<usize>,
}

impl<'a> DiagnosticRenderer<'a> {
    pub fn new(filename: &'a str, source: &'a str) -> Self {
        let mut line_starts = vec![0];
        line_starts.extend(source.match_indices('\n').map(|(i, _)| i + 1));
        Self {
            filename,
            source,
            line_starts,
        }
    }

    /// 行列号从 1 开始，列按 Unicode 字符计数。跨行错误只标出起始行。
    pub fn render(&self, error: &FrontendError) -> String {
        let span = error.span();
        let line = self
            .line_starts
            .partition_point(|&offset| offset <= span.start);
        let start = self.line_starts[line - 1];
        let end = self
            .line_starts
            .get(line)
            .copied()
            .unwrap_or(self.source.len());
        let text = self.source[start..end].trim_end_matches(['\r', '\n']);
        let left = (span.start - start).min(text.len());
        let right = (span.end - start).min(text.len());
        let column = text[..left].chars().count() + 1;

        // 分开计算源码列号和终端中的显示宽度。插入点和 EOF 至少显示一个 ^。
        let mut shown = String::new();
        let padding = append_text(&mut shown, &text[..left], 0);
        let finish = append_text(&mut shown, &text[left..right], padding);
        append_text(&mut shown, &text[right..], finish);
        let marker = "^".repeat((finish - padding).max(1));
        let gutter = " ".repeat(line.to_string().len());
        let message = self.message(error);
        format!(
            "error: {message}\n{gutter} --> {}:{line}:{column}\n{gutter} |\n{line} | {shown}\n{gutter} | {}{marker}",
            self.filename,
            " ".repeat(padding)
        )
    }

    pub fn render_all(&self, errors: &[FrontendError]) -> String {
        if errors.is_empty() {
            return String::new();
        }
        let mut ordered: Vec<_> = errors.iter().collect();
        ordered.sort_by_key(|e| e.span().start);
        let mut out = String::new();
        for error in ordered {
            writeln!(out, "{}\n", self.render(error)).unwrap();
        }
        let count = errors.len();
        let noun = if count == 1 { "error" } else { "errors" };
        write!(out, "{count} {noun} generated.").unwrap();
        out
    }

    fn message(&self, error: &FrontendError) -> String {
        let span = error.span();
        let lexeme = &self.source[span.start..span.end];
        match error {
            FrontendError::Lexical(error) => match error {
                MiniCLexerError::Lexical(LexerError::UnexpectedChar { ch, .. }) => {
                    format!("unexpected character {ch:?}")
                }
                MiniCLexerError::InvalidNumber { .. } => format!("invalid number '{lexeme}'"),
                MiniCLexerError::UnterminatedBlockComment { .. } => {
                    "unterminated block comment".into()
                }
            },
            FrontendError::Syntax(error) => {
                let unexpected = |expected: &str, found: Option<TokenKind>| {
                    let found = match found {
                        None => "end of file".into(),
                        Some(kind) if lexeme.is_empty() => token_name(kind).into(),
                        Some(_) => format!("'{lexeme}'"),
                    };
                    format!("expected {expected}, found {found}")
                };
                match error.kind {
                    ParseErrorKind::MissingToken { expected } => {
                        format!("missing {}", token_name(expected))
                    }
                    ParseErrorKind::UnexpectedToken { expected, found } => {
                        let expected = match expected {
                            Expected::Expression => "expression",
                            Expected::Statement => "statement",
                            Expected::Type => "type",
                            Expected::Token(kind) => token_name(kind),
                        };
                        unexpected(expected, found)
                    }
                    ParseErrorKind::UnexpectedOneOf {
                        ref expected,
                        found,
                    } => {
                        let names = expected
                            .iter()
                            .map(|t| t.map_or("end of file", token_name))
                            .collect::<Vec<_>>()
                            .join(", ");
                        unexpected(&format!("one of {names}"), found)
                    }
                }
            }
        }
    }
}

// 按四列制表位展开 Tab，常用中日韩宽字符占两列。
fn append_text(out: &mut String, text: &str, mut width: usize) -> usize {
    for ch in text.chars() {
        if ch == '\t' {
            let spaces = 4 - width % 4;
            out.push_str(&" ".repeat(spaces));
            width += spaces;
        } else if ch.is_control() {
            let escaped = ch.escape_debug().to_string();
            out.push_str(&escaped);
            width += escaped.len();
        } else {
            out.push(ch);
            width += match ch as u32 {
                0x0300..=0x036f | 0xfe00..=0xfe0f => 0,
                0x2e80..=0xa4cf
                | 0xac00..=0xd7a3
                | 0xf900..=0xfaff
                | 0xff01..=0xff60
                | 0x1f300..=0x1faff
                | 0x20000..=0x3fffd => 2,
                _ => 1,
            };
        }
    }
    width
}

fn token_name(kind: TokenKind) -> &'static str {
    use TokenKind::*;
    match kind {
        KeywordInt => "'int'",
        KeywordVoid => "'void'",
        KeywordIf => "'if'",
        KeywordElse => "'else'",
        KeywordWhile => "'while'",
        KeywordReturn => "'return'",
        Identifier => "identifier",
        Integer => "integer",
        Float => "float",
        InvalidNumber => "invalid number",
        Plus => "'+'",
        Minus => "'-'",
        Star => "'*'",
        Slash => "'/'",
        Percent => "'%'",
        Equal => "'=='",
        NotEqual => "'!='",
        Less => "'<'",
        LessEqual => "'<='",
        Greater => "'>'",
        GreaterEqual => "'>='",
        And => "'&&'",
        Or => "'||'",
        Not => "'!'",
        Assign => "'='",
        LeftBrace => "'{'",
        RightBrace => "'}'",
        LeftParen => "'('",
        RightParen => "')'",
        LeftBracket => "'['",
        RightBracket => "']'",
        Semicolon => "';'",
        Comma => "','",
        Whitespace => "whitespace",
        LineCommentStart => "'//'",
        BlockCommentStart => "'/*'",
        Error => "invalid token",
    }
}
