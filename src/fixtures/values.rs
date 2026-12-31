//! The part of `src/DataFixtures/ContentFixtures.php` that makes the value of
//! a field.

use php2rs_compatibility_tools::date::gmdate;
use php2rs_compatibility_tools::value::{PhpArray, Value, php_array};
use symfony_finder::SplFileInfo;

use crate::entity::{Content, Outcome};
use crate::fixtures::{array_rand, fake_content, random_records};
use crate::support::{arr, json};

/// How many entries a list of files, images or data has.
const ENTRIES: usize = 4;

fn list(value: impl Into<Value>) -> PhpArray {
    PhpArray::list([value.into()])
}

/// `getFixtureFormatValues()`: replaces each `{format}` of Faker.
fn from_format(format: &str) -> String {
    let mut text = String::new();
    let mut rest = format;
    while let Some((before, after)) = rest.split_once('{') {
        text.push_str(before);
        let name = after.split_once('}').filter(|(name, _)| {
            let mut letters = name.chars();
            !name.is_empty()
                && letters.all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
        });
        rest = if let Some((name, end)) = name {
            text.push_str(&faker::format(name).unwrap_or_else(|| "(unknown)".to_owned()));
            end
        } else {
            text.push('{');
            after
        };
    }
    text.push_str(rest);
    text
}

/// An image or a file with a text.
fn file(images: &[SplFileInfo], label: &str) -> Outcome<PhpArray> {
    let filename = random_records::image(images)?;
    let text = faker::sentence(4, true);
    Ok(php_array!["filename" => filename, label => text, "media" => ""])
}

fn files(images: &[SplFileInfo], label: &str) -> Outcome<PhpArray> {
    let files = (0..ENTRIES).map(|_| file(images, label).map(Value::from));
    files.collect::<Outcome<Vec<_>>>().map(PhpArray::list)
}

/// The slug from the fields in `uses`, or from a sentence.
fn slug(definition: &PhpArray, content: &Content) -> Outcome<String> {
    let Some(uses) = arr::isset(definition, "uses") else {
        return Ok(faker::sentence(3, true));
    };
    let mut text = String::new();
    for name in arr::cast(uses).values().map(arr::text) {
        if content.has_field(&name)? {
            text.push_str(&arr::text(&content.field_value(&name)?));
        }
    }
    Ok(text)
}

fn seo() -> PhpArray {
    let title = faker::sentence(4, true);
    let description = faker::sentence(120, true);
    php_array![
        "keywords" => "",
        "shortlink" => "",
        "canonical" => "",
        "robots" => "",
        "og" => "",
        "title" => title,
        "description" => description,
    ]
}

fn place() -> PhpArray {
    let latitude = faker::latitude();
    let longitude = faker::longitude();
    php_array![
        "selected" => "latlong",
        "zoom" => "7",
        "search" => "",
        "lat" => latitude,
        "long" => longitude,
    ]
}

/// The key of one of the values of a select. When the values are records, it is
/// too early to choose one.
fn choice(definition: &PhpArray) -> PhpArray {
    let Some(Value::Array(values)) = arr::isset(definition, "values") else {
        return PhpArray::new();
    };
    let keys: Vec<usize> = (0..values.len()).collect();
    let chosen = array_rand::one(&keys).and_then(|entry| values.keys().nth(entry));
    chosen.map_or_default(|key| list(key.clone()))
}

/// `getValuesForFieldType()`.
pub(super) fn of_type(
    definition: &PhpArray,
    content: &Content,
    images: &[SplFileInfo],
) -> Outcome<PhpArray> {
    if let Some(format) = arr::isset(definition, "fixture_format") {
        return Ok(list(from_format(&arr::text(format))));
    }
    Ok(match arr::text_of(definition, "type").as_str() {
        "html" | "redactor" => list(fake_content::html(4)),
        "article" => list(fake_content::html(12)),
        "markdown" => list(fake_content::markdown(4)),
        "textarea" => list(faker::paragraphs(3).join("\n\n")),
        "image" => file(images, "alt")?,
        "file" => file(images, "title")?,
        "slug" => list(slug(definition, content)?),
        "text" => {
            let name = arr::text_of(definition, "slug");
            let is_title = ["title", "heading"].contains(&name.as_str());
            list(faker::sentence(if is_title { 3 } else { 7 }, true))
        }
        "email" => list(faker::email()),
        "templateselect" => PhpArray::new(),
        "select" => choice(definition),
        "date" | "datetime" => list(gmdate("c", faker::date_time())),
        "number" => list(faker::number_between(-100, 1000).to_string()),
        "checkbox" => list(faker::boolean(50)),
        "data" => {
            let mut data = PhpArray::new();
            for _ in 0..ENTRIES {
                let name = faker::sentence(1, true);
                data.insert(name.as_str(), faker::sentence(4, true).into());
            }
            data
        }
        "imagelist" => files(images, "alt")?,
        "filelist" => files(images, "title")?,
        "geolocation" => list(json::encoded(&place().into())),
        "seo" => list(json::encoded(&seo().into())),
        _ => list(faker::sentence(6, true)),
    })
}
