use crate::{
    lexer::token::{Token, TokenKind},
    minic::{
        ast::{Function, FunctionId, Parameter},
        parser::{Parser, error::ParseError, sets::PARAMETER_LIST_RECOVERY},
    },
    source::Span,
};

impl<'src, 'ctx, I> Parser<'src, 'ctx, I>
where
    I: Iterator<Item = Token>,
{
    fn parse_parameter(&mut self) -> Result<Parameter, ParseError> {
        // 1. 解析类型
        let ty = self.parse_type()?;
        // 2. 解析标识符
        let ident = self.parse_identifier()?;
        // 3. 构造完整 Span
        let span = Span {
            start: ty.span.start,
            end: ident.span.end,
        };
        // 4. 返回 Parameter
        Ok(Parameter { ty, ident, span })
    }

    fn parse_parameter_list(&mut self) -> Result<Vec<Parameter>, ParseError> {
        if self.check(TokenKind::RightParen) || self.at_set(PARAMETER_LIST_RECOVERY) {
            Ok(Vec::new())
        } else {
            self.parse_comma_list(Self::parse_parameter)
        }
    }

    pub(super) fn parse_function(&mut self) -> Result<FunctionId, ParseError> {
        let return_type = self.parse_type()?;
        let ident = self.parse_identifier()?;

        self.expect(TokenKind::LeftParen)?;

        let params = self.parse_parameter_list()?;

        self.expect_or_insert(TokenKind::RightParen, PARAMETER_LIST_RECOVERY)?;

        let body = self.parse_block()?;

        let span = Span {
            start: return_type.span.start,
            end: self.ast.block(body).span.end,
        };

        let function = Function {
            return_type,
            ident,
            params,
            body,
            span,
        };

        Ok(self.ast.alloc_function(function))
    }
}
