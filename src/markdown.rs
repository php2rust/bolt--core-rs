//! `src/Utils/Markdown.php`, with the crate `pulldown-cmark` in the place of
//! `ParsedownExtra`. The HTML has the form that `ParsedownExtra` writes.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::mem;
use std::sync::LazyLock;

use pulldown_cmark::{Alignment, CowStr, Event, Options, Parser, Tag, TagEnd, html};
use pulldown_cmark_escape::{escape_href, escape_html};
use regex::Regex;

/// An address in a text. The pattern of `Parsedown::inlineUrl()`.
static ADDRESS: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)\bhttps?://[^\s<]+\b/*").ok());

/// The pattern of `ParsedownExtra::blockAbbreviation()`.
static ABBREVIATION: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^\*\[(.+?)\]: *(.+?) *$").ok());

/// `parse()`: the HTML of a Markdown text.
pub fn parse(text: &str) -> String {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_DEFINITION_LIST;
    let (text, abbreviations) = take_abbreviations(text);
    let mut writer = Writer {
        abbreviations,
        ..Writer::default()
    };
    for (event, range) in Parser::new_ext(&text, options).into_offset_iter() {
        writer.add(event, text.get(range).unwrap_or_default());
    }
    let mut result = String::with_capacity(text.len() * 2);
    html::push_html(&mut result, writer.finish().into_iter());
    // Parsedown has no new line at the end.
    result.truncate(result.trim_end_matches('\n').len());
    result
}

/// The text without the lines `*[HTML]: Hyper Text`, and the meaning of each
/// abbreviation.
fn take_abbreviations(text: &str) -> (String, Vec<(Regex, String)>) {
    let mut abbreviations = Vec::new();
    let mut lines = Vec::new();
    let mut is_code = false;
    for line in text.lines() {
        is_code ^= line.starts_with("```") || line.starts_with("~~~");
        let found = ABBREVIATION.as_ref().filter(|_| !is_code);
        let found = found.and_then(|pattern| pattern.captures(line));
        let meaning = found.and_then(|found| {
            let word = Regex::new(&format!(r"\b{}\b", regex::escape(&found[1]))).ok()?;
            Some((word, found[2].to_owned()))
        });
        match meaning {
            Some(meaning) => abbreviations.push(meaning),
            None => lines.push(line),
        }
    }
    (lines.join("\n"), abbreviations)
}

/// A footnote with its number and the number of its references.
#[derive(Default)]
struct Footnote<'a> {
    number: usize,
    references: usize,
    content: Vec<Event<'a>>,
}

/// Changes the events of the parser where the two libraries write other HTML.
#[derive(Default)]
struct Writer<'a> {
    events: Vec<Event<'a>>,
    abbreviations: Vec<(Regex, String)>,
    /// The text that has no event yet: the parser cuts a text in parts.
    text: String,
    alignments: Vec<Alignment>,
    column: usize,
    cell: &'static str,
    /// The number of links and code blocks around the current text.
    depth_of_plain_text: usize,
    footnotes: BTreeMap<String, Footnote<'a>>,
    /// The events before a footnote, and its name.
    outside: Option<(Vec<Event<'a>>, String)>,
}

impl<'a> Writer<'a> {
    fn html(&mut self, code: impl Into<CowStr<'a>>) {
        self.events.push(Event::Html(code.into()));
    }

    fn add(&mut self, event: Event<'a>, source: &str) {
        if let Event::Text(text) = &event {
            // An entity stays as it is in the source.
            if source.starts_with('&') && source.ends_with(';') && source != &**text {
                self.end_text();
                self.events
                    .push(Event::InlineHtml(source.to_owned().into()));
            } else {
                self.text.push_str(text);
            }
            return;
        }
        if event == Event::End(TagEnd::CodeBlock) {
            self.text.truncate(self.text.trim_end_matches('\n').len());
        }
        self.end_text();
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::FootnoteReference(name) => self.reference(&name),
            event => self.events.push(event),
        }
    }

    fn start(&mut self, tag: Tag<'a>) {
        match tag {
            Tag::List(None) => self.html("<ul>\n"),
            Tag::List(Some(1)) => self.html("<ol>\n"),
            Tag::List(Some(first)) => self.html(format!("<ol start=\"{first}\">\n")),
            Tag::Table(alignments) => {
                self.alignments = alignments;
                self.html("<table>\n");
            }
            Tag::TableHead => {
                (self.cell, self.column) = ("th", 0);
                self.html("<thead>\n<tr>\n");
            }
            Tag::TableRow => {
                (self.cell, self.column) = ("td", 0);
                self.html("<tr>\n");
            }
            Tag::TableCell => {
                let style = match self.alignments.get(self.column) {
                    Some(Alignment::Left) => " style=\"text-align: left;\"",
                    Some(Alignment::Center) => " style=\"text-align: center;\"",
                    Some(Alignment::Right) => " style=\"text-align: right;\"",
                    Some(Alignment::None) | None => "",
                };
                self.column += 1;
                self.html(format!("<{}{style}>", self.cell));
            }
            Tag::FootnoteDefinition(name) => {
                self.outside = Some((mem::take(&mut self.events), name.into_string()));
            }
            tag => {
                if matches!(
                    tag,
                    Tag::Link { .. } | Tag::Image { .. } | Tag::CodeBlock(_)
                ) {
                    self.depth_of_plain_text += 1;
                }
                self.events.push(Event::Start(tag));
            }
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::List(false) => self.html("</ul>\n"),
            TagEnd::List(true) => self.html("</ol>\n"),
            TagEnd::Table => self.html("</tbody>\n</table>\n"),
            TagEnd::TableHead => self.html("</tr>\n</thead>\n<tbody>\n"),
            TagEnd::TableRow => self.html("</tr>\n"),
            TagEnd::TableCell => self.html(format!("</{}>\n", self.cell)),
            TagEnd::FootnoteDefinition => {
                if let Some((outside, name)) = self.outside.take() {
                    let content = mem::replace(&mut self.events, outside);
                    self.footnotes.entry(name).or_default().content = content;
                }
            }
            tag => {
                if matches!(tag, TagEnd::Link | TagEnd::Image | TagEnd::CodeBlock) {
                    self.depth_of_plain_text = self.depth_of_plain_text.saturating_sub(1);
                }
                self.events.push(Event::End(tag));
            }
        }
    }

    /// `ParsedownExtra::inlineFootnoteMarker()`.
    fn reference(&mut self, name: &str) {
        let next = self
            .footnotes
            .values()
            .map(|footnote| footnote.number)
            .max()
            .unwrap_or(0)
            + 1;
        let footnote = self.footnotes.entry(name.to_owned()).or_default();
        footnote.references += 1;
        if footnote.number == 0 {
            footnote.number = next;
        }
        let (count, number) = (footnote.references, footnote.number);
        let mut id = String::new();
        // Writing to a text cannot fail.
        let _ = escape_html(&mut id, name);
        let marker = format!(
            "<sup id=\"fnref{count}:{id}\"><a href=\"#fn:{id}\" class=\"footnote-ref\">\
             {number}</a></sup>"
        );
        self.events.push(Event::InlineHtml(marker.into()));
    }

    /// Adds the text up to here, with its addresses and abbreviations.
    fn end_text(&mut self) {
        let text = mem::take(&mut self.text);
        if text.is_empty() {
            return;
        }
        if self.depth_of_plain_text > 0 {
            self.events.push(Event::Text(text.into()));
            return;
        }
        let mut end = 0;
        for address in ADDRESS.iter().flat_map(|pattern| pattern.find_iter(&text)) {
            self.words(&text[end..address.start()]);
            let mut link = "<a href=\"".to_owned();
            let _ = escape_href(&mut link, address.as_str());
            link.push_str("\">");
            let _ = escape_html(&mut link, address.as_str());
            link.push_str("</a>");
            self.events.push(Event::InlineHtml(link.into()));
            end = address.end();
        }
        self.words(&text[end..]);
    }

    /// Adds a text without addresses.
    fn words(&mut self, text: &str) {
        let first = self
            .abbreviations
            .iter()
            .filter_map(|(word, meaning)| Some((word.find(text)?.range(), meaning)))
            .min_by_key(|(range, _)| range.start);
        let Some((range, meaning)) = first else {
            if !text.is_empty() {
                self.events.push(Event::Text(text.to_owned().into()));
            }
            return;
        };
        let mut title = String::new();
        let _ = escape_html(&mut title, meaning);
        let code = format!("<abbr title=\"{title}\">{}</abbr>", &text[range.clone()]);
        self.events
            .push(Event::Text(text[..range.start].to_owned().into()));
        self.events.push(Event::InlineHtml(code.into()));
        self.words(&text[range.end..]);
    }

    /// All events, with the footnotes at the end.
    fn finish(mut self) -> Vec<Event<'a>> {
        self.end_text();
        let mut footnotes: Vec<_> = mem::take(&mut self.footnotes)
            .into_iter()
            .filter(|(_, footnote)| footnote.number > 0)
            .collect();
        if footnotes.is_empty() {
            return self.events;
        }
        footnotes.sort_by_key(|(_, footnote)| footnote.number);
        self.html("<div class=\"footnotes\">\n<hr />\n<ol>\n");
        for (name, footnote) in footnotes {
            let mut id = String::new();
            let _ = escape_html(&mut id, &name);
            self.html(format!("<li id=\"fn:{id}\">\n"));
            let mut content = footnote.content;
            let has_paragraph = content.pop_if(|event| *event == Event::End(TagEnd::Paragraph));
            self.events.extend(content);
            let links = (1..=footnote.references).map(|count| {
                format!(
                    "<a href=\"#fnref{count}:{id}\" rev=\"footnote\" \
                     class=\"footnote-backref\">&#8617;</a>"
                )
            });
            let links: Vec<String> = links.collect();
            let mut back = String::new();
            let start = if has_paragraph.is_some() {
                "&#160;"
            } else {
                "<p>"
            };
            let _ = write!(back, "{start}{}", links.join(" "));
            self.events.push(Event::InlineHtml(back.into()));
            self.html("</p>\n</li>\n");
        }
        self.html("</ol>\n</div>\n");
        self.events
    }
}
