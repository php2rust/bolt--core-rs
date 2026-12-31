//! Port of the extension `bolt/weatherwidget`: the weather, on the dashboard.

use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpArray, Value};
use twig::Environment;
use twig::runtime::Context;

use crate::entity::Outcome;
use crate::extension::fetch::fetch;
use crate::extension::{Extension, Package};
use crate::site;
use crate::support::arr;
use crate::widget::{Target, Widget, Zone, boxed, render};

const NAME: &str = "Weather Widget";
/// For how many seconds the widget stays in the cache.
const LIFETIME: i64 = 1800;
/// The number of parts in an answer.
const PARTS: usize = 10;

/// `Bolt\WeatherWidget\Extension`.
pub fn extension() -> Extension {
    Extension {
        package: Some(Package {
            name: "bolt/weatherwidget".to_owned(),
            description: "🌤 A simple Dashboard Widget that displays the current weather. So you \
                          don't actually need to go outside or open the curtains."
                .to_owned(),
            authors: ["Bolt developers", "Bob den Otter"]
                .map(str::to_owned)
                .to_vec(),
            version: "3.0.0".to_owned(),
            source: "https://github.com/bolt/weatherwidget.git".to_owned(),
            dependencies: Vec::new(),
        }),
        class: "Bolt\\WeatherWidget\\Extension".to_owned(),
        name: "Dashboard Weather Widget".to_owned(),
        default_config: Some(include_str!("weather.yaml")),
        menu: None,
        widget: Some(|| Arc::new(Weather)),
        install: None,
    }
}

/// `WeatherWidget`.
#[derive(Clone, Copy, Debug)]
struct Weather;

/// `getWeather()`: the parts of the answer, `None` without weather.
fn weather() -> Outcome<Option<PhpArray>> {
    let site = site::current()?;
    let settings = extension().config(site.config())?;
    let place = arr::text_of(&settings, "location");
    let url = format!("https://wttr.in/{place}?format=%c|%C|%h|%t|%w|%l|%m|%M|%p|%P");
    let answer = fetch(site.config(), &url, None).unwrap_or_default();
    let parts = answer.trim().split('|').map(Value::from);
    let parts = PhpArray::list(parts);
    Ok((parts.len() == PARTS).then_some(parts))
}

impl Widget for Weather {
    fn name(&self) -> &'static str {
        NAME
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
        Some(LIFETIME)
    }

    fn render(&self, twig: &Environment, _parameters: &PhpArray) -> Outcome<Option<String>> {
        let Some(weather) = weather()? else {
            return Ok(None);
        };
        let mut context = Context::new();
        context.insert("weather", weather.into());
        let html = render(twig, "@weather-widget/weather.html.twig", context)?;
        Ok(html.map(|html| boxed(NAME, &html)))
    }
}
