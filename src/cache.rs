//! The caches on the disk: `ClearCacheController::clearcache()` and
//! `src/Cache/ThumbnailCacheClearer.php`.

use std::fs;
use std::path::Path;

use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use symfony_cache::FilesystemAdapter;
use symfony_cache_contracts::CacheInterface;
use symfony_filesystem::{Error, Filesystem};

use crate::controller::throwable;
use crate::entity::Outcome;

/// Removes the caches as `cache:clear` does: under another name first, so that
/// another request never sees a half of them.
pub fn clear(folder: &Path) -> Result<(), Error> {
    let old = folder.with_extension("old");
    let (folder, old) = (folder.to_string_lossy(), old.to_string_lossy());
    let (folder, old) = (folder.as_bytes(), old.as_bytes());
    Filesystem.remove(&[old])?;
    if Filesystem.exists(&[folder])? {
        Filesystem.rename(folder, old, false)?;
    }
    Filesystem.mkdir(folder, 0o777)?;
    Filesystem.remove(&[old])
}

/// `ThumbnailCacheClearer::run()`: removes the folders of the thumbnails.
/// Gives whether it could remove all.
pub fn clear_thumbnails(folder: &Path) -> bool {
    // Without the folder there is nothing to remove.
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let folders = entries
        .map(|entry| entry.path())
        .filter(|path| path.is_dir());
    let kept = folders.filter(|path| {
        let path = path.to_string_lossy();
        Filesystem.remove(&[path.as_bytes()]).is_err()
    });
    // `count()` goes on after a folder that stays.
    kept.count() == 0
}

/// `CacheInterface::get()`: the value in the cache, which `make` gives when
/// there is none or when it is older than `lifetime` seconds.
pub fn remembered(
    pool: &FilesystemAdapter,
    key: &str,
    lifetime: i64,
    make: impl Fn() -> Outcome<Value>,
) -> Outcome<Value> {
    pool.get(
        key.as_bytes(),
        &mut |item, _| {
            item.expires_after_value(&lifetime.into())?;
            make().map_err(throwable)
        },
        None,
        &mut PhpArray::new(),
    )
    .map_err(|error| Thrown::new("RuntimeException", error.to_string(), 0))
}
