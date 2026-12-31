//! Port of `src/TemplateChooser.php`: the names of the templates that can
//! show a page, the best one first.

use php2rs_compatibility_tools::value::PhpArray;

use crate::configuration::Config;
use crate::entity::{Content, Outcome};
use crate::presentation::is_special;
use crate::site;
use crate::support::arr;

/// A list of names, without empty ones and without a second one that is equal.
#[derive(Default)]
struct Candidates(Vec<String>);

impl Candidates {
    fn push(&mut self, name: impl Into<String>) {
        let name = name.into();
        if !name.is_empty() && name != "0" && !self.0.contains(&name) {
            self.0.push(name);
        }
    }

    /// The setting of the theme, then the one of the site.
    fn push_setting(&mut self, config: &Config, name: &str) {
        self.push(config.text(&format!("theme/{name}")));
        self.push(config.text(&format!("general/{name}")));
    }
}

/// `forHomepage()` without a record.
pub fn for_homepage() -> Outcome<Vec<String>> {
    homepage().map(|candidates| candidates.0)
}

fn homepage() -> Outcome<Candidates> {
    let mut candidates = Candidates::default();
    candidates.push_setting(site::current()?.config(), "homepage_template");
    candidates.push("index.html.twig");
    candidates.push("index.twig");
    Ok(candidates)
}

/// `forLogin()`.
pub fn for_login() -> Outcome<Vec<String>> {
    let mut candidates = Candidates::default();
    candidates.push_setting(site::current()?.config(), "login_template");
    candidates.push("@bolt/security/login.html.twig");
    Ok(candidates.0)
}

/// A page with which a user gets another password.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetPage {
    /// `forResetPasswordRequest()`.
    Request,
    /// `forResetPasswordCheckEmail()`.
    CheckEmail,
    /// `forResetPasswordReset()`.
    Reset,
}

/// The templates of a [`ResetPage`].
pub fn for_reset_password(page: ResetPage) -> Outcome<Vec<String>> {
    let name = match page {
        ResetPage::Request => "request",
        ResetPage::CheckEmail => "check_email",
        ResetPage::Reset => "reset",
    };
    let mut candidates = Candidates::default();
    let setting = format!("reset_password_settings/{name}_template");
    candidates.push_setting(site::current()?.config(), &setting);
    candidates.push(format!("@bolt/reset_password/{name}.html.twig"));
    Ok(candidates.0)
}

/// `forRecord()`.
pub fn for_record(record: &Content) -> Outcome<Vec<String>> {
    let definition = record.definition()?.unwrap_or_default();
    let mut candidates = if is_special(record, "homepage")? {
        homepage()?
    } else {
        Candidates::default()
    };
    for (name, field) in &arr::isset(&definition, "fields").map_or_default(arr::cast) {
        let name = arr::key_text(name);
        if arr::text_of(&arr::cast(field), "type") == "templateselect"
            && let Some(field) = record.find_field(&name)?
        {
            candidates.push(field.text()?);
        }
    }
    candidates.push(arr::text_of(&definition, "record_template"));
    let slug = arr::text_of(&definition, "singular_slug");
    candidates.push(format!("{slug}.html.twig"));
    candidates.push(format!("{slug}.twig"));
    candidates.push_setting(site::current()?.config(), "record_template");
    candidates.push("record.html.twig");
    Ok(candidates.0)
}

/// `ContentExtension::isHomepageListing()`.
fn is_homepage_listing(definition: &PhpArray) -> Outcome<bool> {
    let setting = site::current()?.config().text("general/homepage");
    Ok(setting == arr::text_of(definition, "slug")
        || setting == arr::text_of(definition, "singular_slug"))
}

/// `forListing()`.
pub fn for_listing(definition: &PhpArray) -> Outcome<Vec<String>> {
    let mut candidates = if is_homepage_listing(definition)? {
        homepage()?
    } else {
        Candidates::default()
    };
    candidates.push(arr::text_of(definition, "listing_template"));
    let slug = arr::text_of(definition, "slug");
    candidates.push(format!("{slug}.html.twig"));
    candidates.push(format!("{slug}.twig"));
    candidates.push_setting(site::current()?.config(), "listing_template");
    candidates.push("listing.html.twig");
    Ok(candidates.0)
}

/// `forTaxonomy()`.
pub fn for_taxonomy(definition: &PhpArray) -> Outcome<Vec<String>> {
    let mut candidates = Candidates::default();
    candidates.push(arr::text_of(definition, "listing_template"));
    candidates.push_setting(site::current()?.config(), "listing_template");
    Ok(candidates.0)
}

/// `forSearch()`.
pub fn for_search() -> Outcome<Vec<String>> {
    let mut candidates = Candidates::default();
    let site = site::current()?;
    candidates.push_setting(site.config(), "search_results_template");
    candidates.push(site.config().text("general/listing_template"));
    Ok(candidates.0)
}
