//! Port of `src/Twig/TokenParser/SetcontentTokenParser.php` and
//! `src/Twig/Node/SetcontentNode.php`:
//! `{% setcontent name = 'entries' where {...} limit 5 order '-title' %}`.

use twig::compiler::Compiler;
use twig::node::expression::{array, constant};
use twig::node::statement::extension_output_node;
use twig::parser::Parser;
use twig::token::{Token, TokenType};
use twig::token_parser::{TokenParser, line_of};
use twig::{Error, Node};

use crate::EXTENSION;

/// The class of the node.
pub const NODE: &str = "Bolt\\Twig\\Node\\SetcontentNode";

/// The directives with a value, by their words in the tag, in the order in
/// which one round looks for them.
const WITH_VALUE: [(&[&[u8]], &str); 3] = [
    (&[b"limit"], "limit"),
    (&[b"order", b"orderby"], "order"),
    (&[b"page"], "page"),
];

/// The directives without a value.
const SWITCHES: [&str; 6] = [
    "printquery",
    "returnsingle",
    "returnmultiple",
    "latest",
    "earliest",
    "random",
];

/// The number of rounds, so that a wrong word cannot stop the parser.
const ROUNDS: usize = 10;

/// `SetcontentTokenParser`.
pub struct SetcontentTokenParser;

impl TokenParser for SetcontentTokenParser {
    fn parse(&self, parser: &mut Parser<'_>, token: &Token) -> Result<Node, Error> {
        let line = line_of(token);
        let name = parser.stream_mut().expect(TokenType::Name)?.value_bytes();
        parser
            .stream_mut()
            .expect_value(TokenType::Operator, b"=")?;
        let content_type = parser.parse_expression(0)?;
        let arguments = array(Vec::new(), line);
        let mut conditions = None;
        for _ in 0..ROUNDS {
            if next_if(parser, b"where")? {
                conditions = Some(parser.parse_expression(0)?);
            }
            for (words, directive) in WITH_VALUE {
                if parser.stream().test_values(TokenType::Name, words) {
                    parser.stream_mut().next()?;
                    let value = parser.parse_expression(0)?;
                    arguments.add_element(value, Some(constant(directive, line)));
                }
            }
            for directive in SWITCHES {
                if next_if(parser, directive.as_bytes())? {
                    arguments.add_element(constant(true, line), Some(constant(directive, line)));
                }
            }
            if parser.stream().test(TokenType::BlockEnd) {
                break;
            }
        }
        parser.stream_mut().expect(TokenType::BlockEnd)?;

        let mut nodes = vec![("contentType", content_type), ("arguments", arguments)];
        if let Some(conditions) = conditions {
            nodes.push(("wherearguments", conditions));
        }
        let attributes = vec![("name", name.into())];
        Ok(extension_output_node(
            EXTENSION, NODE, nodes, attributes, line,
        ))
    }

    fn tag(&self) -> &'static str {
        "setcontent"
    }
}

fn next_if(parser: &mut Parser<'_>, word: &[u8]) -> Result<bool, Error> {
    let found = parser.stream_mut().next_if_value(TokenType::Name, word)?;
    Ok(found.is_some())
}

/// `SetcontentNode::compile()`: `$context[$name] = getContentForTwig(...)`.
/// The query can print itself (`printquery`), so the call gets the output.
pub fn compile(compiler: &mut Compiler<'_>, node: &Node) -> Result<(), Error> {
    compiler.add_debug_info(node);
    let content_type = compiler.expr(&node.get_node("contentType")?)?;
    let arguments = compiler.expr(&node.get_node("arguments")?)?;
    let conditions = if node.has_node("wherearguments") {
        compiler.expr(&node.get_node("wherearguments")?)?
    } else {
        "rt::Value::Null".to_owned()
    };
    let name = node.attr_bytes("name").unwrap_or_default();
    let name = String::from_utf8_lossy(&name);
    compiler.write_line(&format!(
        "{{ let __content = ::bolt::twig::setcontent(env, &{content_type}, &{arguments}, \
         &{conditions}, out)?; context.insert({name:?}, __content); }}"
    ));
    Ok(())
}
