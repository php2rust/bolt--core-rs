//! The Twig functions of `bolt/article` and `bolt/redactor`.

use php2rs_compatibility_tools::value::Value;
use twig::runtime::{Call, R};

use crate::rich_text::RichText;
use crate::twig::Arguments;

/// Whether the site has the files of an editor. PHP always has them.
pub fn is_installed(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let name = Arguments(arguments).text(0)?;
    Ok(match RichText::of_name(&name) {
        Some(editor) => editor.is_installed()?.into(),
        None => Value::Bool(false),
    })
}

/// `articleSettings()`.
pub fn article_settings(_: &Call<'_>, _arguments: Vec<Value>) -> R {
    Ok(RichText::Article.settings_text()?.into())
}

/// `articleIncludes()`.
pub fn article_includes(_: &Call<'_>, _arguments: Vec<Value>) -> R {
    Ok(RichText::Article.includes()?.into())
}

/// `redactorSettings()`.
pub fn redactor_settings(_: &Call<'_>, _arguments: Vec<Value>) -> R {
    Ok(RichText::Redactor.settings_text()?.into())
}

/// `redactorIncludes()`.
pub fn redactor_includes(_: &Call<'_>, _arguments: Vec<Value>) -> R {
    Ok(RichText::Redactor.includes()?.into())
}
