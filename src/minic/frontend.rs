use crate::{
    interner::StringInterner,
    minic::{
        ast::Ast,
        lexer::{MiniCLexer, MiniCLexerBuildError, MiniCLexerError},
        parser::{LexerAdapter, ParseError, ParseResult, Parser, slr},
    },
    source::Span,
};
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrontendError {
    Lexical(MiniCLexerError),
    Syntax(ParseError),
}

pub struct FrontendResult {
    pub ast: Ast,
    pub errors: Vec<FrontendError>,
}

pub struct Frontend {
    lexer: MiniCLexer,
}

impl Frontend {
    pub fn new() -> Result<Self, MiniCLexerBuildError> {
        // 1. 构造 MiniCLexer
        // 2. 返回 Frontend
        let lexer = MiniCLexer::new()?;
        Ok(Self { lexer })
    }

    pub fn parse(&self, source: &str, interner: &mut StringInterner) -> FrontendResult {
        let mut adapter = LexerAdapter::new(self.lexer.runner(source));
        let parsed = Parser::new(source, &mut adapter, interner).parse();
        FrontendResult::from_parse(parsed, adapter.into_errors())
    }

    /// 用 SLR(1) 解析完整程序。局部修复失败时，在语句或函数边界恢复。
    pub fn parse_slr(&self, source: &str, interner: &mut StringInterner) -> FrontendResult {
        let mut adapter = LexerAdapter::new(self.lexer.runner(source));
        let parsed = slr::parse(source, &mut adapter, interner);
        FrontendResult::from_parse(parsed, adapter.into_errors())
    }
}

impl FrontendResult {
    fn from_parse(parsed: ParseResult, lexical_errors: Vec<MiniCLexerError>) -> Self {
        let ParseResult {
            ast,
            errors: parse_errors,
        } = parsed;
        let errors = lexical_errors
            .into_iter()
            .map(FrontendError::from)
            .chain(parse_errors.into_iter().map(FrontendError::from))
            .collect();

        FrontendResult { ast, errors }
    }
}

impl FrontendError {
    pub fn span(&self) -> Span {
        match self {
            Self::Lexical(error) => error.span(),
            Self::Syntax(error) => error.span,
        }
    }
}

impl From<MiniCLexerError> for FrontendError {
    fn from(error: MiniCLexerError) -> Self {
        Self::Lexical(error)
    }
}

impl From<ParseError> for FrontendError {
    fn from(error: ParseError) -> Self {
        Self::Syntax(error)
    }
}
