//! Port of `src/Controller/Backend/Async`: the answers for the scripts of the
//! control panel.

use symfony_http_kernel::controller_resolver::Class;

mod embed;
mod file_listing;
mod rich_text;
mod select_options;
mod upload;

pub(super) fn classes() -> impl Iterator<Item = Class> {
    let single = [
        embed::class(),
        file_listing::class(),
        select_options::class(),
        upload::class(),
    ];
    single.into_iter().chain(rich_text::classes())
}
