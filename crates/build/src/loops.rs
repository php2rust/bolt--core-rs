//! Port of `src/TokenParser` of `squirrelphp/twig-php-syntax`:
//! `{% foreach list as key => value %}`, `{% break 2 %}` and
//! `{% continue %}`.

use twig::compiler::Compiler;
use twig::node::expression::assign_context_variable;
use twig::node::statement::{extension_node, for_else, for_node};
use twig::parser::{EndTest, Parser};
use twig::token::{Token, TokenType};
use twig::token_parser::{TokenParser, line_of};
use twig::{Error, Node};

use crate::EXTENSION;

/// The class of the node of `{% break %}`.
pub const BREAK: &str = "Squirrel\\TwigPhpSyntax\\TokenParser\\BreakNode";
/// The class of the node of `{% continue %}`.
pub const CONTINUE: &str = "Squirrel\\TwigPhpSyntax\\TokenParser\\ContinueNode";

/// `ForeachTokenParser`.
pub struct ForeachTokenParser;

impl TokenParser for ForeachTokenParser {
    fn parse(&self, parser: &mut Parser<'_>, token: &Token) -> Result<Node, Error> {
        let line = line_of(token);
        let list = parser.parse_expression(0)?;
        parser.stream_mut().expect_value(TokenType::Name, b"as")?;
        let mut targets = vec![target(parser)?];
        while next_is_arrow(parser)? {
            targets.push(target(parser)?);
        }
        parser.stream_mut().expect(TokenType::BlockEnd)?;
        let is_fork = |token: &Token| token.test_names(&[b"else", b"endforeach"]);
        let body = parser.subparse(Some(EndTest::new("foreach", is_fork)), false)?;
        let otherwise = if parser.stream_mut().next()?.value_bytes() == b"else" {
            parser.stream_mut().expect(TokenType::BlockEnd)?;
            let is_end = |token: &Token| token.test_name(b"endforeach");
            let body = parser.subparse(Some(EndTest::new("foreach", is_end)), true)?;
            Some(for_else(body, line_of(parser.current_token())))
        } else {
            None
        };
        parser.stream_mut().expect(TokenType::BlockEnd)?;

        // PHP ignores all names after the second one.
        let mut targets = targets.into_iter();
        let (key, value) = match (targets.next(), targets.next()) {
            (Some(key), Some(value)) => (key, value),
            (Some(value), None) => (assign_context_variable(b"_key", line)?, value),
            _ => return Err(Error::logic("A loop has a variable.")),
        };
        Ok(for_node(key, value, list, body, otherwise, line))
    }

    fn tag(&self) -> &'static str {
        "foreach"
    }
}

/// The name of a variable of the loop.
fn target(parser: &mut Parser<'_>) -> Result<Node, Error> {
    let token = parser.current_token().clone();
    let name = token.value_bytes();
    let starts_a_name = name
        .first()
        .is_some_and(|&byte| byte.is_ascii_alphabetic() || byte == b'_' || !byte.is_ascii());
    if parser.stream().test(TokenType::Operator) && starts_a_name {
        // Here, operators such as `in` are names of variables.
        parser.stream_mut().next()?;
    } else {
        let message: &[u8] = b"Only variables can be assigned to";
        parser
            .stream_mut()
            .expect_with(TokenType::Name, None, Some(message))?;
    }
    assign_context_variable(&name, line_of(&token))
}

fn next_is_arrow(parser: &mut Parser<'_>) -> Result<bool, Error> {
    let stream = parser.stream_mut();
    let arrow = stream.next_if_value(TokenType::Operator, b"=>")?;
    Ok(arrow.is_some())
}

/// `BreakTokenParser`.
pub struct BreakTokenParser;

impl TokenParser for BreakTokenParser {
    fn parse(&self, parser: &mut Parser<'_>, token: &Token) -> Result<Node, Error> {
        leave(parser, token, "Break", BREAK)
    }

    fn tag(&self) -> &'static str {
        "break"
    }
}

/// `ContinueTokenParser`.
pub struct ContinueTokenParser;

impl TokenParser for ContinueTokenParser {
    fn parse(&self, parser: &mut Parser<'_>, token: &Token) -> Result<Node, Error> {
        leave(parser, token, "Continue", CONTINUE)
    }

    fn tag(&self) -> &'static str {
        "continue"
    }
}

/// `BreakOrContinueTokenParser::parse()`.
fn leave(parser: &mut Parser<'_>, token: &Token, tag: &str, class: &str) -> Result<Node, Error> {
    let stream = parser.stream_mut();
    let levels = stream.next_if(TokenType::Number)?.map_or(1, |number| {
        let number = String::from_utf8_lossy(&number.value_bytes()).into_owned();
        // `(int)` of a number with a fraction.
        let number = number.split('.').next().unwrap_or_default().parse();
        number.unwrap_or(i64::MAX)
    });
    let refuse = |parser: &Parser<'_>, message: String| {
        let stream = parser.stream();
        let line = line_of(stream.current());
        Error::syntax(message, line, Some(stream.source_context().clone()))
    };
    if levels > 1 && class == CONTINUE {
        let message = format!("{tag} tag cannot be used with a number higher than 1.");
        return Err(refuse(parser, message));
    }
    parser.stream_mut().expect(TokenType::BlockEnd)?;
    let around = loops_around(parser);
    if around < 1 {
        let message = format!("{tag} tag is only allowed in 'for' or 'foreach' loops.");
        return Err(refuse(parser, message));
    }
    if around < levels {
        let message = format!(
            "{tag} tag uses a loop number higher than the actual loops in this context - you are \
             using the number {levels} but in the given context the maximum number is {around}."
        );
        return Err(refuse(parser, message));
    }
    let attributes = vec![("levels", levels.into())];
    let line = line_of(token);
    Ok(extension_node(
        EXTENSION,
        class,
        Vec::new(),
        attributes,
        line,
    ))
}

/// How many more loops end than start after this place.
fn loops_around(parser: &Parser<'_>) -> i64 {
    let mut around = 0;
    for number in 1.. {
        let Ok(token) = parser.stream().look(number) else {
            break;
        };
        if token.test_value(TokenType::Name, b"for")
            || token.test_value(TokenType::Name, b"foreach")
        {
            around -= 1;
        } else if token.test_value(TokenType::Name, b"endfor")
            || token.test_value(TokenType::Name, b"endforeach")
        {
            around += 1;
        }
    }
    around
}

/// How many loops a node leaves.
pub fn levels(node: &Node) -> usize {
    let levels = node.attr("levels").and_then(|levels| levels.as_int());
    let levels = levels.and_then(|levels| usize::try_from(levels).ok());
    levels.unwrap_or_default()
}

/// `BreakNode::compile()` and `ContinueNode::compile()`.
pub fn compile(compiler: &mut Compiler<'_>, node: &Node, class: &str) -> Result<(), Error> {
    compiler.add_debug_info(node);
    let levels = levels(node);
    if class == CONTINUE {
        compiler.write_line("rt::loop_next(&mut context);");
        return compiler.continue_loop(levels);
    }
    compiler.break_loop(levels)
}
