//! Compiles the templates of Bolt, those of the tests, and the translations.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::{env, fs};

use bolt_build::{Folder, compile, core_translations};

fn main() -> Result<(), Box<dyn Error>> {
    for folder in ["templates", "translations", "tests/templates"] {
        println!("cargo:rerun-if-changed={folder}");
    }
    let out = PathBuf::from(env::var("OUT_DIR")?);
    let core = Folder {
        path: Path::new("templates"),
        prefixes: &["", "@bolt/"],
        skipped: &[],
    };
    fs::write(out.join("templates.rs"), compile(&[core])?)?;
    let tests = Folder {
        path: Path::new("tests/templates"),
        prefixes: &["tests/"],
        skipped: &[],
    };
    if tests.path.exists() {
        fs::write(out.join("test_templates.rs"), compile(&[tests])?)?;
    }
    let messages = core_translations(Path::new("translations"))?;
    fs::write(out.join("translations.json"), messages)?;
    Ok(())
}
