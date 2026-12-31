//! Port of `extractJSON()` and `extractXML()` in `src/OEmbed.php` of
//! `embed/embed`.

use php2rs_compatibility_tools::value::path::pathinfo_extension;
use php2rs_compatibility_tools::value::vars::parse_str;
use php2rs_compatibility_tools::value::{PhpArray, Value};
use psr_http_message::Uri;
use xml::reader::{EventReader, XmlEvent};

use crate::support::{arr, json};

/// The data in an answer. It is empty when the answer has another form.
pub fn read(address: &Uri, body: &[u8]) -> PhpArray {
    if is_xml(address) {
        return from_xml(body).unwrap_or_default();
    }
    match json::decode_any(body) {
        Some(Value::Array(data)) => data,
        _ => PhpArray::new(),
    }
}

fn is_xml(address: &Uri) -> bool {
    let path = address.get_path();
    let query = parse_str(address.get_query().as_bytes());
    let format = query
        .get(&"format".into())
        .map(arr::text)
        .unwrap_or_default();
    pathinfo_extension(path.as_bytes()).eq_ignore_ascii_case(b"xml")
        || format.eq_ignore_ascii_case("xml")
}

/// The texts of the elements in the first element, `None` when it is not XML.
fn from_xml(body: &[u8]) -> Option<PhpArray> {
    let mut data = PhpArray::new();
    let mut depth = 0_usize;
    let mut value = String::new();
    for event in EventReader::new(body) {
        match event.ok()? {
            XmlEvent::StartElement { .. } => {
                depth += 1;
                if depth == 2 {
                    value.clear();
                }
            }
            XmlEvent::Characters(text) | XmlEvent::CData(text) | XmlEvent::Whitespace(text)
                if depth == 2 =>
            {
                value.push_str(&text);
            }
            XmlEvent::EndElement { name } => {
                if depth == 2 {
                    data.insert(name.local_name.as_str(), Value::from(value.trim()));
                }
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
    }
    Some(data)
}
