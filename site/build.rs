//! Compiles the templates of the theme and the translations of the site.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::{env, fs};

use bolt_build::{Folder, compile, translations};

/// The theme of the site: `theme` in `config/bolt/config.yaml`.
const THEME: &str = "public/theme/base-2021";
/// This one needs the extension `bolt/forms`.
const SKIPPED: &[&str] = &["partials/_contact_form_extension.twig"];
const TRANSLATIONS: &str = "translations";

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed={THEME}");
    let out = PathBuf::from(env::var("OUT_DIR")?);
    let theme = Folder {
        path: Path::new(THEME),
        prefixes: &["", "@theme/"],
        skipped: SKIPPED,
    };
    fs::write(out.join("theme.rs"), compile(&[theme])?)?;
    let texts = Path::new(TRANSLATIONS);
    let messages = if texts.exists() {
        println!("cargo:rerun-if-changed={TRANSLATIONS}");
        translations(&[texts])?
    } else {
        translations(&[])?
    };
    fs::write(out.join("translations.json"), messages)?;
    Ok(())
}
