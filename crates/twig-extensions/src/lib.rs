//! Port of `jasny/twig-extensions`: filters for arrays, regular expressions
//! and texts. `DateExtension` is not ported.
//!
//! [`ArrayExtension`], [`PcreExtension`] and [`TextExtension`] declare the
//! filters to the compiler of the templates and to the environment at run
//! time. The compiled templates call the functions of the modules, so a crate
//! with such templates needs this crate as a dependency.

mod arguments;
pub mod array;
pub mod pcre;
pub mod text;

use twig::TwigCallable;
use twig::extension::Extension;
use twig::util::callable_arguments::Parameter;

/// A filter that calls the function `rust` of this crate.
fn filter(name: &str, rust: &str, parameters: Vec<Parameter>) -> TwigCallable {
    TwigCallable::filter(name, None)
        .rust(&format!("::jasny_twig_extensions::{rust}"), parameters)
        .with_defaults()
}

/// A filter that gets escaped text and gives HTML.
fn html_filter(name: &str, parameters: Vec<Parameter>) -> TwigCallable {
    filter(name, &format!("text::{name}"), parameters)
        .pre_escape("html")
        .safe(&["html"])
}

/// The filters for arrays.
#[derive(Clone, Copy, Debug)]
pub struct ArrayExtension;

impl Extension for ArrayExtension {
    fn name(&self) -> &'static str {
        "Jasny\\Twig\\ArrayExtension"
    }

    fn filters(&self) -> Vec<TwigCallable> {
        [
            ("sum", "sum", "array"),
            ("product", "product", "array"),
            ("values", "values", "array"),
            ("as_array", "as_array", "value"),
            ("html_attr", "html_attributes", "array"),
        ]
        .into_iter()
        .map(|(name, rust, parameter)| {
            let parameters = vec![Parameter::required(parameter)];
            filter(name, &format!("array::{rust}"), parameters)
        })
        .collect()
    }
}

/// The filters for regular expressions.
#[derive(Clone, Copy, Debug)]
pub struct PcreExtension;

impl Extension for PcreExtension {
    fn name(&self) -> &'static str {
        "Jasny\\Twig\\PcreExtension"
    }

    fn filters(&self) -> Vec<TwigCallable> {
        let with = |last: Vec<Parameter>| {
            let mut parameters = vec![Parameter::required("value"), Parameter::required("pattern")];
            parameters.extend(last);
            parameters
        };
        let group = || with(vec![Parameter::with_default("group", 0.into())]);
        let replacement = || {
            with(vec![
                Parameter::with_default("replacement", "".into()),
                Parameter::with_default("limit", (-1).into()),
            ])
        };
        let quote = vec![
            Parameter::required("value"),
            Parameter::with_default("delimiter", "/".into()),
        ];
        let grep = vec![
            Parameter::required("values"),
            Parameter::required("pattern"),
            Parameter::with_default("flags", "".into()),
        ];
        vec![
            filter("preg_quote", "pcre::quote", quote),
            filter("preg_match", "pcre::matches", with(Vec::new())),
            filter("preg_get", "pcre::get", group()),
            filter("preg_get_all", "pcre::get_all", group()),
            filter("preg_grep", "pcre::grep", grep),
            filter("preg_replace", "pcre::replace", replacement()),
            filter("preg_filter", "pcre::filter", replacement()),
            filter("preg_split", "pcre::split", with(Vec::new())),
        ]
    }
}

/// The filters for texts.
#[derive(Clone, Copy, Debug)]
pub struct TextExtension;

impl Extension for TextExtension {
    fn name(&self) -> &'static str {
        "Jasny\\Twig\\TextExtension"
    }

    fn filters(&self) -> Vec<TwigCallable> {
        let value = || Parameter::required("value");
        let replace = || Parameter::with_default("replace", "...".into());
        let line = vec![value(), Parameter::with_default("line", 1.into())];
        let page_break = Parameter::with_default("break", "<!-- pagebreak -->".into());
        let links = vec![
            value(),
            // `['http', 'mail']`
            Parameter::optional_null("protocols"),
            Parameter::array_default("attributes"),
            Parameter::with_default("mode", "normal".into()),
        ];
        vec![
            html_filter("paragraph", vec![value()]),
            filter("line", "text::line", line),
            html_filter("less", vec![value(), replace(), page_break]),
            html_filter(
                "truncate",
                vec![value(), Parameter::required("length"), replace()],
            ),
            html_filter("linkify", links),
        ]
    }
}
