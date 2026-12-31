//! Compares the values with those that `scripts/record/faker.php` recorded
//! with PHP, for the same seed.

use rstest::rstest;
use serde_json::Value;

const VALUES: &str = include_str!("data/values.json");
const SEED: i64 = 87_654;

/// The recorded values of a call.
fn recorded(call: &Value) -> Vec<String> {
    let all: Vec<Value> = serde_json::from_str(VALUES).expect("correct JSON");
    let found = all.iter().find(|each| each["call"] == *call);
    let values = found.expect("a recorded call")["values"].as_array();
    let values = values.expect("a list").iter();
    values
        .map(|value| value.as_str().unwrap_or_default().to_owned())
        .collect()
}

fn made(mut next: impl FnMut() -> String) -> Vec<String> {
    faker::seed(SEED);
    (0..40).map(|_| next()).collect()
}

#[rstest]
fn formats(
    #[values(
        "name",
        "firstName",
        "lastName",
        "title",
        "suffix",
        "jobTitle",
        "company",
        "companySuffix",
        "catchPhrase",
        "bs",
        "email",
        "safeEmail",
        "freeEmailDomain",
        "userName",
        "domainName",
        "url",
        "slug",
        "word",
        "sentence",
        "paragraph",
        "text",
        "city",
        "streetName",
        "streetAddress",
        "address",
        "secondaryAddress",
        "postcode",
        "state",
        "stateAbbr",
        "country",
        "buildingNumber",
        "latitude",
        "longitude",
        "randomDigit",
        "randomDigitNotNull",
        "boolean"
    )]
    name: &str,
) {
    let made = made(|| faker::format(name).expect("a format of the port"));
    assert_eq!(made, recorded(&serde_json::json!([name])));
}

#[rstest]
#[case::sentence(r#"["sentence", 4, true]"#, || faker::sentence(4, true))]
#[case::fixed_sentence(r#"["sentence", 3, false]"#, || faker::sentence(3, false))]
#[case::no_sentence(r#"["sentence", 0]"#, || faker::sentence(0, true))]
#[case::paragraph(r#"["paragraph", 3]"#, || faker::paragraph(3, true))]
#[case::fixed_paragraph(r#"["paragraph", 2, false]"#, || faker::paragraph(2, false))]
#[case::paragraphs(r#"["paragraphs", 3, true]"#, || faker::paragraphs(3).join("\n\n"))]
#[case::sentences(r#"["sentences", 2, true]"#, || faker::sentences(2).join(" "))]
#[case::words(r#"["words", 5, true]"#, || faker::words(5).join(" "))]
#[case::long_text(r#"["text", 200]"#, || faker::text(200))]
#[case::short_text(r#"["text", 60]"#, || faker::text(60))]
#[case::words_as_text(r#"["text", 20]"#, || faker::text(20))]
#[case::float(r#"["randomFloat", 6, -90, 90]"#, || faker::random_float(6, -90.0, 90.0).to_string())]
#[case::short_float(r#"["randomFloat", 2, 0, 10]"#, || faker::random_float(2, 0.0, 10.0).to_string())]
#[case::number(r#"["numberBetween", -100, 1000]"#, || faker::number_between(-100, 1000).to_string())]
#[case::time(r#"["dateTimeBetween", "@0", "@1000000"]"#, || faker::date_time_between("@0", "@1000000").to_string())]
fn calls(#[case] call: &str, #[case] next: fn() -> String) {
    let call = serde_json::from_str(call).expect("correct JSON");
    assert_eq!(made(next), recorded(&call));
}
