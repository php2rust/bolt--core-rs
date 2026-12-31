//! The test content of a new site: the same records as in PHP
//! (`scripts/record/fixtures.php`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use bolt::doctrine;
use bolt::support::arr;
use php2rs_compatibility_tools::value::PhpArray;
use php2rs_doctrine_dbal::ParameterTypes;
use php2rs_doctrine_orm::exception::from_dbal;
use php2rs_doctrine_orm::run_now::run_now;
use rstest::{fixture, rstest};
use tempfile::TempDir;

/// The images of the recorded site. The names of the others start with
/// `stock/photo-`.
const IMAGES: [&str; 6] = [
    "kittens.jpg",
    "stock/photo-1.jpg",
    "stock/photo-2.jpg",
    "stock/photo-3.jpg",
    "stock/photo-4.jpg",
    "stock/photo-5.png",
];

struct NewSite(TempDir);

impl NewSite {
    fn database(&self) -> String {
        format!("sqlite:///{}/bolt.sqlite", self.0.path().display())
    }

    /// Runs a command of the site: its output without empty lines.
    fn run(&self, arguments: &[&str]) -> Vec<String> {
        let output = Command::new(env!("CARGO_BIN_EXE_bolt-site"))
            .args(arguments)
            .env("BOLT_PROJECT_FOLDER", self.0.path())
            .env("DATABASE_URL", self.database())
            .env("APP_ENV", "prod")
            .env("APP_SECRET", "example")
            .env("MAILER_DSN", "null://null")
            .output()
            .unwrap();
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(
            output.status.success(),
            "{text}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let lines = text.lines().filter(|line| !line.is_empty());
        lines.map(str::to_owned).collect()
    }

    fn rows(&self, query: &str) -> Vec<String> {
        let connection = doctrine::connect(&self.database()).unwrap();
        let (none, types) = (PhpArray::new(), ParameterTypes::new());
        let rows = run_now(async {
            let rows = connection.fetch_all_numeric(query, &none, &types).await;
            rows.map_err(|error| from_dbal(&error))
        });
        let rows = rows.unwrap();
        rows.iter()
            .map(|row| {
                let cells: Vec<String> = row.values().map(arr::text).collect();
                cells.join(" | ")
            })
            .collect()
    }
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for file in fs::read_dir(from).unwrap() {
        let file = file.unwrap();
        fs::copy(file.path(), to.join(file.file_name())).unwrap();
    }
}

#[fixture]
fn new_site() -> NewSite {
    let folder = tempfile::tempdir().unwrap();
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    copy(
        &repository.join("tests/sites/core/config/bolt"),
        &folder.path().join("config/bolt"),
    );
    fs::write(folder.path().join(".env"), "").unwrap();
    for image in IMAGES {
        let image = folder.path().join("public/files").join(image);
        fs::create_dir_all(image.parent().unwrap()).unwrap();
        fs::write(image, "").unwrap();
    }
    NewSite(folder)
}

#[rstest]
fn the_same_seed_gives_the_same_records(new_site: NewSite) {
    new_site.run(&["doctrine:schema:create", "-q"]);
    let mut made = new_site.run(&["doctrine:fixtures:load", "-n", "--group=without-images"]);
    made.extend(new_site.rows(include_str!("data/fixtures.sql")));
    let recorded: Vec<&str> = include_str!("data/fixtures.txt").lines().collect();
    assert_eq!(made, recorded);
}
