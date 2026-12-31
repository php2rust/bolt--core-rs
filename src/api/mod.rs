//! The API of a site for other programs: what API Platform makes from the
//! `ApiResource` attributes of the entities of Bolt, and `src/Api` of Bolt.
//!
//! This is no port of API Platform. It has the resources, the formats and the
//! filters of Bolt, and gives the same answers.

use php2rs_compatibility_tools::value::Value;
use symfony_http_foundation::request_stack::RequestHandle;

use crate::entity::{Content, Entity, Field, Relation};
use crate::support::arr;

pub mod answer;
pub mod documents;
mod filters;
pub mod format;
pub mod graphql;
mod links;
pub mod output;
pub mod reader;
pub mod writer;

/// The start of all addresses of the API.
pub const PREFIX: &str = "/api";

/// The kinds of things that the API has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    /// The records.
    Contents,
    /// The fields of the records.
    Fields,
    /// The links between records.
    Relations,
}

impl Resource {
    /// All kinds.
    pub const ALL: [Self; 3] = [Self::Contents, Self::Fields, Self::Relations];

    /// The kind of the things that a request is for.
    pub fn of_request(request: &RequestHandle) -> Option<Self> {
        let name = request.with(|request| request.attributes().get("_api_resource", Value::Null));
        let name = arr::text(&name);
        Self::ALL
            .into_iter()
            .find(|resource| resource.path() == name)
    }

    /// The part of the addresses after [`PREFIX`].
    pub const fn path(self) -> &'static str {
        match self {
            Self::Contents => "contents",
            Self::Fields => "fields",
            Self::Relations => "relations",
        }
    }

    /// `getShortName()`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Contents => "Content",
            Self::Fields => "Field",
            Self::Relations => "Relation",
        }
    }

    /// The PHP class of the entities.
    pub const fn class(self) -> &'static str {
        match self {
            Self::Contents => Content::CLASS,
            Self::Fields => Field::CLASS,
            Self::Relations => Relation::CLASS,
        }
    }

    /// The group of the members that a client can read.
    pub const fn group(self) -> &'static str {
        match self {
            Self::Contents => "get_content",
            Self::Fields => "get_field",
            Self::Relations => "get_relation",
        }
    }

    /// The names of the parameters that the lists say they have.
    pub const fn filters(self) -> &'static [&'static str] {
        match self {
            Self::Contents => &[
                "id",
                "id[]",
                "contentType",
                "contentType[]",
                "status",
                "status[]",
                "createdAt",
                "createdAt[]",
                "modifiedAt",
                "modifiedAt[]",
                "publishedAt",
                "publishedAt[]",
                "depublishedAt",
                "depublishedAt[]",
                "title",
                "title[]",
                "listFormat",
                "listFormat[]",
            ],
            Self::Fields => &[
                "id",
                "id[]",
                "name",
                "name[]",
                "sortorder",
                "sortorder[]",
                "version",
                "version[]",
            ],
            Self::Relations => &[
                "id",
                "fromContent",
                "fromContent[]",
                "toContent",
                "toContent[]",
                "position",
            ],
        }
    }

    /// The address of a thing: `/api/contents/5`.
    pub fn address(self, id: &str) -> String {
        format!("{PREFIX}/{}/{id}", self.path())
    }

    /// The number in the address of a thing of this kind.
    pub fn id_of_address(self, address: &str) -> Option<&str> {
        let rest = address.strip_prefix(PREFIX)?.strip_prefix('/')?;
        let id = rest.strip_prefix(self.path())?.strip_prefix('/')?;
        let id = id.split_once('.').map_or(id, |(id, _)| id);
        (!id.is_empty() && !id.contains('/')).then_some(id)
    }
}
