//! Compiles the templates of the extension.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::{env, fs};

use bolt_build::{Folder, compile_with};

#[path = "src/declarations.rs"]
mod declarations;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=templates");
    println!("cargo:rerun-if-changed=src/declarations.rs");
    let out = PathBuf::from(env::var("OUT_DIR")?);
    let templates = Folder {
        path: Path::new("templates"),
        prefixes: &["@reference-extension/"],
        skipped: &[],
    };
    let code = compile_with(&[templates], &[declarations::twig()])?;
    fs::write(out.join("templates.rs"), code)?;
    Ok(())
}
