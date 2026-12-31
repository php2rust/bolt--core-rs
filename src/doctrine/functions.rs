//! Port of `src/Doctrine/Functions/*.php` and `src/Doctrine/Query/Cast.php`:
//! the functions of DQL that Bolt adds.

use std::sync::Arc;

use php2rs_compatibility_tools::value::Thrown;
use php2rs_doctrine_orm::configuration::Configuration;
use php2rs_doctrine_orm::query::ast::Node;
use php2rs_doctrine_orm::query::ast::functions::FunctionNode;
use php2rs_doctrine_orm::query::sql_walker::dispatch;
use php2rs_doctrine_orm::query::{Parser, SqlWalker, TokenType};

use crate::doctrine::dialect::Dialect;
use crate::entity::Outcome;

/// Adds the functions to the configuration of the ORM.
pub fn register(configuration: &Configuration) {
    for name in [
        "JSON_EXTRACT",
        "JSON_VALUE",
        "JSON_SEARCH",
        "JSON_UNQUOTE",
        "JSON_GET_TEXT",
    ] {
        configuration.add_custom_string_function_callable(
            name,
            Arc::new(|name| Box::new(JsonFunction::new(name))),
        );
    }
    configuration
        .add_custom_string_function_callable("CAST", Arc::new(|_| Box::new(Cast::default())));
    configuration
        .add_custom_numeric_function_callable("RAND", Arc::new(|_| Box::new(Rand::default())));
}

fn open(parser: &mut Parser<'_>) -> Outcome<()> {
    parser.match_token(TokenType::T_IDENTIFIER)?;
    parser.match_token(TokenType::T_OPEN_PARENTHESIS)
}

fn close(parser: &mut Parser<'_>) -> Outcome<()> {
    parser.match_token(TokenType::T_CLOSE_PARENTHESIS)
}

fn dialect(walker: &dyn SqlWalker<'_>) -> Dialect {
    Dialect::of_platform(walker.get_entity_manager().get_database_platform())
}

/// `AbstractJsonFunctionNode`: a function whose arguments go to the database
/// as they are.
#[derive(Debug)]
struct JsonFunction {
    name: String,
    arguments: Vec<Node>,
}

impl JsonFunction {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_ascii_uppercase(),
            arguments: Vec::new(),
        }
    }
}

impl FunctionNode for JsonFunction {
    fn class(&self) -> &'static str {
        "Scienta\\DoctrineJsonFunctions\\Query\\AST\\Functions\\AbstractJsonFunctionNode"
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn get_sql(&self, sql_walker: &mut dyn SqlWalker<'_>) -> Outcome<String> {
        let arguments = self
            .arguments
            .iter()
            .map(|argument| dispatch(sql_walker, argument))
            .collect::<Outcome<Vec<_>>>()?;
        Ok(match (self.name.as_str(), arguments.as_slice()) {
            ("JSON_GET_TEXT", [value, key]) => format!("({value} ->> {key})"),
            (name, arguments) => format!("{name}({})", arguments.join(", ")),
        })
    }

    fn parse(&mut self, parser: &mut Parser<'_>) -> Outcome<()> {
        open(parser)?;
        loop {
            let argument = if parser.is_next_token(TokenType::T_INTEGER) {
                parser.arithmetic_primary()?
            } else {
                parser.string_primary()?
            };
            self.arguments.push(argument);
            if !parser.is_next_token(TokenType::T_COMMA) {
                break;
            }
            parser.match_token(TokenType::T_COMMA)?;
        }
        close(parser)
    }
}

/// `CAST(value AS TYPE)`.
#[derive(Debug, Default)]
struct Cast {
    value: Option<Node>,
    kind: String,
}

impl FunctionNode for Cast {
    fn class(&self) -> &'static str {
        "Bolt\\Doctrine\\Query\\Cast"
    }

    fn name(&self) -> &'static str {
        "cast"
    }

    fn get_sql(&self, sql_walker: &mut dyn SqlWalker<'_>) -> Outcome<String> {
        let dialect = dialect(sql_walker);
        let value = self
            .value
            .as_ref()
            .ok_or_else(|| Thrown::new("RuntimeException", "CAST() without a value", 0))?;
        let sql = dispatch(sql_walker, value)?;
        // In MySQL the values of the translations are JSON, not text. PHP
        // finds them by the names that the ORM gives to the tables.
        if dialect == Dialect::MySql && matches!(sql.as_str(), "b2_.value" | "b4_.value") {
            return Ok(sql);
        }
        let kind = if dialect != Dialect::Sqlite && self.kind == "TEXT" {
            "CHAR"
        } else {
            &self.kind
        };
        Ok(format!("CAST({sql} AS {kind})"))
    }

    fn parse(&mut self, parser: &mut Parser<'_>) -> Outcome<()> {
        open(parser)?;
        self.value = Some(parser.arithmetic_primary()?);
        parser.match_token(TokenType::T_AS)?;
        self.kind = parser.lookahead_value().unwrap_or_default();
        parser.match_token(TokenType::T_IDENTIFIER)?;
        close(parser)
    }
}

/// `RAND()`. The argument says for which database it is: `1` for `SQLite`,
/// `2` for `PostgreSQL`.
#[derive(Debug, Default)]
struct Rand {
    argument: Option<Node>,
}

impl FunctionNode for Rand {
    fn class(&self) -> &'static str {
        "Bolt\\Doctrine\\Functions\\Rand"
    }

    fn name(&self) -> &'static str {
        "rand"
    }

    fn get_sql(&self, _sql_walker: &mut dyn SqlWalker<'_>) -> Outcome<String> {
        let argument = match &self.argument {
            Some(Node::Literal(literal)) => literal.value.as_deref(),
            _ => None,
        };
        Ok(match argument {
            Some("1") => "random()",
            Some("2") => "RANDOM()",
            _ => "RAND()",
        }
        .to_owned())
    }

    fn parse(&mut self, parser: &mut Parser<'_>) -> Outcome<()> {
        open(parser)?;
        if !parser.is_next_token(TokenType::T_CLOSE_PARENTHESIS) {
            self.argument = Some(parser.simple_arithmetic_expression()?);
        }
        close(parser)
    }
}
