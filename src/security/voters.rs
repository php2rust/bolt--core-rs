//! Port of the voters in `src/Security`: who can do what, from
//! `config/bolt/permissions.yaml`.

use std::sync::{Arc, Weak};

use php2rs_compatibility_tools::value::Value;
use php2rs_compatibility_tools::value::compare::loose_equals;
use symfony_security_core::Error;
use symfony_security_core::authentication::token::TokenRef;
use symfony_security_core::authorization::voter::{Vote, Voter, VoterInterface, voter};
use symfony_security_core::authorization::{
    AccessDecision, AuthorizationChecker, AuthorizationCheckerInterface,
};

use crate::configuration::Config;
use crate::entity::{Content, Entity, Outcome, User};
use crate::security::user_entity;
use crate::support::arr;
use crate::support::collection::{CONTENT_TYPE, Collection};

/// The permissions for a record or a content type.
pub mod content {
    /// Change a record.
    pub const EDIT: &str = "edit";
    /// Make a new record.
    pub const CREATE: &str = "create";
    /// Publish a record, or undo that.
    pub const CHANGE_STATUS: &str = "change-status";
    /// Delete a record.
    pub const DELETE: &str = "delete";
    /// Give a record another author.
    pub const CHANGE_OWNERSHIP: &str = "change-ownership";
    /// See a record in the control panel.
    pub const VIEW: &str = "view";
    /// See the list of a content type. The configuration does not have it.
    pub const MENU_LISTING: &str = "menu_listing";
}

/// The permission of the author of a record.
const OWNER: &str = "CONTENT_OWNER";
const SWITCH_USER: &str = "CAN_SWITCH_USER";
const TRANSLATE: &str = "ADMIN_TRANSLATE_ACCESS";
const API: &str = "ADMIN_API_ACCESS";

/// `Security::isGranted()`. The checker owns the voters.
#[derive(Clone)]
pub(super) struct Checker(pub(super) Weak<AuthorizationChecker>);

impl Checker {
    fn is_granted(&self, attribute: &str, subject: &Value) -> Result<bool, Error> {
        match self.0.upgrade() {
            Some(checker) => checker.is_granted(&attribute.into(), subject, None),
            None => Ok(false),
        }
    }

    fn is_any_granted<A: AsRef<str>>(
        &self,
        attributes: &[A],
        subject: &Value,
    ) -> Result<bool, Error> {
        for attribute in attributes {
            if self.is_granted(attribute.as_ref(), subject)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl AuthorizationCheckerInterface for Checker {
    fn is_granted(
        &self,
        attribute: &Value,
        subject: &Value,
        decision: Option<&mut AccessDecision>,
    ) -> Result<bool, Error> {
        match self.0.upgrade() {
            Some(checker) => checker.is_granted(attribute, subject, decision),
            None => Ok(false),
        }
    }
}

/// All voters of Bolt.
pub(super) fn all(checker: &Checker, config: &Arc<Config>) -> Vec<Box<dyn VoterInterface>> {
    let other = |attribute, permission| {
        Box::new(Named(OtherPermission {
            attribute,
            permission,
            checker: checker.clone(),
        }))
    };
    vec![
        other(API, "api_admin"),
        other(TRANSLATE, "translation"),
        Box::new(Named(ContentOwnerVoter)),
        Box::new(Named(ContentVoter {
            checker: checker.clone(),
            config: Arc::clone(config),
        })),
        Box::new(Named(GlobalVoter {
            checker: checker.clone(),
            config: Arc::clone(config),
        })),
        Box::new(Named(SwitchUserVoter(checker.clone()))),
    ]
}

/// A voter with the name of its PHP class.
trait BoltVoter: Voter {
    const NAME: &'static str;
}

struct Named<V>(V);

impl<V: BoltVoter> VoterInterface for Named<V> {
    fn vote(
        &self,
        token: &TokenRef,
        subject: &Value,
        attributes: &[Value],
        vote: Option<&mut Vote>,
    ) -> Result<i32, Error> {
        voter::vote(&self.0, token, subject, attributes, vote)
    }

    fn name(&self) -> String {
        format!("Bolt\\Security\\{}", V::NAME)
    }
}

/// The names of roles or permissions in a list of the configuration.
fn roles(config: &Config, path: &str) -> Vec<String> {
    let list = config.get(path).as_ref().map_or_default(arr::cast);
    list.values().map(arr::text).collect()
}

fn thrown<T>(outcome: Outcome<T>) -> Result<T, Error> {
    outcome.map_err(Error::thrown)
}

/// `GlobalVoter`: the permissions that are not for a content type.
struct GlobalVoter {
    checker: Checker,
    config: Arc<Config>,
}

impl BoltVoter for GlobalVoter {
    const NAME: &'static str = "GlobalVoter";
}

impl Voter for GlobalVoter {
    fn supports(&self, attribute: &Value, _subject: &Value) -> Result<bool, Error> {
        let permissions = self.config.get("permissions/global");
        let permissions = permissions.as_ref().map_or_default(arr::cast);
        let name = arr::text(attribute);
        Ok(arr::isset(&permissions, &name).is_some())
    }

    fn vote_on_attribute(
        &self,
        attribute: &Value,
        _subject: &Value,
        token: &TokenRef,
        _vote: Option<&mut Vote>,
    ) -> Result<bool, Error> {
        if let Some(user) = token.get_user().and_then(|user| user_entity(&user))
            && !thrown(user.is_enabled())?
        {
            return Ok(false);
        }
        let name = arr::text(attribute);
        let granted = |name: &str| {
            let roles = roles(&self.config, &format!("permissions/global/{name}"));
            self.checker.is_any_granted(&roles, &Value::Null)
        };
        // Who can edit a user can also change the status of one.
        Ok((name == "user:status" && granted("user:edit")?) || granted(&name)?)
    }
}

/// `ContentVoter`: the permissions for the records of a content type.
struct ContentVoter {
    checker: Checker,
    config: Arc<Config>,
}

impl BoltVoter for ContentVoter {
    const NAME: &'static str = "ContentVoter";
}

/// The slug of a content type, or of that of a record.
fn type_name(subject: &Value) -> Result<Option<String>, Error> {
    if let Some(record) = Content::of_value(subject) {
        return thrown(record.content_type()).map(Some);
    }
    let definition = subject
        .as_object()
        .filter(|object| object.class() == CONTENT_TYPE)
        .and_then(Collection::of);
    Ok(definition.map(|definition| arr::text_of(&definition.items(), "slug")))
}

impl ContentVoter {
    fn is_allowed(&self, attribute: &str, subject: &Value) -> Result<bool, Error> {
        use content::{CHANGE_OWNERSHIP, CHANGE_STATUS, CREATE, DELETE, EDIT, MENU_LISTING, VIEW};
        if attribute == MENU_LISTING {
            let any = [CREATE, DELETE, EDIT, CHANGE_STATUS, CHANGE_OWNERSHIP, VIEW];
            for attribute in any {
                if self.is_allowed(attribute, subject)? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        let more = [EDIT, CHANGE_STATUS, DELETE, CHANGE_OWNERSHIP];
        if attribute == VIEW && self.checker.is_any_granted(&more, subject)? {
            return Ok(true);
        }
        let config = &self.config;
        let base = roles(config, &format!("permissions/contenttype-base/{attribute}"));
        if self.checker.is_any_granted(&base, subject)? {
            return Ok(true);
        }
        let Some(name) = type_name(subject)? else {
            return Ok(false);
        };
        // The first rule that there is counts, also when it is empty.
        let own = format!("permissions/contenttypes/{name}/{attribute}");
        let default = format!("permissions/contenttype-default/{attribute}");
        match [own, default].iter().find(|path| config.has(path)) {
            Some(path) => self.checker.is_any_granted(&roles(config, path), subject),
            None => Ok(false),
        }
    }
}

impl Voter for ContentVoter {
    fn supports(&self, attribute: &Value, subject: &Value) -> Result<bool, Error> {
        let known = [
            content::EDIT,
            content::CREATE,
            content::CHANGE_STATUS,
            content::DELETE,
            content::CHANGE_OWNERSHIP,
            content::VIEW,
            content::MENU_LISTING,
        ];
        let attribute = arr::text(attribute);
        Ok(known.contains(&attribute.as_str()) && type_name(subject)?.is_some())
    }

    fn vote_on_attribute(
        &self,
        attribute: &Value,
        subject: &Value,
        token: &TokenRef,
        _vote: Option<&mut Vote>,
    ) -> Result<bool, Error> {
        Ok(token.get_user().is_some() && self.is_allowed(&arr::text(attribute), subject)?)
    }
}

/// `ContentOwnerVoter`: the author of a record.
struct ContentOwnerVoter;

impl BoltVoter for ContentOwnerVoter {
    const NAME: &'static str = "ContentOwnerVoter";
}

fn is_author(record: &Content, user: &User) -> Outcome<bool> {
    Ok(match record.author()? {
        Some(author) => loose_equals(&author.read("id")?, &user.read("id")?),
        None => false,
    })
}

impl Voter for ContentOwnerVoter {
    fn supports(&self, attribute: &Value, subject: &Value) -> Result<bool, Error> {
        Ok(arr::text(attribute) == OWNER && Content::of_value(subject).is_some())
    }

    fn vote_on_attribute(
        &self,
        _attribute: &Value,
        subject: &Value,
        token: &TokenRef,
        _vote: Option<&mut Vote>,
    ) -> Result<bool, Error> {
        let user = token.get_user().and_then(|user| user_entity(&user));
        match (Content::of_value(subject), user) {
            (Some(record), Some(user)) => thrown(is_author(&record, &user)),
            _ => Ok(false),
        }
    }
}

/// `SwitchUserVoter`: who can use the site as another user.
struct SwitchUserVoter(Checker);

impl BoltVoter for SwitchUserVoter {
    const NAME: &'static str = "SwitchUserVoter";
}

impl Voter for SwitchUserVoter {
    fn supports(&self, attribute: &Value, _subject: &Value) -> Result<bool, Error> {
        Ok(arr::text(attribute) == SWITCH_USER)
    }

    fn vote_on_attribute(
        &self,
        _attribute: &Value,
        _subject: &Value,
        token: &TokenRef,
        _vote: Option<&mut Vote>,
    ) -> Result<bool, Error> {
        let role = "ROLE_CAN_SWITCH_USER";
        Ok(token.get_user().is_some() && self.0.is_granted(role, &Value::Null)?)
    }
}

/// `AdminTranslateVoter` and `AdminApiVoter`: names of a global permission for
/// the access rules of the firewall.
struct OtherPermission {
    attribute: &'static str,
    permission: &'static str,
    checker: Checker,
}

impl BoltVoter for OtherPermission {
    const NAME: &'static str = "OtherPermission";
}

impl Voter for OtherPermission {
    fn supports(&self, attribute: &Value, _subject: &Value) -> Result<bool, Error> {
        Ok(arr::text(attribute) == self.attribute)
    }

    fn vote_on_attribute(
        &self,
        _attribute: &Value,
        _subject: &Value,
        _token: &TokenRef,
        _vote: Option<&mut Vote>,
    ) -> Result<bool, Error> {
        self.checker.is_granted(self.permission, &Value::Null)
    }
}
