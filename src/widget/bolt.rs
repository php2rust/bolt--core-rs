//! The widgets of Bolt itself.

use php2rs_compatibility_tools::value::{PhpArray, Value};
use symfony_http_foundation::response::Response;
use twig::Environment;
use twig::runtime::Context;

use crate::entity::Outcome;
use crate::site;
use crate::widget::{Target, Widget, Zone};

/// `SnippetWidget`: a fixed text.
#[derive(Clone, Debug)]
pub struct Snippet {
    /// The HTML.
    pub html: String,
    /// The name.
    pub name: String,
    /// The place.
    pub target: Target,
    /// The part of the site.
    pub zone: Zone,
}

impl Widget for Snippet {
    fn name(&self) -> &str {
        &self.name
    }

    fn targets(&self) -> Vec<Target> {
        vec![self.target.clone()]
    }

    fn zone(&self) -> Zone {
        self.zone
    }

    fn render(&self, _twig: &Environment, _parameters: &PhpArray) -> Outcome<Option<String>> {
        Ok(Some(self.html.clone()))
    }
}

/// `BoltHeaderWidget` and `FlocOptOutHeader`: a header of the response.
#[derive(Clone, Copy, Debug)]
pub struct Header {
    /// The name of the widget.
    pub name: &'static str,
    /// The name in the response.
    pub key: &'static str,
    /// The value.
    pub value: &'static str,
}

impl Header {
    /// `BoltHeaderWidget`.
    pub const BOLT: Self = Self {
        name: "Bolt Header Widget",
        key: "X-Powered-By",
        value: "Bolt",
    };

    /// `FlocOptOutHeader`.
    pub const FLOC: Self = Self {
        name: "FLoC Opt-Out Header",
        key: "permissions-policy",
        value: "interest-cohort=()",
    };
}

impl Widget for Header {
    fn name(&self) -> &str {
        self.name
    }

    fn targets(&self) -> Vec<Target> {
        vec![Target::Nowhere]
    }

    fn render(&self, _twig: &Environment, _parameters: &PhpArray) -> Outcome<Option<String>> {
        Ok(None)
    }

    fn change_response(&self, response: &mut Response) -> Outcome<()> {
        let headers = response.headers_mut();
        headers
            .set(self.key.as_bytes(), self.value, false)
            .map_err(|error| super::thrown(&error))
    }
}

/// Renders the template of a widget.
pub(crate) fn render(
    twig: &Environment,
    template: &str,
    context: Context,
) -> Outcome<Option<String>> {
    let html = twig
        .render(template.as_bytes(), context)
        .map_err(|error| symfony_twig_bridge::service::thrown(&error))?;
    Ok(Some(String::from_utf8_lossy(&html).into_owned()))
}

/// `CanonicalLinkWidget`: `<link rel="canonical">`.
#[derive(Clone, Copy, Debug)]
pub struct Canonical;

impl Widget for Canonical {
    fn name(&self) -> &'static str {
        "Canonical Link"
    }

    fn targets(&self) -> Vec<Target> {
        vec![Target::EndOfHead]
    }

    fn priority(&self) -> i64 {
        200
    }

    fn render(&self, twig: &Environment, _parameters: &PhpArray) -> Outcome<Option<String>> {
        let site = site::current()?;
        let services = site.services()?;
        let config = site.config();
        let canonical = if config.is_on("general/relative_canonical_url") {
            services.canonical_path()?
        } else {
            services.canonical(None)?
        };
        let mut template = config.text("general/canonical_template");
        if template.is_empty() {
            "@bolt/widget/canonical.html.twig".clone_into(&mut template);
        }
        let mut context = Context::new();
        context.insert("canonical", canonical.map_or(Value::Null, Value::from));
        render(twig, &template, context)
    }
}

/// `MaintenanceModeWidget`: tells an editor that visitors cannot see the site.
#[derive(Clone, Copy, Debug)]
pub struct MaintenanceMode;

impl Widget for MaintenanceMode {
    fn name(&self) -> &'static str {
        "Maintenance Mode"
    }

    fn targets(&self) -> Vec<Target> {
        vec![Target::StartOfBody]
    }

    fn priority(&self) -> i64 {
        300
    }

    fn render(&self, twig: &Environment, _parameters: &PhpArray) -> Outcome<Option<String>> {
        render(twig, "@bolt/widget/maintenance_mode.twig", Context::new())
    }
}
