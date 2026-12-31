//! Port of `src/Widget/Injector/HtmlInjector.php` and `Target.php`: puts the
//! HTML of a widget in a finished page.

use std::ops::Range;
use std::sync::LazyLock;

use php2rs_compatibility_tools::value::PhpArray;
use regex::Regex;
use symfony_http_foundation::response::Response;
use twig::Environment;

use crate::entity::Outcome;
use crate::widget::Widget;

/// Where a widget goes. A name with `Head` or `Body` in PHP that means the
/// same place as another one is that other one here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Before the HTML.
    BeforeContent,
    /// After the HTML.
    AfterContent,
    /// Before the first style.
    BeforeCss,
    /// After the last style.
    AfterCss,
    /// Before the first script.
    BeforeJs,
    /// After the last script.
    AfterJs,
    /// After the last `<meta>`.
    AfterMeta,
    /// At the start of `<head>`.
    StartOfHead,
    /// At the end of `<head>`.
    EndOfHead,
    /// At the start of `<body>`.
    StartOfBody,
    /// At the end of `<body>`.
    EndOfBody,
    /// Before `</html>`.
    EndOfHtml,
    /// Not in the HTML.
    Nowhere,
    /// A place in a template, by its name in `widgets()`.
    Template(&'static str),
}

impl Target {
    /// The name in PHP and in templates.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::BeforeContent => "beforecontent",
            Self::AfterContent => "aftercontent",
            Self::BeforeCss => "beforecss",
            Self::AfterCss => "aftercss",
            Self::BeforeJs => "beforejs",
            Self::AfterJs => "afterjs",
            Self::AfterMeta => "aftermeta",
            Self::StartOfHead => "startofhead",
            Self::EndOfHead => "endofhead",
            Self::StartOfBody => "startofbody",
            Self::EndOfBody => "endofbody",
            Self::EndOfHtml => "endofhtml",
            Self::Nowhere => "nowhere",
            Self::Template(name) => name,
        }
    }

    /// The places to try, one after the other.
    const fn places(&self) -> &'static [Place] {
        use Element::{Body, Head, Html, Link, Meta, Script, Style};
        use Side::{AfterEnd, AfterStart, BeforeEnd, BeforeStart};
        match self {
            Self::BeforeCss => &[
                Place(BeforeStart, Link),
                Place(BeforeStart, Style),
                Place(AfterStart, Head),
            ],
            Self::AfterCss => &[
                Place(AfterEnd, Link),
                Place(AfterEnd, Style),
                Place(BeforeEnd, Head),
            ],
            Self::BeforeJs => &[Place(BeforeStart, Script), Place(AfterStart, Body)],
            Self::AfterJs => &[Place(AfterEnd, Script), Place(BeforeEnd, Body)],
            Self::AfterMeta => &[Place(AfterEnd, Meta), Place(BeforeEnd, Head)],
            Self::StartOfHead => &[Place(AfterStart, Head)],
            Self::EndOfHead => &[Place(BeforeEnd, Head)],
            Self::StartOfBody => &[Place(AfterStart, Body)],
            Self::EndOfBody => &[Place(BeforeEnd, Body)],
            Self::EndOfHtml => &[Place(BeforeEnd, Html)],
            Self::BeforeContent | Self::AfterContent | Self::Nowhere | Self::Template(_) => &[],
        }
    }

    /// Where in `html` the target is, `None` when `html` has no such place.
    fn position(&self, html: &str) -> Option<usize> {
        match self {
            Self::BeforeContent => Some(0),
            Self::AfterContent => Some(html.len()),
            target => target
                .places()
                .iter()
                .find_map(|place| place.position(html)),
        }
    }
}

/// The side of an element.
#[derive(Clone, Copy)]
enum Side {
    /// Before the first tag.
    BeforeStart,
    /// After the first tag.
    AfterStart,
    /// Before the last tag.
    BeforeEnd,
    /// After the last tag.
    AfterEnd,
}

#[derive(Clone, Copy)]
enum Element {
    Body,
    Head,
    Html,
    Link,
    Meta,
    Script,
    Style,
}

struct Place(Side, Element);

/// The patterns of an element: the first tag, and each tag.
struct Tags {
    start: Regex,
    any: Regex,
}

impl Tags {
    fn new(name: &str) -> Option<Self> {
        Some(Self {
            start: Regex::new(&format!("(?i)<{name}[^>]*?>")).ok()?,
            any: Regex::new(&format!(r"(?i)<{name}(?:\s[^>]*)?>|</{name}>")).ok()?,
        })
    }

    fn of(element: Element) -> Option<&'static Self> {
        macro_rules! tags {
            ($name:literal) => {{
                static TAGS: LazyLock<Option<Tags>> = LazyLock::new(|| Tags::new($name));
                TAGS.as_ref()
            }};
        }
        match element {
            Element::Body => tags!("body"),
            Element::Head => tags!("head"),
            Element::Html => tags!("html"),
            Element::Link => tags!("link"),
            Element::Meta => tags!("meta"),
            Element::Script => tags!("script"),
            Element::Style => tags!("style"),
        }
    }
}

impl Place {
    fn position(&self, html: &str) -> Option<usize> {
        let Self(side, element) = self;
        let tags = Tags::of(*element)?;
        // PHP looks for the text of the tag again. The first tag has no equal
        // before it, and the last one has none after it.
        let first = || tags.start.find(html).map(|found| found.range());
        let last = || tags.any.find_iter(html).last().map(|found| found.range());
        let tag: Range<usize> = match side {
            Side::BeforeStart | Side::AfterStart => first()?,
            Side::BeforeEnd | Side::AfterEnd => last()?,
        };
        Some(match side {
            Side::BeforeStart | Side::BeforeEnd => tag.start,
            Side::AfterStart | Side::AfterEnd => tag.end,
        })
    }
}

/// `inject()`: runs the widget and puts its HTML at its targets.
pub(super) fn inject(
    twig: &Environment,
    widget: &dyn Widget,
    response: &mut Response,
) -> Outcome<()> {
    let targets: Vec<Target> = widget
        .targets()
        .into_iter()
        .filter(|target| !matches!(target, Target::Template(_)))
        .collect();
    if targets.is_empty() {
        return Ok(());
    }
    widget.change_response(response)?;
    let html = widget.render(twig, &PhpArray::new())?.unwrap_or_default();
    if html.chars().count() < 2 {
        return Ok(());
    }
    let mut page = response
        .get_content()
        .map_or_default(|page| page.to_string_lossy().into_owned());
    for target in targets {
        if let Some(position) = target.position(&page) {
            page.insert_str(position, &format!("{html}\n"));
        }
    }
    let changed = response.set_content(Some(page.into()));
    changed.map(drop).map_err(|error| super::thrown(&error))
}
