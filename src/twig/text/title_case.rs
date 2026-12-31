//! Port of `Str::titleCase()` of `bolt/common`, which has it from
//! `voku/portable-utf8`: a text as an English title.

use crate::entity::Outcome;
use crate::support::str::{PHP_WHITESPACE, ucfirst};
use crate::twig::text::replace;

/// The words that have no capital inside a title.
const SMALL_WORDS: &str =
    r"(?<!q&)a|an|and|as|at(?!&t)|but|by|en|for|if|in|of|on|or|the|to|v[.]?|via|vs[.]?";
/// The end of a word such as `don't`.
const APOSTROPHE: &str = r"(?: ['’] [[:lower:]]* )?";

/// `titleCase()`.
pub(super) fn title_case(text: &str) -> Outcome<String> {
    let text = text.trim_matches(PHP_WHITESPACE).to_lowercase();
    // The groups: an underscore, an address, a small word, a word, a word
    // with capitals, an underscore.
    let words = format!(
        r"~\b (_*) (?:
            ( (?<=[ ][/\\]) [[:alpha:]]+ [-_[:alpha:]/\\]+ |
              [-_[:alpha:]]+ [@.:] [-_[:alpha:]@.:/]+ {APOSTROPHE} )
            | ( (?i: {SMALL_WORDS} ) {APOSTROPHE} )
            | ( [[:alpha:]] [[:lower:]'’()\[\]{{}}]* {APOSTROPHE} )
            | ( [[:alpha:]] [[:alpha:]'’()\[\]{{}}]* {APOSTROPHE} )
          ) (_*) \b~ux"
    );
    let text = replace(&text, &words, |groups| {
        let word = if !groups[2].is_empty() {
            groups[2].to_owned()
        } else if !groups[3].is_empty() {
            groups[3].to_lowercase()
        } else if !groups[4].is_empty() {
            ucfirst(groups[4])
        } else {
            groups[5].to_owned()
        };
        format!("{}{word}{}", groups[1], groups[6])
    })?;
    // A small word has a capital at the start of the title and of a part.
    let start = format!(
        r#"~( \A [[:punct:]]* | [:.;?!][ ]+ | [ ]['"“‘(\[][ ]* ) ( {SMALL_WORDS} ) \b~uxi"#
    );
    let text = replace(&text, &start, |groups| {
        format!("{}{}", groups[1], ucfirst(groups[2]))
    })?;
    // At the end of the title and of a part.
    let end = format!(r#"~\b ( {SMALL_WORDS} ) (?= [[:punct:]]* \Z | ['"’”)\]] [ ] )~uxi"#);
    let text = replace(&text, &end, |groups| ucfirst(groups[1]))?;
    // `in-flight` is `In-Flight`.
    let first = format!(r"~\b (?<! -) ( {SMALL_WORDS} ) (?= -[[:alpha:]]+)~uxi");
    let text = replace(&text, &first, |groups| ucfirst(groups[1]))?;
    // `stand-in` is `Stand-In`.
    let last = format!(r"~\b (?<!…) ( [[:alpha:]]+- ) ( {SMALL_WORDS} ) (?!	- )~uxi");
    replace(&text, &last, |groups| {
        format!("{}{}", groups[1], ucfirst(groups[2]))
    })
}
