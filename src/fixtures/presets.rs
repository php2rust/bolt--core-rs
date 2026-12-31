//! The records that `ContentFixtures::getPresetRecords()` gives.

use std::path::Path;

use php2rs_compatibility_tools::value::{Key, PhpArray, Thrown, Value};
use symfony_yaml::Flags;

use crate::entity::Outcome;
use crate::support::arr;

/// Reads a list or a map that is a part of the program.
pub(super) fn parse(yaml: &str) -> Outcome<PhpArray> {
    let parsed = symfony_yaml::parse(yaml.as_bytes(), Flags::default());
    let parsed = parsed.map_err(|error| Thrown::new("RuntimeException", error.to_string(), 0))?;
    Ok(arr::cast(&parsed))
}

/// The records of each content type. `public` is the folder that can have the
/// theme that the last ones need.
pub(super) fn read(public: &Path) -> Outcome<PhpArray> {
    let mut presets = parse(include_str!("presets.yaml"))?;
    let names: Vec<Key> = presets.keys().cloned().collect();
    for records in names {
        let all = arr::part(&presets, &arr::key_text(&records));
        let kept = all.values().filter_map(|record| {
            let mut record = arr::cast(record);
            let file = record.remove(&"file".into());
            if file.is_some_and(|file| !public.join(arr::text(&file)).exists()) {
                return None;
            }
            if let Some(attachment) = arr::isset(&record, "attachment") {
                let mut attachment = arr::cast(attachment);
                attachment.insert("title", faker::sentence(4, true).into());
                record.insert("attachment", attachment.into());
            }
            Some(Value::from(record))
        });
        let kept = PhpArray::list(kept);
        presets.insert(records, kept.into());
    }
    Ok(presets)
}
