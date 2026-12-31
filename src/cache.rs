//! The caches on the disk: `ClearCacheController::clearcache()` and
//! `src/Cache/ThumbnailCacheClearer.php`.

use std::fs;
use std::path::Path;

use symfony_filesystem::{Error, Filesystem};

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
