//! Port of `src/Twig/Notifications.php`: tells the author of a template about a
//! mistake.

use php2rs_compatibility_tools::value::PhpArray;
use twig::runtime::Context;

use crate::entity::Outcome;
use crate::{site, templating};

/// `Notifications::warning()`. The message stands before the page, because a
/// function cannot write in the output of the template. It has no list of the
/// PHP functions that were called. Without a page, as in a console command,
/// there is no message.
pub fn warn(subject: &str, body: &str) -> Outcome<()> {
    if templating::get().is_none() {
        return Ok(());
    }
    let mut context = Context::new();
    context.insert("subject", format!("Warning: {subject}").into());
    context.insert("body", body.into());
    context.insert("type", "warning".into());
    context.insert("backtrace", PhpArray::new().into());
    let template = "@bolt/_partials/notification.html.twig".to_owned();
    let html = templating::render(&[template], context)?;
    site::current()?.services()?.print(&html);
    Ok(())
}
