//! Which addresses the program reads for the embed of a page, and what it makes
//! of the answers, compared with PHP (`scripts/record/embed_answers.php`).

use std::cell::RefCell;

use bolt::embed::{Answer, Failure, Sites, about};
use encoding_rs::Encoding;
use nyholm_psr7::Psr17Factory;
use php2rs_compatibility_tools::value::Value as PhpValue;
use psr_http_factory::UriFactoryInterface as _;
use psr_http_message::Uri;
use rstest::rstest;
use serde_json::{Map, Value, json};

use crate::reference::to_json;

/// The sites with the recorded answers.
struct Recorded<'a> {
    pages: &'a Map<String, Value>,
    read: RefCell<Vec<String>>,
}

impl Sites for Recorded<'_> {
    fn get(&self, address: &Uri) -> Result<Answer, Failure> {
        let address = address.to_php_string().to_string_lossy().into_owned();
        let page = self.pages.get(&address).or_else(|| self.pages.get("*"));
        let text = |name: &str| page.and_then(|page| page.get(name)?.as_str());
        let mut read = self.read.borrow_mut();
        if !read.contains(&address) {
            read.push(address);
        }
        let location = text("location").map(|address| {
            let address = Psr17Factory.create_uri(address.as_bytes());
            address.map_err(Failure::Other)
        });
        let encoding = Encoding::for_label(text("encoding").unwrap_or("UTF-8").as_bytes());
        let body = encoding.unwrap().encode(text("body").unwrap_or_default());
        Ok(Answer {
            content_type: text("type").unwrap_or("text/html").to_owned(),
            location: location.transpose()?,
            body: body.0.into_owned(),
        })
    }
}

/// The recorded case with what the port does.
fn repeated(case: &Value) -> Value {
    let sites = Recorded {
        pages: case["pages"].as_object().unwrap(),
        read: RefCell::default(),
    };
    let data = about(&sites, case["address"].as_str().unwrap());
    let mut result = json!({
        "name": case["name"], "address": case["address"], "pages": case["pages"],
    });
    match data {
        Ok(data) => result["data"] = serde_json::from_str(&to_json(PhpValue::Array(data))).unwrap(),
        Err(error) => result["error"] = error.message.to_string_lossy().into(),
    }
    result["read"] = sites.read.into_inner().into();
    result
}

#[rstest]
#[case::known_pages("page")]
#[case::links_in_a_page("link")]
#[case::pages_that_lead_to_others("refresh")]
#[case::locations("location")]
#[case::encodings("encoding")]
#[case::answers("answer")]
fn embeds_are_the_same(#[case] group: &str) {
    let recorded: Vec<Value> = serde_json::from_str(include_str!("data/embeds.json")).unwrap();
    let is_in_group =
        |case: &Value| case["name"].as_str().unwrap().split(' ').next() == Some(group);
    let cases = recorded.iter().filter(|case| is_in_group(case));
    let different: Vec<[Value; 2]> = cases
        .map(|case| [case.clone(), repeated(case)])
        .filter(|[expected, actual]| expected != actual)
        .collect();
    assert_eq!(different, Vec::<[Value; 2]>::new());
}
