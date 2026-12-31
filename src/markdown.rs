//! `src/Utils/Markdown.php`, with the crate `pulldown-cmark` in the place of
//! `ParsedownExtra`.

use pulldown_cmark::{Options, Parser, html};

/// `parse()`: the HTML of a Markdown text.
pub fn parse(text: &str) -> String {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_DEFINITION_LIST;
    let mut result = String::with_capacity(text.len() * 2);
    html::push_html(&mut result, Parser::new_ext(text, options));
    // Parsedown has no new line at the end.
    result.truncate(result.trim_end_matches('\n').len());
    result
}
