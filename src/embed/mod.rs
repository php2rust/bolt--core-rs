//! Port of the part of `embed/embed` 4 that Bolt uses: the data that a site
//! gives for the embed of one of its pages (<https://oembed.com>). It is
//! `src/OEmbed.php` with `src/Embed.php` and `src/Http/Crawler.php`.

mod answer;
mod page;
mod provider;

use nyholm_psr7::Psr17Factory;
use php2rs_compatibility_tools::value::html::htmlspecialchars;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use psr_http_client::ClientInterface as _;
use psr_http_factory::{RequestFactoryInterface as _, UriFactoryInterface as _};
use psr_http_message::{HeaderValue, MessageInterface as _, Uri};
use symfony_http_client::HttpClient;
use symfony_http_client::native_http_client::NativeHttpClient;
use symfony_http_client::no_private_network_http_client::NoPrivateNetworkHttpClient;
use symfony_http_client::psr18_client::{Psr18Client, Psr18Exception};

use crate::address::{self, Host};
use crate::embed::page::Page;
use crate::entity::Outcome;
use crate::support::arr;

/// The headers of each request, those of a browser.
const HEADERS: [(&str, &str); 2] = [
    (
        "User-Agent",
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:73.0) Gecko/20100101 Firefox/73.0",
    ),
    ("Cache-Control", "max-age=0"),
];

/// An answer of another site.
#[derive(Default)]
pub struct Answer {
    pub content_type: String,
    /// The address that the site gives for the contents.
    pub location: Option<Uri>,
    pub body: Vec<u8>,
}

/// Why there is no answer.
pub enum Failure {
    /// `BlockedRequestException`: the address is not one for this program.
    Blocked(Thrown),
    /// Any other error.
    Other(Thrown),
}

impl From<Failure> for Thrown {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Blocked(error) | Failure::Other(error) => error,
        }
    }
}

/// The sites that the program can read.
pub trait Sites {
    /// Reads an address.
    ///
    /// # Errors
    ///
    /// When the address is not one for this program, or when there is no
    /// answer.
    fn get(&self, address: &Uri) -> Result<Answer, Failure>;
}

/// `Crawler`: reads the addresses of other sites. The client looks at each
/// address again when it connects, also after a redirect.
pub struct Crawler {
    client: Psr18Client<NoPrivateNetworkHttpClient<NativeHttpClient>>,
}

/// `$crawler->createUri()`.
fn uri(address: &[u8]) -> Outcome<Uri> {
    Psr17Factory.create_uri(address)
}

impl Crawler {
    /// `new Crawler()`.
    ///
    /// # Errors
    ///
    /// When there is no client.
    pub fn new() -> Outcome<Self> {
        let client = HttpClient::create(PhpArray::new(), 6, 50);
        let client = client.map_err(|error| error.to_thrown())?;
        let client = NoPrivateNetworkHttpClient::new(client, None, &[]);
        let client = Psr18Client::new(client);
        Ok(Self { client })
    }
}

impl Sites for Crawler {
    fn get(&self, address: &Uri) -> Result<Answer, Failure> {
        look_up(address)?;
        let request = Psr17Factory.create_request(b"GET", address.clone().into());
        let mut request = request.map_err(Failure::Other)?;
        for (name, value) in HEADERS {
            let value = HeaderValue::One(value.into());
            request = request
                .with_header(name.as_bytes(), value)
                .map_err(Failure::Other)?;
        }
        let response = self.client.send_request(&request).map_err(|error| {
            let message = match &error {
                Psr18Exception::Network(error) => error.message(),
                Psr18Exception::Request(error) => error.message(),
                Psr18Exception::Other(error) => error.message(),
            };
            Failure::Other(Thrown::new("RuntimeException", message.clone(), 0))
        })?;
        let header = |name: &[u8]| {
            let line = response.get_header_line(name);
            line.to_string_lossy().into_owned()
        };
        let location = Some(header(b"Content-Location")).filter(|location| !location.is_empty());
        let location = location
            .map(|location| uri(location.as_bytes()))
            .transpose();
        let body = response.get_body().to_php_string();
        Ok(Answer {
            content_type: header(b"Content-Type"),
            location: location.map_err(Failure::Other)?,
            body: body.map_err(Failure::Other)?.as_bytes().to_vec(),
        })
    }
}

fn blocked<T>(message: &str) -> Result<T, Failure> {
    let error = Thrown::new("Embed\\Http\\BlockedRequestException", message, 0);
    Err(Failure::Blocked(error))
}

/// `Crawler::sendRequest()`, with the part of `UrlPolicy::validate()` that
/// does not use the network.
fn read(sites: &impl Sites, address: &Uri) -> Result<Answer, Failure> {
    if !matches!(address.get_scheme().as_bytes(), b"http" | b"https") {
        return blocked("The URL scheme is not allowed.");
    }
    let is_plain = !address.to_php_string().as_bytes().contains(&b'\\');
    if address.get_host().is_empty() || !is_plain || !address.get_user_info().is_empty() {
        return blocked("The URL host is not allowed.");
    }
    sites.get(address)
}

/// The part of `UrlPolicy::validate()` that looks for the host.
fn look_up(address: &Uri) -> Result<(), Failure> {
    let host = address.get_host().to_string_lossy().into_owned();
    match address::look_up(&host) {
        Host::Public => Ok(()),
        Host::Private => blocked("The URL resolves to a non-public address."),
        Host::Unknown => {
            let message = format!("Could not resolve host: {host}");
            let error = Thrown::new("Embed\\Http\\NetworkException", message, 6);
            Err(Failure::Other(error))
        }
    }
}

/// What the site of a page says about the page: `getOEmbed()->all()`. It is
/// empty when the site says nothing.
///
/// # Errors
///
/// When the program cannot read the page or the data about it.
pub fn about(sites: &impl Sites, address: &str) -> Outcome<PhpArray> {
    let address = provider::normalized(&uri(address.as_bytes())?)?;
    let answer = read(sites, &address)?;
    let page = Page::new(address, answer);
    let data = data(sites, &page)?;
    if !data.is_empty() {
        return Ok(with_title(data));
    }
    // Some pages are only a step to the page itself.
    let Some(next) = page.refresh()? else {
        return Ok(data);
    };
    match read(sites, &next) {
        Ok(answer) => self::data(sites, &Page::new(next, answer)).map(with_title),
        Err(Failure::Blocked(_)) => Ok(data),
        Err(Failure::Other(error)) => Err(error),
    }
}

/// `OEmbed::fetchData()`.
fn data(sites: &impl Sites, page: &Page) -> Outcome<PhpArray> {
    let Some(source) = provider::source(page)? else {
        return Ok(PhpArray::new());
    };
    let answer = match read(sites, &source.address) {
        Ok(answer) => answer,
        Err(Failure::Blocked(_)) => return Ok(PhpArray::new()),
        Err(Failure::Other(error)) => return Err(error),
    };
    let mut data = answer::read(&source.address, &answer.body);
    if let Some(page) = source.page
        && !data.is_empty()
        && !data.contains_key(&"url".into())
    {
        data.insert("url", Value::from(page));
    }
    Ok(data)
}

/// Adds the title to the code of YouTube when it has none, for programs that
/// read the page aloud. Bolt does this in `EmbedController`, but it does not
/// escape the title.
fn with_title(mut data: PhpArray) -> PhpArray {
    let text = |key: &str| data.get(&key.into()).map(arr::text).unwrap_or_default();
    let html = text("html");
    let is_named = html
        .split("title=")
        .skip(1)
        .any(|rest| rest.starts_with(|c: char| !c.is_ascii_whitespace()));
    if data.get(&"provider_name".into()) == Some(&Value::from("YouTube")) && !is_named {
        let title = htmlspecialchars(text("title").as_bytes());
        let title = format!(" title=\"{}\">", String::from_utf8_lossy(&title));
        data.insert("html", Value::from(html.replacen('>', &title, 1)));
    }
    data
}
