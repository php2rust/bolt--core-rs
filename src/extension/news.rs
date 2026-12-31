//! Port of the extension `bolt/newswidget`: the latest news of the Bolt
//! project, on the dashboard.
//!
//! PHP also tells the server the name and the address of the site. This port
//! tells it only the versions of the programs.

use std::sync::{Arc, LazyLock};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Value, json, serialize};
use regex::{Captures, Regex};
use twig::Environment;
use twig::runtime::Context;

use crate::entity::Outcome;
use crate::extension::fetch::fetch;
use crate::extension::{Extension, Package};
use crate::support::arr;
use crate::widget::{Target, Widget, Zone, boxed, render};
use crate::{site, version};

const SOURCE: &str = "https://news.boltcms.io/";
const NAME: &str = "News Widget";
/// For how many seconds the widget stays in the cache.
const LIFETIME: i64 = 4 * 3600;
const DEPTH: usize = 512;

/// `Bolt\NewsWidget\Extension`.
pub fn extension() -> Extension {
    Extension {
        package: Some(Package {
            name: "bolt/newswidget".to_owned(),
            description: "📰 A simple Widget Extension to display the latest Bolt news on the \
                          dashboard."
                .to_owned(),
            authors: vec!["Bob den Otter".to_owned()],
            version: "2.0.0".to_owned(),
            source: "https://github.com/bolt/newswidget.git".to_owned(),
            dependencies: Vec::new(),
        }),
        class: "Bolt\\NewsWidget\\Extension".to_owned(),
        name: "Dashboard News Widget".to_owned(),
        default_config: None,
        menu: None,
        widget: Some(|| Arc::new(News)),
        install: None,
    }
}

/// `NewsWidget`.
#[derive(Clone, Copy, Debug)]
struct News;

/// An item with a message instead of news.
fn failure(content: &str) -> PhpArray {
    php_array!["title" => "Unable to fetch news!", "content" => content, "link" => Value::Null]
}

/// `Str::shyphenate()`: lets a browser break words of 19 or more characters.
fn shyphenate(text: &str) -> String {
    static LONG: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new("(?i)[a-z0-9]{19,}").ok());
    let Some(long) = LONG.as_ref() else {
        return text.to_owned();
    };
    let broken = long.replace_all(text, |word: &Captures<'_>| {
        let parts: Vec<&[u8]> = word[0].as_bytes().chunks(10).collect();
        String::from_utf8_lossy(&parts.join(&b"&shy;"[..])).into_owned()
    });
    broken.into_owned()
}

/// The text of an error without the data about the site.
fn message(error: &str) -> String {
    static HASH: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new("(?i)hash=[a-z0-9%]+").ok());
    let text = HASH
        .as_ref()
        .map_or_else(|| error.into(), |hash| hash.replace_all(error, ""));
    shyphenate(&text)
}

/// `getNews()`: the texts of the latest item.
fn news() -> Outcome<PhpArray> {
    let site = site::current()?;
    let versions = php_array!["v" => version::VERSION];
    let hash = STANDARD.encode(serialize::serialize(&versions.into()));
    let query = php_array!["hash" => hash];
    let text = match fetch(site.config(), SOURCE, Some(query)) {
        Ok(text) => text,
        Err(error) => {
            let message = message(&error.to_thrown().message.to_string_lossy());
            return Ok(failure(&format!(
                "<p>Unable to connect to {SOURCE}</p><small>{message} </small>"
            )));
        }
    };
    let items = json::decode_assoc(text.as_bytes(), DEPTH, false).unwrap_or_default();
    let items = arr::cast(&items);
    Ok(items.values().next().map_or_else(
        || failure(&format!("<p>Unable to parse JSON from {SOURCE}</p>")),
        |item| arr::part(&arr::cast(item), "fieldValues"),
    ))
}

impl Widget for News {
    fn name(&self) -> &'static str {
        NAME
    }

    fn targets(&self) -> Vec<Target> {
        vec![Target::Template("dashboard_aside_top")]
    }

    fn zone(&self) -> Zone {
        Zone::Backend
    }

    fn priority(&self) -> i64 {
        150
    }

    fn lifetime(&self) -> Option<i64> {
        Some(LIFETIME)
    }

    fn render(&self, twig: &Environment, _parameters: &PhpArray) -> Outcome<Option<String>> {
        let news = news()?;
        let mut context = Context::new();
        for (name, field) in [("title", "title"), ("news", "content"), ("link", "link")] {
            let value = arr::isset(&news, field).cloned().unwrap_or_default();
            context.insert(name, value);
        }
        let html = render(twig, "@news-widget/news.html.twig", context)?;
        Ok(html.map(|html| boxed(NAME, &html)))
    }
}
