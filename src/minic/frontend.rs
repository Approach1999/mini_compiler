use crate::{
    interner::StringInterner,
    minic::{
        ast::Ast,
        lexer::{MiniCLexer, MiniCLexerBuildError, MiniCLexerError},
        parser::{LexerAdapter, ParseError, ParseResult, Parser},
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
        let runner = self.lexer.runner(source);
        let mut adapter = LexerAdapter::new(runner);

        let parser = Parser::new(source, &mut adapter, interner);

        let ParseResult {
            ast,
            errors: parse_errors,
        } = parser.parse();

        let lexical_errors = adapter.into_errors();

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
