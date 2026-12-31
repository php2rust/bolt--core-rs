//! What the pages of the administration do with files, compared with PHP
//! (`scripts/record/administration.php`).

use std::fs;
use std::path::PathBuf;

use bolt::files::media::drawing_size;
use bolt::image::Picture;
use bolt::translations::files::{Folder, Message};
use image::{ImageFormat, Rgba, RgbaImage};
use php2rs_compatibility_tools::hash::{Output, hash};
use php2rs_compatibility_tools::value::PhpArray;
use rstest::rstest;
use serde_json::{Map, Value, json};

use crate::reference::to_json;

/// The picture that the recorder makes too, as a PNG file.
fn picture(width: u32, height: u32) -> Vec<u8> {
    let byte = |number: u32| u8::try_from(number).unwrap();
    let image = RgbaImage::from_fn(width, height, |x, y| {
        let alpha = if x + y < 20 { 0 } else { 255 };
        let colours = [x * 255 / width, y * 255 / height, x * y % 256, alpha];
        Rgba(colours.map(byte))
    });
    let mut file = std::io::Cursor::new(Vec::new());
    image.write_to(&mut file, ImageFormat::Png).unwrap();
    file.into_inner()
}

/// The size and the colours of a smaller copy.
fn copy(case: &Value) -> Value {
    let side = |name: &str, index: usize| u32::try_from(case[name][index].as_u64().unwrap());
    let original = picture(side("original", 0).unwrap(), side("original", 1).unwrap());
    let mut picture = Picture::read(&original).unwrap();
    let [width, height] = ["width", "height"].map(|name| case[name].as_i64().unwrap());
    let fit = case["fit"].as_str().unwrap();
    picture.resize(width, height, fit).unwrap();
    let image = picture.images().next().unwrap();
    let pixels: Vec<u8> = image
        .pixels()
        .flat_map(|pixel| {
            let [red, green, blue, alpha] = pixel.0;
            if alpha == 0 {
                [0; 3]
            } else {
                [red, green, blue]
            }
        })
        .collect();
    let mut copy = case.clone();
    copy["size"] = json!([image.width(), image.height()]);
    let sum = hash(b"md5", &pixels, Output::Hex).unwrap();
    copy["pixels"] = sum.to_string_lossy().into();
    copy
}

#[rstest]
#[case::contain("contain")]
#[case::max("max")]
#[case::fill("fill")]
#[case::stretch("stretch")]
#[case::crop("crop")]
#[case::crop_at_a_corner("crop-top-left")]
#[case::crop_at_a_point("crop-25-75")]
#[case::crop_and_zoom("crop-25-75-2")]
#[case::another_word("other")]
fn smaller_images_have_the_same_pixels(#[case] fit: &str) {
    let recorded = include_str!("data/administration/thumbnails.json");
    let mut recorded: Vec<Value> = serde_json::from_str(recorded).unwrap();
    recorded.retain(|case| case["fit"] == fit);
    let copies: Vec<Value> = recorded.iter().map(copy).collect();
    assert_eq!(copies, recorded);
}

#[rstest]
fn drawings_have_the_same_size() {
    let recorded = include_str!("data/administration/drawings.json");
    let recorded: Vec<Value> = serde_json::from_str(recorded).unwrap();
    let sizes: Vec<Value> = recorded
        .iter()
        .map(|case| {
            let size = drawing_size(case["contents"].as_str().unwrap().as_bytes());
            json!({ "contents": case["contents"], "size": size })
        })
        .collect();
    assert_eq!(sizes, recorded);
}

/// A project with translations, which goes away at the end of the test.
struct Project {
    path: PathBuf,
    files: Map<String, Value>,
}

impl Project {
    fn new(name: &str, files: &Value) -> Self {
        let path = std::env::temp_dir().join(format!("bolt-{name}-{}", std::process::id()));
        let project = Self {
            path,
            files: files.as_object().unwrap().clone(),
        };
        project.reset();
        project
    }

    fn reset(&self) {
        drop(fs::remove_dir_all(&self.path));
        let folder = self.path.join("translations");
        fs::create_dir_all(&folder).unwrap();
        for (name, contents) in &self.files {
            fs::write(folder.join(name), contents.as_str().unwrap()).unwrap();
        }
    }

    /// The names of the files that are not as they were.
    fn changed(&self) -> Vec<String> {
        let files = Folder::of(&self.path).files().into_iter();
        files
            .filter_map(|file| {
                let name = file.path.file_name()?.to_str()?.to_owned();
                let contents = fs::read_to_string(&file.path).ok()?;
                let is_changed = self.files.get(&name) != Some(&contents.into());
                is_changed.then_some(name)
            })
            .collect()
    }

    /// The recorded case with what the port does.
    fn repeated(&self, case: &Value) -> Value {
        self.reset();
        let folder = Folder::of(&self.path);
        let [locale, key, text] =
            ["locale", "key", "text"].map(|name| case[name].as_str().unwrap());
        let message = Message {
            locale,
            domain: "shop",
            key,
            text,
        };
        let changed = match case["change"].as_str().unwrap() {
            "create" => folder.create(&message),
            "update" => folder.update(&message),
            _ => folder.delete(&message),
        };
        changed.unwrap();
        let catalogue = folder.catalogue(locale).unwrap();
        let read = |value: PhpArray| -> Value { serde_json::from_str(&to_json(value)).unwrap() };
        let mut result = case.clone();
        result["changed"] = self.changed().into();
        result["messages"] = read(catalogue.all(Some(b"shop")));
        let notes = catalogue.get_metadata(b"cart", b"shop");
        let notes: Value = serde_json::from_str(&to_json(notes)).unwrap();
        result["notes"] = notes.get("notes").cloned().unwrap_or_default();
        result
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.path));
    }
}

#[rstest]
#[case::xliff("en")]
#[case::yaml("de")]
#[case::json("fr")]
#[case::po("it")]
#[case::csv("pl")]
#[case::ini("es")]
#[case::xliff_for_icu("cs")]
#[case::no_file("hu")]
fn translations_change_as_in_php(#[case] locale: &str) {
    let recorded = include_str!("data/administration/translations.json");
    let recorded: Value = serde_json::from_str(recorded).unwrap();
    let project = Project::new(locale, &recorded["files"]);
    let cases = recorded["cases"].as_array().unwrap().iter();
    let cases: Vec<&Value> = cases.filter(|case| case["locale"] == locale).collect();
    let results: Vec<Value> = cases.iter().map(|case| project.repeated(case)).collect();
    assert_eq!(results.iter().collect::<Vec<_>>(), cases);
}
