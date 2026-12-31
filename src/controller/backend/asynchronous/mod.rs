//! Port of `src/Controller/Backend/Async`: the answers for the scripts of the
//! control panel.

use symfony_http_kernel::controller_resolver::Class;

mod file_listing;

pub(super) fn classes() -> [Class; 1] {
    [file_listing::class()]
}
