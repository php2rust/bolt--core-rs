//! Port of `src/ReferenceWidget.php`: a card on the dashboard.

use bolt::entity::Outcome;
use bolt::widget::{Target, Widget, Zone};
use php2rs_compatibility_tools::value::PhpArray;
use twig::Environment;

/// The widget.
#[derive(Clone, Copy, Debug)]
pub struct ReferenceWidget;

impl Widget for ReferenceWidget {
    fn name(&self) -> &'static str {
        "AcmeCorp ReferenceWidget"
    }

    fn targets(&self) -> Vec<Target> {
        vec![Target::Template("dashboard_aside_top")]
    }

    fn zone(&self) -> Zone {
        Zone::Backend
    }

    fn priority(&self) -> i64 {
        200
    }

    fn lifetime(&self) -> Option<i64> {
        // Less than zero: the widget is made again for each page.
        Some(-1800)
    }

    fn render(&self, twig: &Environment, parameters: &PhpArray) -> Outcome<Option<String>> {
        let template = "@reference-extension/widget.html.twig";
        crate::extension().render_widget(twig, self.name(), template, parameters)
    }
}
