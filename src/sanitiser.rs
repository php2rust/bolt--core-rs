//! `src/Utils/Sanitiser.php`, with the crate `ammonia` in the place of HTML
//! Purifier: removes what is not permitted from the HTML of an editor.

use std::collections::{HashMap, HashSet};

use ammonia::Builder;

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
        builder.clean(html).to_string()
    }
}
