//! The tags of Bolt in Twig code that is known only when the program runs,
//! such as the content of a field with `allow_twig`. They do what the code of
//! `bolt_build` does in the compiled templates.

use php2rs_compatibility_tools::value::Value;
use twig::interpreter::tags::NamedTag;
use twig::interpreter::{Expression, Interpreter, Statement};
use twig::runtime::loop_next;
use twig::{Error, Node};

/// The class of each node and its code.
pub const TAGS: [NamedTag; 3] = [
    (bolt_build::SETCONTENT, setcontent),
    (bolt_build::BREAK, leave_loop),
    (bolt_build::CONTINUE, next_round),
];

/// `SetcontentNode::compile()`.
fn setcontent(interpreter: &mut Interpreter<'_>, node: &Node) -> Result<Statement, Error> {
    let line = interpreter.debug_info(node);
    let content_type = interpreter.expression(&node.get_node("contentType")?)?;
    let arguments = interpreter.expression(&node.get_node("arguments")?)?;
    let conditions = match node.node("wherearguments") {
        Some(conditions) => interpreter.expression(&conditions)?,
        None => Expression::constant(Value::Null),
    };
    let name = node.attr_bytes("name").unwrap_or_default();
    let name = String::from_utf8_lossy(&name).into_owned();
    Ok(Statement::new(move |frame| {
        frame.set_line(line);
        let content_type = content_type.eval(frame)?;
        let arguments = arguments.eval(frame)?;
        let conditions = conditions.eval(frame)?;
        let env = frame.env;
        let content = super::setcontent(env, &content_type, &arguments, &conditions, frame.out)?;
        frame.context.insert(name.as_str(), content);
        Ok(())
    }))
}

/// `BreakNode::compile()`.
fn leave_loop(interpreter: &mut Interpreter<'_>, node: &Node) -> Result<Statement, Error> {
    let line = interpreter.debug_info(node);
    let start = Statement::new(move |frame| {
        frame.set_line(line);
        Ok(())
    });
    let leave = interpreter.break_loop(bolt_build::levels(node))?;
    Ok(Statement::sequence(vec![start, leave]))
}

/// `ContinueNode::compile()`.
fn next_round(interpreter: &mut Interpreter<'_>, node: &Node) -> Result<Statement, Error> {
    let line = interpreter.debug_info(node);
    let next = Statement::new(move |frame| {
        frame.set_line(line);
        loop_next(&mut frame.context);
        Ok(())
    });
    let leave = interpreter.continue_loop(bolt_build::levels(node))?;
    Ok(Statement::sequence(vec![next, leave]))
}
