//! Port of `src/Utils/FakeContent.php`: a longer text with paragraphs, lists
//! and quotes.

use crate::markdown;

const SENTENCES: i64 = 3;

fn lines(mut start: impl FnMut(usize) -> String) -> String {
    let sentences = faker::sentences(SENTENCES).into_iter().zip(1..);
    sentences
        .flat_map(|(sentence, number)| [start(number), sentence, "\n".to_owned()])
        .collect()
}

/// Whether the text gets a rare part.
fn is_rare() -> bool {
    faker::random_digit() > 8
}

/// `generateMarkdown()`.
pub(super) fn markdown(mut loops: i64) -> String {
    let mut parts = Vec::new();
    // No list at the start, and no list after a list.
    let mut can_list = false;
    loop {
        if faker::random_digit() > 3 {
            parts.push(format!("{}\n", faker::paragraph(loops * 2 - 2, true)));
            can_list = true;
        }
        if is_rare() {
            parts.push(lines(|_| "> ".to_owned()));
            can_list = true;
        }
        if is_rare() && can_list {
            parts.push(lines(|_| "* ".to_owned()));
            can_list = false;
        }
        if is_rare() && can_list {
            parts.push(lines(|number| format!("{number}. ")));
            can_list = false;
        }
        let is_last = loops <= 0;
        loops -= 1;
        if is_last && parts.len() >= 3 {
            return parts.join("\n");
        }
    }
}

/// `generateHTML()`.
pub(super) fn html(loops: i64) -> String {
    markdown::parse(&markdown(loops))
}
