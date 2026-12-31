//! The configuration files, compared with what PHP makes of them
//! (`scripts/record/configuration.php`).

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use bolt::configuration::{Config, SiteOptions, size_to_bytes};
use php2rs_compatibility_tools::value::{Value, json};
use rstest::{fixture, rstest};

const LOCALES: &str = "en|nl|es|fr|de|pl|it|hu|pt_BR|ja|nb|nn|nl_NL|nl_BE|is|ru|cs|bg";

pub fn options(site: &str) -> SiteOptions {
    SiteOptions {
        project: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/sites")
            .join(site),
        public_folder: "public".to_owned(),
        default_locale: "en".to_owned(),
        locales: LOCALES.to_owned(),
        environment: BTreeMap::from([("APP_SECRET".to_owned(), "from .env".to_owned())]),
    }
}

/// The text of the recorded file for a site.
fn recorded(site: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/configuration")
        .join(format!("{site}.json"));
    fs::read_to_string(path).unwrap()
}

fn to_json(value: &Value) -> String {
    let flags =
        json::JSON_UNESCAPED_UNICODE | json::JSON_UNESCAPED_SLASHES | json::JSON_PRETTY_PRINT;
    format!(
        "{}\n",
        json::encode(value, flags, 512).unwrap().json.unwrap()
    )
}

#[rstest]
#[case::project("project")]
#[case::core("core")]
#[case::edge("edge")]
#[case::forms("forms")]
fn configuration_is_the_same_as_in_php(#[case] site: &str) {
    let config = Config::load(&options(site)).unwrap();

    assert_eq!(to_json(&config.data().clone().into()), recorded(site));
}

#[rstest]
#[case::forbidden_locale("forbidden-locale")]
#[case::field_without_type("field-without-type")]
#[case::without_name("without-name")]
#[case::without_singular_name("without-singular-name")]
#[case::without_fields("without-fields")]
fn wrong_configuration_has_the_message_of_php(#[case] site: &str) {
    let error = Config::load(&options(site)).unwrap_err().to_string();
    let recorded: BTreeMap<String, String> = serde_json::from_str(&recorded(site)).unwrap();

    assert_eq!(error, recorded["error"]);
}

#[fixture]
fn project() -> Config {
    Config::load(&options("project")).unwrap()
}

#[rstest]
#[case::by_slug("entries", Some("entries"))]
#[case::by_singular_slug(" entry ", Some("entries"))]
#[case::by_name("Entries", Some("entries"))]
#[case::unknown("nothing", None)]
fn content_type_has_several_names(project: Config, #[case] name: &str, #[case] slug: Option<&str>) {
    let found = project
        .content_type(name)
        .and_then(|content_type| content_type.get_bytes(b"slug").cloned());

    assert_eq!(found, slug.map(Value::from));
}

#[rstest]
#[case::from_the_environment("general/secret", Some(Value::from("from .env")))]
#[case::empty_default("general/canonical", None)]
#[case::nested("contenttypes/pages/fields/title/type", Some(Value::from("text")))]
#[case::missing("general/nothing/below", None)]
fn setting_has_a_path(project: Config, #[case] path: &str, #[case] expected: Option<Value>) {
    assert_eq!(project.get(path), expected);
}

#[rstest]
#[case::theme("theme", "/public/theme/base-2021")]
#[case::files("files", "/public/files")]
#[case::database("database", "/var/data")]
#[case::with_a_folder("%config%/bolt", "/config/bolt")]
fn folder_has_a_path(project: Config, #[case] name: &str, #[case] expected: &str) {
    let site = options("project").project;

    assert_eq!(
        project.paths().resolve(name).unwrap(),
        format!("{}{expected}", site.display())
    );
}

#[rstest]
#[case::megabytes("8M", 8_388_608)]
#[case::small_letter("2k", 2_048)]
#[case::bytes("100", 100)]
fn size_has_a_unit(#[case] size: &str, #[case] bytes: i64) {
    assert_eq!(size_to_bytes(size), bytes);
}
