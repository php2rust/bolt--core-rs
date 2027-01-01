//! `src/Utils/Sanitiser.php`, with the crate `ammonia` in the place of HTML
//! Purifier: removes what is not permitted from the HTML of an editor. It puts
//! the rows of a table in a `tbody`, which HTML Purifier does not.

use std::collections::{HashMap, HashSet};

use ammonia::Builder;
use lol_html::errors::RewritingError;
use lol_html::{RewriteStrSettings, element, rewrite_str};

use crate::configuration::Config;
use crate::support::arr;

/// The CSS properties that a text can have. None of them can load a file or
/// move the element over other parts of the page.
const STYLES: [&str; 38] = [
    "background-color",
    "border",
    "border-bottom",
    "border-collapse",
    "border-color",
    "border-left",
    "border-right",
    "border-spacing",
    "border-style",
    "border-top",
    "border-width",
    "caption-side",
    "clear",
    "color",
    "float",
    "font-family",
    "font-size",
    "font-style",
    "font-variant",
    "font-weight",
    "height",
    "letter-spacing",
    "line-height",
    "margin",
    "margin-bottom",
    "margin-left",
    "margin-right",
    "margin-top",
    "max-width",
    "padding",
    "text-align",
    "text-decoration",
    "text-indent",
    "text-transform",
    "vertical-align",
    "white-space",
    "width",
    "word-spacing",
];

/// The rules of `general/htmlcleaner`.
#[derive(Debug)]
pub struct Sanitiser {
    tags: Vec<String>,
    attributes: Vec<String>,
    targets: Vec<String>,
}

impl Sanitiser {
    /// The rules in the configuration of a site.
    pub fn new(config: &Config) -> Self {
        let list = |name: &str| {
            let values = config.get(&format!("general/htmlcleaner/{name}"));
            let values = values.as_ref().map_or_default(arr::cast);
            values.values().map(arr::text).collect()
        };
        Self {
            tags: list("allowed_tags"),
            attributes: list("allowed_attributes"),
            targets: list("allowed_frame_targets"),
        }
    }

    /// `clean()`.
    pub fn clean(&self, html: &str) -> String {
        // Most titles: a text in which the parser changes nothing.
        if !html.contains(['<', '>', '&', '\r', '\0']) {
            return html.to_owned();
        }
        let names = |names: &'_ [String]| -> HashSet<String> { names.iter().cloned().collect() };
        let tags = names(&self.tags);
        let mut attributes = names(&self.attributes);
        // `target` has a list of values, so it has its own rule.
        let has_target = attributes.remove("target");
        let targets: HashSet<&str> = self.targets.iter().map(String::as_str).collect();
        let mut builder = Builder::default();
        builder
            .tags(tags.iter().map(String::as_str).collect())
            .tag_attributes(HashMap::new())
            .generic_attributes(attributes.iter().map(String::as_str).collect())
            .filter_style_properties(HashSet::from(STYLES))
            .link_rel(None);
        if has_target {
            builder
                .tag_attribute_values(HashMap::from([("a", HashMap::from([("target", targets)]))]));
        }
        let clean = builder.clean(html).to_string();
        in_purifier_form(&clean).unwrap_or(clean)
    }
}

/// Writes the permitted HTML in the form of HTML Purifier: with `rel` for a
/// link that opens a window, without an image that has no file, and with the
/// width of a cell as a style.
fn in_purifier_form(html: &str) -> Result<String, RewritingError> {
    let parts = [
        " target=",
        "<img",
        " allowfullscreen=",
        " style=",
        " width=",
    ];
    if !parts.iter().any(|part| html.contains(part)) {
        return Ok(html.replace("&nbsp;", "\u{a0}"));
    }
    let settings = RewriteStrSettings::new()
        .append_element_content_handler(element!("a[target]", |link| {
            link.set_attribute("rel", "noreferrer noopener")?;
            Ok(())
        }))
        .append_element_content_handler(element!("img:not([src])", |image| {
            image.remove();
            Ok(())
        }))
        .append_element_content_handler(element!("iframe[allowfullscreen]", |frame| {
            frame.remove_attribute("allowfullscreen");
            Ok(())
        }))
        .append_element_content_handler(element!("[style]", |element| {
            if let Some(style) = element.get_attribute("style") {
                element.set_attribute("style", &style_of(&style))?;
            }
            Ok(())
        }))
        .append_element_content_handler(element!("td[width], th[width]", |cell| {
            if let Some(width) = cell.get_attribute("width") {
                let unit = if width.ends_with('%') { "" } else { "px" };
                let style = cell.get_attribute("style").unwrap_or_default();
                cell.remove_attribute("width");
                cell.set_attribute("style", &format!("width:{width}{unit};{style}"))?;
            }
            Ok(())
        }));
    // The purifier writes this character as it is.
    Ok(rewrite_str(html, settings)?.replace("&nbsp;", "\u{a0}"))
}

/// A style with a semicolon after each property, and the code of a colour in
/// the place of its name.
fn style_of(style: &str) -> String {
    let properties = style
        .split(';')
        .filter_map(|property| property.split_once(':'));
    let properties = properties.map(|(name, value)| {
        let is_name = value.bytes().all(|byte| byte.is_ascii_alphabetic());
        let colour = csscolorparser::parse(value).ok();
        let colour = colour.filter(|_| is_name && name.ends_with("color"));
        let value = colour.map_or_else(
            || value.to_owned(),
            |colour| colour.to_css_hex().to_string().to_ascii_uppercase(),
        );
        format!("{name}:{value};")
    });
    properties.collect()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    /// A comment makes the parser read the same text.
    #[rstest]
    #[case::words("Iure natus ipsum magnam.")]
    #[case::quotes("\"Don't\" `x` = 'y'; 100%")]
    #[case::spaces("  two\n\n lines\t\u{a0}and a space \u{200b}")]
    #[case::other_letters("Ünï \u{1f600} 日本語 \u{fffd}")]
    #[case::control("a\u{1}b\u{7f}c\u{c}")]
    #[case::first_line("\nsecond")]
    fn a_text_without_html_stays_the_same(#[case] text: &str) {
        let sanitiser = Sanitiser {
            tags: vec!["p".to_owned()],
            attributes: Vec::new(),
            targets: Vec::new(),
        };

        let parsed = sanitiser.clean(&format!("{text}<!-- -->"));

        assert_eq!([parsed.as_str(), &sanitiser.clean(text)], [text, text]);
    }
}
