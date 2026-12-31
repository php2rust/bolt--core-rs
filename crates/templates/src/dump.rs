//! Port of `src/Twig/TokenParser/DumpTokenParser.php`: `{% dump %}` that a
//! person forgot in a template gives nothing in production.

use twig::node::statement::text;
use twig::parser::Parser;
use twig::token::{Token, TokenType};
use twig::token_parser::{TokenParser, line_of};
use twig::{Error, Node};

/// `DumpTokenParser`.
pub struct DumpTokenParser;

impl TokenParser for DumpTokenParser {
    /// The original accepts only `{% dump %}` itself and commas. This one also
    /// accepts the values, which the documentation of Symfony permits.
    fn parse(&self, parser: &mut Parser<'_>, token: &Token) -> Result<Node, Error> {
        while !parser.stream().test(TokenType::BlockEnd) {
            parser.parse_expression(0)?;
            let stream = parser.stream_mut();
            if stream
                .next_if_value(TokenType::Punctuation, b",")?
                .is_none()
            {
                break;
            }
        }
        parser.stream_mut().expect(TokenType::BlockEnd)?;
        Ok(text(b"", line_of(token)))
    }

    fn tag(&self) -> &'static str {
        "dump"
    }
}
