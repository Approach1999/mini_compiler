use std::iter::Peekable;
use std::path::Component::ParentDir;
use std::str::Chars;

use super::ast::Regex;

struct Parser<'a> {
    input: Peekable<Chars<'a>>,
    position: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseErrorKind {
    UnexpectedEnd,
    UnexpectedChar(char),
    ExpectedClosingParen,
    IncompleteEscape,
    InvalidCharRange(char, char),
    EmptyCharClass,
    ExpectedClosingBracket,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub kind: ParseErrorKind,
    pub position: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input: input.chars().peekable(),
            position: 0,
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.input.peek().copied()
    }

    fn advance(&mut self) -> Option<char> {
        let symbol = self.input.next()?;
        self.position += 1;
        Some(symbol)
    }

    fn position(&self) -> usize {
        self.position
    }

    fn error(&self, kind: ParseErrorKind) -> ParseError {
        ParseError {
            kind,
            position: self.position(),
        }
    }

    /// 解析转义字符，当前字符必须是'\\'(反斜杠)
    fn parse_escape(&mut self) -> Result<char, ParseError> {
        // 消费反斜杠
        self.advance();

        match self.advance() {
            Some('n') => Ok('\n'),
            Some('t') => Ok('\t'),
            Some('r') => Ok('\r'),
            Some('0') => Ok('\0'),
            Some(c) => Ok(c),
            None => Err(self.error(ParseErrorKind::IncompleteEscape)),
        }
    }

    fn parse_class_char(&mut self) -> Result<char, ParseError> {
        match self.peek() {
            Some('\\') => {
                // 解析转义字符
                self.parse_escape()
            }

            Some(c @ (']' | '-')) => {
                // 非法的 class_char
                Err(self.error(ParseErrorKind::UnexpectedChar(c)))
            }

            Some(c) => {
                // 消费并返回普通字符
                self.advance();
                Ok(c)
            }

            None => {
                // 输入意外结束
                Err(self.error(ParseErrorKind::UnexpectedEnd))
            }
        }
    }

    fn parse_class_item(&mut self) -> Result<(char, char), ParseError> {
        let begin = self.parse_class_char()?;

        if self.peek() == Some('-') {
            // 消费 '-'
            self.advance();
            // 解析区间终点
            let end = self.parse_class_char()?;
            // 检查区间是否合法
            if begin > end {
                return Err(self.error(ParseErrorKind::InvalidCharRange(begin, end)));
            }

            Ok((begin, end))
        } else {
            Ok((begin, begin))
        }
    }

    fn parse_char_class(&mut self) -> Result<Regex, ParseError> {
        // 消费 '['
        self.advance();

        let mut ranges = Vec::new();

        loop {
            match self.peek() {
                Some(']') => {
                    // 检查 ranges 是否为空
                    if ranges.is_empty() {
                        return Err(self.error(ParseErrorKind::EmptyCharClass));
                    }
                    // 消费 ']'
                    self.advance();
                    // 结束循环
                    break;
                }

                None => {
                    // 缺少右方括号
                    return Err(self.error(ParseErrorKind::ExpectedClosingBracket));
                }

                _ => {
                    // 解析并收集一个区间
                    let range = self.parse_class_item()?;
                    ranges.push(range);
                }
            }
        }

        Ok(Regex::CharClass(ranges))
    }

    fn parse_atom(&mut self) -> Result<Regex, ParseError> {
        match self.peek() {
            Some('(') => {
                // 消费左括号
                self.advance();

                // 递归解析括号内部的表达式
                let inner = self.parse_union()?;

                // 检查并消费右括号
                if self.peek() != Some(')') {
                    return Err(self.error(ParseErrorKind::ExpectedClosingParen));
                }

                self.advance();

                Ok(inner)
            }
            Some('[') => self.parse_char_class(),

            Some('\\') => Ok(Regex::Literal(self.parse_escape()?)),

            Some(c @ ('|' | ')' | '*' | '+' | '?' | ']')) => {
                Err(self.error(ParseErrorKind::UnexpectedChar(c)))
            }

            Some(c) => {
                self.advance();
                Ok(Regex::Literal(c))
            }

            None => Err(self.error(ParseErrorKind::UnexpectedEnd)),
        }
    }

    fn parse_repeat(&mut self) -> Result<Regex, ParseError> {
        let mut regex = self.parse_atom()?;

        loop {
            match self.peek() {
                Some('*') => {
                    self.advance();
                    regex = Regex::Star(Box::new(regex));
                }

                Some('+') => {
                    self.advance();
                    regex = Regex::Plus(Box::new(regex));
                }

                Some('?') => {
                    self.advance();
                    // R? => ε | R
                    regex = Regex::Union(vec![Regex::Epsilon, regex])
                }

                _ => break,
            }
        }

        Ok(regex)
    }

    fn parse_concat(&mut self) -> Result<Regex, ParseError> {
        let mut children = Vec::new();

        loop {
            match self.peek() {
                None | Some('|' | ')') => break,

                _ => {
                    // 解析一个 repeat，并加入 children
                    let repeat = self.parse_repeat()?;
                    children.push(repeat);
                }
            }
        }

        match children.len() {
            0 => Ok(Regex::Epsilon),
            1 => Ok(children.remove(0)),
            _ => Ok(Regex::Concat(children)),
        }
    }

    fn parse_union(&mut self) -> Result<Regex, ParseError> {
        let mut children = Vec::new();

        // 1. 解析第一个 concat
        let first = self.parse_concat()?;
        children.push(first);

        while self.peek() == Some('|') {
            // 2. 消费 '|'
            self.advance();
            // 3. 解析下一个 concat
            let next = self.parse_concat()?;
            children.push(next);
        }

        // 4. 根据 children 的数量返回 AST
        match children.len() {
            1 => Ok(children.remove(0)),
            _ => Ok(Regex::Union(children)),
        }
    }

    fn parse(&mut self) -> Result<Regex, ParseError> {
        let regex = self.parse_union()?;

        match self.peek() {
            None => Ok(regex),
            Some(c) => Err(self.error(ParseErrorKind::UnexpectedChar(c))),
        }
    }
}

pub fn parse(input: &str) -> Result<Regex, ParseError> {
    let mut parser = Parser::new(input);
    parser.parse()
}

#[cfg(test)]
mod tests {
    use super::super::thompson::to_nfa;
    use super::*;
    use Regex::*;

    // ==========================================
    // Test helpers
    // ==========================================

    fn star(regex: Regex) -> Regex {
        Star(Box::new(regex))
    }

    fn assert_parse(input: &str, expected: Regex) {
        assert_eq!(
            parse(input).unwrap(),
            expected,
            "Incorrect AST for input: {input:?}"
        );
    }

    fn assert_error(input: &str, kind: ParseErrorKind, position: usize) {
        assert_eq!(
            parse(input).unwrap_err(),
            ParseError { kind, position },
            "Incorrect error for input: {input:?}"
        );
    }

    fn assert_language(input: &str, accepted: &[&str], rejected: &[&str]) {
        let regex = parse(input).unwrap();
        let nfa = to_nfa(&regex).unwrap();
        let dfa = nfa.to_dfa().unwrap();
        let minimal = dfa.minimize().unwrap();

        for (strings, expected) in [(accepted, true), (rejected, false)] {
            for &s in strings {
                assert_eq!(
                    nfa.recognize(s),
                    expected,
                    "NFA: regex={input:?}, string={s:?}"
                );

                assert_eq!(
                    dfa.recognize(s),
                    expected,
                    "DFA: regex={input:?}, string={s:?}"
                );

                assert_eq!(
                    minimal.recognize(s),
                    expected,
                    "Minimal DFA: regex={input:?}, string={s:?}"
                );
            }
        }
    }

    // ==========================================
    // Parser primitive operations
    // ==========================================

    #[test]
    fn test_peek_does_not_consume() {
        let mut parser = Parser::new("ab");

        assert_eq!(parser.position(), 0);

        assert_eq!(parser.peek(), Some('a'));
        assert_eq!(parser.peek(), Some('a'));

        assert_eq!(parser.position(), 0);
    }

    #[test]
    fn test_advance_updates_position() {
        let mut parser = Parser::new("ab");

        assert_eq!(parser.advance(), Some('a'));
        assert_eq!(parser.position(), 1);

        assert_eq!(parser.advance(), Some('b'));
        assert_eq!(parser.position(), 2);

        assert_eq!(parser.advance(), None);
        assert_eq!(parser.advance(), None);
        assert_eq!(parser.position(), 2);
    }

    #[test]
    fn test_unicode_position() {
        let mut parser = Parser::new("你好a");

        assert_eq!(parser.advance(), Some('你'));
        assert_eq!(parser.position(), 1);

        assert_eq!(parser.advance(), Some('好'));
        assert_eq!(parser.position(), 2);

        assert_eq!(parser.advance(), Some('a'));
        assert_eq!(parser.position(), 3);

        assert_eq!(parser.advance(), None);
        assert_eq!(parser.position(), 3);
    }

    // ==========================================
    // Basic AST construction
    // ==========================================

    #[test]
    fn test_parse_empty() {
        assert_parse("", Epsilon);
    }

    #[test]
    fn test_parse_literal() {
        assert_parse("a", Literal('a'));
        assert_parse("1", Literal('1'));
        assert_parse("你", Literal('你'));

        // Epsilon is an ordinary literal character
        // in the current parser grammar.
        assert_parse("ε", Literal('ε'));
    }

    #[test]
    fn test_parse_concat() {
        assert_parse(
            "abc",
            Concat(vec![Literal('a'), Literal('b'), Literal('c')]),
        );
    }

    #[test]
    fn test_parse_union() {
        assert_parse(
            "a|b|c",
            Union(vec![Literal('a'), Literal('b'), Literal('c')]),
        );
    }

    #[test]
    fn test_parse_star() {
        assert_parse("a*", star(Literal('a')));
    }

    #[test]
    fn test_parse_multiple_stars() {
        assert_parse("a***", star(star(star(Literal('a')))));
    }

    // ==========================================
    // Operator precedence
    // ==========================================

    #[test]
    fn test_star_precedence() {
        assert_parse("ab*", Concat(vec![Literal('a'), star(Literal('b'))]));
    }

    #[test]
    fn test_concat_precedence() {
        assert_parse(
            "a|bc",
            Union(vec![Literal('a'), Concat(vec![Literal('b'), Literal('c')])]),
        );
    }

    #[test]
    fn test_combined_precedence() {
        assert_parse(
            "a|bc*",
            Union(vec![
                Literal('a'),
                Concat(vec![Literal('b'), star(Literal('c'))]),
            ]),
        );
    }

    // ==========================================
    // Parentheses
    // ==========================================

    #[test]
    fn test_parentheses_override_precedence() {
        assert_parse(
            "(a|b)c",
            Concat(vec![Union(vec![Literal('a'), Literal('b')]), Literal('c')]),
        );
    }

    #[test]
    fn test_star_of_group() {
        assert_parse("(ab)*", star(Concat(vec![Literal('a'), Literal('b')])));
    }

    #[test]
    fn test_redundant_parentheses() {
        assert_parse("(((a)))", Literal('a'));
    }

    #[test]
    fn test_empty_parentheses() {
        assert_parse("()", Epsilon);
        assert_parse("(())", Epsilon);

        assert_parse("()*", star(Epsilon));
    }

    #[test]
    fn test_nested_parentheses() {
        assert_parse(
            "a(b|c)*d",
            Concat(vec![
                Literal('a'),
                star(Union(vec![Literal('b'), Literal('c')])),
                Literal('d'),
            ]),
        );
    }

    // ==========================================
    // Empty alternatives
    // ==========================================

    #[test]
    fn test_empty_alternatives() {
        assert_parse("|a", Union(vec![Epsilon, Literal('a')]));

        assert_parse("a|", Union(vec![Literal('a'), Epsilon]));

        assert_parse("a||b", Union(vec![Literal('a'), Epsilon, Literal('b')]));

        assert_parse("|", Union(vec![Epsilon, Epsilon]));

        assert_parse("||", Union(vec![Epsilon, Epsilon, Epsilon]));
    }

    // ==========================================
    // Escape sequences
    // ==========================================

    #[test]
    fn test_escaped_metacharacters() {
        for (input, expected) in [
            (r"\*", '*'),
            (r"\|", '|'),
            (r"\(", '('),
            (r"\)", ')'),
            (r"\\", '\\'),
        ] {
            assert_parse(input, Literal(expected));
        }
    }

    #[test]
    fn test_escaped_characters_in_concat() {
        assert_parse(
            r"a\|b",
            Concat(vec![Literal('a'), Literal('|'), Literal('b')]),
        );
    }

    #[test]
    fn test_escaped_star_with_repetition() {
        assert_parse(r"\**", star(Literal('*')));
    }

    #[test]
    fn test_escape_ordinary_character() {
        // Our grammar treats any escaped character
        // as a literal, without special escape semantics.
        assert_parse(r"\a", Literal('a'));
        assert_parse(r"\n", Literal('\n'));
    }

    // ==========================================
    // Syntax errors and error positions
    // ==========================================

    #[test]
    fn test_missing_closing_parenthesis() {
        assert_error("(abc", ParseErrorKind::ExpectedClosingParen, 4);

        assert_error("(", ParseErrorKind::ExpectedClosingParen, 1);
    }

    #[test]
    fn test_unexpected_closing_parenthesis() {
        assert_error("abc)", ParseErrorKind::UnexpectedChar(')'), 3);

        assert_error(")", ParseErrorKind::UnexpectedChar(')'), 0);
    }

    #[test]
    fn test_unexpected_star() {
        assert_error("*a", ParseErrorKind::UnexpectedChar('*'), 0);

        assert_error("a|*b", ParseErrorKind::UnexpectedChar('*'), 2);
    }

    #[test]
    fn test_incomplete_escape() {
        assert_error("\\", ParseErrorKind::IncompleteEscape, 1);

        assert_error("abc\\", ParseErrorKind::IncompleteEscape, 4);
    }

    #[test]
    fn test_nested_error_propagation() {
        // The inner error must not be overwritten
        // by ExpectedClosingParen.
        assert_error("(a|*b)", ParseErrorKind::UnexpectedChar('*'), 3);

        assert_error("(abc\\", ParseErrorKind::IncompleteEscape, 5);
    }

    #[test]
    fn test_unicode_error_position() {
        // Positions count Unicode scalar values, not bytes.
        assert_error("你好)", ParseErrorKind::UnexpectedChar(')'), 2);

        assert_error("(你好", ParseErrorKind::ExpectedClosingParen, 3);
    }

    #[test]
    fn test_unexpected_end_in_atom() {
        let mut parser = Parser::new("");

        assert_eq!(
            parser.parse_atom().unwrap_err(),
            ParseError {
                kind: ParseErrorKind::UnexpectedEnd,
                position: 0,
            },
        );
    }

    // ==========================================
    // End-to-end compilation tests
    // ==========================================

    #[test]
    fn test_pipeline_basic_regex() {
        assert_language(
            "a|bc*",
            &["a", "b", "bc", "bcc", "bccc"],
            &["", "c", "ab", "ac", "ba", "bb"],
        );
    }

    #[test]
    fn test_pipeline_nested_regex() {
        assert_language(
            "a(b|c)*d",
            &["ad", "abd", "acd", "abbccd", "acbd"],
            &["", "a", "d", "abc", "add", "abcdx"],
        );
    }

    #[test]
    fn test_pipeline_empty_regex() {
        assert_language("", &[""], &["a", "ab"]);
        assert_language("()", &[""], &["a", "ab"]);

        assert_language("a|", &["", "a"], &["aa", "b"]);

        assert_language("(|a)*", &["", "a", "aa", "aaaa"], &["b", "ab"]);
    }

    #[test]
    fn test_pipeline_escaped_regex() {
        assert_language(r"a\|b", &["a|b"], &["", "a", "b", "ab"]);

        assert_language(r"\**", &["", "*", "**", "***"], &["a", "*a", "a*"]);
    }

    #[test]
    fn test_pipeline_unicode_regex() {
        assert_language(
            "你(好|呀)*",
            &["你", "你好", "你呀", "你好呀好"],
            &["", "好", "呀", "你好你"],
        );
    }

    #[test]
    fn test_pipeline_exhaustive() {
        let regex = parse("(a|b)*abb").unwrap();
        let nfa = to_nfa(&regex).unwrap();
        let dfa = nfa.to_dfa().unwrap();
        let minimal = dfa.minimize().unwrap();

        // Enumerate all binary strings of length 0..=10.
        for len in 0..=10 {
            for bits in 0..(1usize << len) {
                let input: String = (0..len)
                    .map(|i| if bits & (1usize << i) == 0 { 'a' } else { 'b' })
                    .collect();

                let expected = input.ends_with("abb");

                assert_eq!(nfa.recognize(&input), expected, "NFA mismatch: {input:?}");

                assert_eq!(dfa.recognize(&input), expected, "DFA mismatch: {input:?}");

                assert_eq!(
                    minimal.recognize(&input),
                    expected,
                    "Minimal DFA mismatch: {input:?}"
                );
            }
        }
    }

    #[test]
    fn test_parse_plus() {
        assert_parse("a+", Plus(Box::new(Literal('a'))));

        assert_parse(
            "(ab)+",
            Plus(Box::new(Concat(vec![Literal('a'), Literal('b')]))),
        );

        assert_parse("a++", Plus(Box::new(Plus(Box::new(Literal('a'))))));
    }

    #[test]
    fn test_parse_optional() {
        assert_parse("a?", Union(vec![Epsilon, Literal('a')]));

        assert_parse("a+?", Union(vec![Epsilon, Plus(Box::new(Literal('a')))]));
    }

    #[test]
    fn test_parse_char_class() {
        assert_parse("[abc]", CharClass(vec![('a', 'a'), ('b', 'b'), ('c', 'c')]));

        assert_parse(
            "[a-zA-Z0-9_]",
            CharClass(vec![('a', 'z'), ('A', 'Z'), ('0', '9'), ('_', '_')]),
        );

        assert_parse("[a-a]", CharClass(vec![('a', 'a')]));
    }

    #[test]
    fn test_class_metacharacters() {
        assert_parse(
            "[*+?|()]",
            CharClass(vec![
                ('*', '*'),
                ('+', '+'),
                ('?', '?'),
                ('|', '|'),
                ('(', '('),
                (')', ')'),
            ]),
        );
    }

    #[test]
    fn test_class_escape() {
        assert_parse(
            r"[a\-z]",
            CharClass(vec![('a', 'a'), ('-', '-'), ('z', 'z')]),
        );

        assert_parse(
            r"[\-\]\\]",
            CharClass(vec![('-', '-'), (']', ']'), ('\\', '\\')]),
        );

        assert_parse(r"[\t-\r]", CharClass(vec![('\t', '\r')]));
    }

    #[test]
    fn test_special_escape_sequences() {
        for (input, expected) in [
            (r"\n", '\n'),
            (r"\t", '\t'),
            (r"\r", '\r'),
            (r"\0", '\0'),
            (r"\+", '+'),
            (r"\?", '?'),
            (r"\[", '['),
            (r"\]", ']'),
        ] {
            assert_parse(input, Literal(expected));
        }
    }

    #[test]
    fn test_extended_syntax_errors() {
        assert_error("+a", ParseErrorKind::UnexpectedChar('+'), 0);

        assert_error("?a", ParseErrorKind::UnexpectedChar('?'), 0);

        assert_error("]", ParseErrorKind::UnexpectedChar(']'), 0);

        assert_error("[]", ParseErrorKind::EmptyCharClass, 1);

        assert_error("[abc", ParseErrorKind::ExpectedClosingBracket, 4);

        assert_error("[z-a]", ParseErrorKind::InvalidCharRange('z', 'a'), 4);

        assert_error("[a-]", ParseErrorKind::UnexpectedChar(']'), 3);

        assert_error("[-a]", ParseErrorKind::UnexpectedChar('-'), 1);

        assert_error("[a-", ParseErrorKind::UnexpectedEnd, 3);
    }

    #[test]
    fn test_pipeline_plus_optional() {
        assert_language("a+", &["a", "aa", "aaa"], &["", "b", "ab"]);

        assert_language("(ab)+", &["ab", "abab", "ababab"], &["", "a", "aba", "abb"]);

        assert_language("ab?c", &["ac", "abc"], &["", "ab", "abbc"]);

        // Positive closure of a nullable expression
        assert_language("(a?)+", &["", "a", "aa", "aaa"], &["b", "ab"]);

        assert_language("()+", &[""], &["a"]);
    }

    #[test]
    fn test_pipeline_char_class() {
        // Verify inclusive range endpoints.
        assert_language("[a-c]", &["a", "b", "c"], &["", "d", "ab"]);

        // Verify singleton ranges.
        assert_language("[_]", &["_"], &["", "__", "a"]);

        // Verify overlapping and duplicate ranges.
        assert_language("[a-cb-da]", &["a", "b", "c", "d"], &["", "e", "ab"]);

        // Verify Unicode ranges.
        assert_language("[甲-申]", &["甲", "申"], &["", "a", "甲申"]);
    }

    #[test]
    fn test_pipeline_lexer_patterns() {
        // Identifier
        assert_language(
            "[a-zA-Z_][a-zA-Z0-9_]*",
            &["a", "count", "_", "_x", "x123", "StateId"],
            &["", "123", "1abc", "a-b", "a b"],
        );

        // Integer
        assert_language("[0-9]+", &["0", "123", "99999"], &["", "-1", "1.5", "12a"]);

        // Decimal number
        assert_language(
            r"[0-9]+\.[0-9]+",
            &["0.0", "1.23", "999.99"],
            &["", "123", ".5", "1.", "1.2.3"],
        );

        // Whitespace
        assert_language(
            r"[ \t\n\r]+",
            &[" ", "\t", "\n", "\r\n", " \t\n"],
            &["", "a", " a", "a "],
        );
    }
}
