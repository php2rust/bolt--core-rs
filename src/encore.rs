//! `WebpackEncoreBundle`: the tags for the scripts and the styles of the
//! control panel, which `entrypoints.json` in the public folder lists.
//!
//! Written from symfony/webpack-encore-bundle, copyright (c) Fabien
//! Potencier; distributed under MIT.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, json};
use symfony_http_foundation::request::Request;
use symfony_web_link::generic_link_provider::GenericLinkProvider;
use symfony_web_link::link::Link;

use crate::entity::Outcome;
use crate::support::arr;

/// The kind of a file of an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A script.
    Script,
    /// A style sheet.
    Style,
}

impl Kind {
    /// The name of the list in `entrypoints.json`.
    const fn key(self) -> &'static str {
        match self {
            Self::Script => "js",
            Self::Style => "css",
        }
    }

    /// The attribute `as` of the header `Link`.
    const fn destination(self) -> &'static str {
        match self {
            Self::Script => Link::AS_SCRIPT,
            Self::Style => Link::AS_STYLE,
        }
    }

    /// The start of the attributes, without the address.
    const fn tag(self) -> (&'static str, &'static str) {
        match self {
            Self::Script => ("<script src=\"", "></script>"),
            Self::Style => ("<link rel=\"stylesheet\" href=\"", ">"),
        }
    }
}

/// The files that a page has already.
#[derive(Debug, Default)]
struct Used {
    /// The entries of `entrypoints.json`, after the first use.
    entries: Option<PhpArray>,
    /// The files as the JSON file names them.
    files: Vec<String>,
    /// The addresses of the tags.
    addresses: Vec<(Kind, String)>,
}

impl Used {
    fn entries(&mut self, folder: &Path) -> Outcome<&PhpArray> {
        match &mut self.entries {
            Some(entries) => Ok(entries),
            entries @ None => Ok(entries.insert(read(folder)?)),
        }
    }
}

/// `TagRenderer` with its `EntrypointLookup`, for one page.
#[derive(Debug, Default)]
pub struct Encore(Mutex<Used>);

fn read(folder: &Path) -> Outcome<PhpArray> {
    let path = folder.join("assets/entrypoints.json");
    let refuse = |message: String| Thrown::new("InvalidArgumentException", message, 0);
    let path_text = path.display();
    let text = std::fs::read(&path).map_err(|_| {
        refuse(format!(
            "Could not find the entrypoints file from Webpack: the file \"{path_text}\" does not exist."
        ))
    })?;
    let data = json::decode_assoc(&text, 512, false).map_err(|_| {
        refuse(format!(
            "There was a problem JSON decoding the \"{path_text}\" file"
        ))
    })?;
    let entries = arr::isset(&arr::cast(&data), "entrypoints").map(arr::cast);
    entries.ok_or_else(|| {
        refuse(format!(
            "Could not find an \"entrypoints\" key in the \"{path_text}\" file"
        ))
    })
}

impl Encore {
    /// `encore_entry_exists()`.
    pub fn exists(&self, folder: &Path, entry: &str) -> Outcome<bool> {
        let mut used = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(arr::isset(used.entries(folder)?, entry).is_some())
    }

    /// `encore_entry_js_files()` and `encore_entry_css_files()`: the files of
    /// an entry that the page does not have yet.
    pub fn files(&self, folder: &Path, entry: &str, kind: Kind) -> Outcome<Vec<String>> {
        let mut used = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let entries = used.entries(folder)?;
        let Some(files) = arr::isset(entries, entry).map(arr::cast) else {
            let known: Vec<String> = entries.keys().map(arr::key_text).collect();
            let message = format!(
                "Could not find the entry \"{entry}\" in \"{}\". Found: {}.",
                folder.join("assets/entrypoints.json").display(),
                known.join(", ")
            );
            let class = "Symfony\\WebpackEncoreBundle\\Exception\\EntrypointNotFoundException";
            return Err(Thrown::new(class, message, 0));
        };
        let files = arr::isset(&files, kind.key()).map_or_default(arr::cast);
        let files: Vec<String> = files
            .values()
            .map(arr::text)
            .filter(|file| !used.files.contains(file))
            .collect();
        used.files.extend(files.iter().cloned());
        drop(used);
        Ok(files)
    }

    /// `encore_entry_script_tags()` and `encore_entry_link_tags()`. `address`
    /// gives the address of a file.
    pub fn tags(
        &self,
        folder: &Path,
        address: impl Fn(&str) -> Outcome<String>,
        entry: &str,
        kind: Kind,
    ) -> Outcome<String> {
        let mut html = String::new();
        for file in self.files(folder, entry, kind)? {
            let address = address(&file)?;
            let (start, end) = kind.tag();
            html.push_str(start);
            html.push_str(&html_escape(&address));
            html.push('"');
            html.push_str(end);
            let mut used = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            used.addresses.push((kind, address));
        }
        Ok(html)
    }

    /// `PreLoadAssetsEventListener`: tells the browser in a header which
    /// files the page needs, the scripts first.
    pub fn add_links(&self, request: &mut Request) {
        let used = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let links = request.attributes().get("_links", Value::Null);
        let mut links =
            GenericLinkProvider::of(&links).unwrap_or_else(|| GenericLinkProvider::new(Vec::new()));
        for wanted in [Kind::Script, Kind::Style] {
            for (kind, address) in &used.addresses {
                if *kind == wanted {
                    let link = Link::new(Some(Link::REL_PRELOAD), address);
                    let link = link.with_attribute("as", kind.destination());
                    links = links.with_link(Arc::new(link));
                }
            }
        }
        drop(used);
        request.attributes_mut().set("_links", links.value());
    }
}

/// `htmlentities()` for an address.
fn html_escape(address: &str) -> String {
    let mut html = String::with_capacity(address.len());
    pulldown_cmark_escape::escape_html(&mut html, address).unwrap_or_default();
    html
}
