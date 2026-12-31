//! Port of `src/Entity/User.php`: a person who can sign in.

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use php2rs_doctrine_orm::mapping::attributes::{Column, OneToMany};
use php2rs_doctrine_orm::object::construct;
use php2rs_doctrine_orm::run_now::run_now;

use crate::doctrine::Manager;
use crate::entity::account::{USER_AUTH_TOKEN, UserAuthToken};
use crate::entity::declaration::{EntityClass, Type, cascade, column, nullable, text};
use crate::entity::{Entity, Outcome, accessors, dates, entity, list, on, status};
use crate::support::slugify::{Characters, slugify};
use crate::support::{arr, json};

entity! {
    /// A person who can sign in.
    User, "Bolt\\Entity\\User"
}

impl User {
    /// `new User()`.
    pub fn new() -> Outcome<Self> {
        construct(Self::CLASS, &[]).map(Self::from_object)
    }

    /// `getUserIdentifier()`: the name for the sign-in.
    pub fn identifier(&self) -> Outcome<String> {
        self.read("username").map(|name| arr::text(&name))
    }

    /// `getDisplayName()`.
    pub fn display_name(&self) -> Outcome<String> {
        self.read("displayName").map(|name| arr::text(&name))
    }

    /// `setUsername()`.
    pub fn set_username(&self, username: &str) -> Outcome<()> {
        self.write(
            "username",
            slugify(username, Characters::LettersAndDigits, "_"),
        )
    }

    /// `getRoles()`: each user has one role or more.
    pub fn roles(&self) -> Outcome<Vec<String>> {
        let mut roles: Vec<String> = Vec::new();
        for role in arr::cast(&self.read("roles")?).values().map(arr::text) {
            if !roles.contains(&role) {
                roles.push(role);
            }
        }
        if roles.is_empty() {
            roles.push("ROLE_USER".to_owned());
        }
        Ok(roles)
    }

    /// Whether the user can sign in.
    pub fn is_enabled(&self) -> Outcome<bool> {
        Ok(arr::text(&self.read("status")?) == status::USER_ENABLED)
    }

    /// `setStatus()`: only takes a text.
    pub fn set_status(&self, status: &Value) -> Outcome<()> {
        if !matches!(status, Value::String(_)) {
            let message =
                "Bolt\\Entity\\User::setStatus(): Argument #1 ($status) must be of type string";
            return Err(Thrown::new("TypeError", message, 0));
        }
        self.write("status", status.clone())
    }

    /// `getId()`, `null` for a user that is not in the database.
    pub fn id(&self) -> Outcome<Value> {
        self.read("id")
    }

    /// `getLocale()`: the language of the control panel for this user.
    pub fn locale(&self) -> Outcome<Option<String>> {
        let locale = self.read("locale")?;
        Ok((!locale.is_null()).then(|| arr::text(&locale)))
    }

    /// Stores that the user signed in: when, from which address, and in which
    /// browser until when. Gives the number of the new
    /// `UserAuthTokenRepository::factory()`.
    pub fn start_session(
        &self,
        address: Option<String>,
        browser: &str,
        validity: Value,
        manager: &Manager,
    ) -> Outcome<Value> {
        self.write("lastseenAt", dates::now())?;
        self.write("lastIp", address.map_or(Value::Null, Value::from))?;
        let token = construct(USER_AUTH_TOKEN, &[]).map(UserAuthToken::from_object)?;
        token.write("useragent", browser)?;
        token.write("validity", validity)?;
        self.add_token(&token.value())?;
        manager.persist(self.object())?;
        run_now(manager.flush())?;
        token.read("id")
    }

    /// `setUserAuthToken()`.
    fn add_token(&self, token: &Value) -> Outcome<()> {
        if let Some(entity) = token
            .as_object()
            .and_then(|token| token.downcast_ref::<php2rs_doctrine_orm::object::EntityObject>())
        {
            entity.assign("user", self.value())?;
        }
        php2rs_doctrine_orm::collection_object::add(&self.read("userAuthTokens")?, token.clone())
    }
}

fn unique(column: Column) -> Column {
    Column {
        unique: true,
        ..column
    }
}

pub(super) fn declare() {
    let string = Type::Of("string");
    let optional = Type::Nullable("string");
    let status_options = php_array!["default" => status::USER_ENABLED];
    EntityClass::new(User::CLASS)
        .implements("Symfony\\Component\\Security\\Core\\User\\UserInterface")
        .implements("Symfony\\Component\\Security\\Core\\User\\PasswordAuthenticatedUserInterface")
        .implements("Stringable")
        .id(Value::Null)
        .column("displayName", string, "".into(), column("string"))
        .column("username", string, "".into(), unique(text(191)))
        .column("email", string, "".into(), unique(text(191)))
        .column("password", string, Value::Null, text(191))
        .plain("plainPassword", optional, Value::Null)
        .column(
            "roles",
            Type::Of("array"),
            PhpArray::new().into(),
            column("json"),
        )
        .column(
            "lastseenAt",
            Type::Nullable("DateTimeInterface"),
            Value::Null,
            nullable(column("datetime")),
        )
        .column("lastIp", optional, Value::Null, nullable(text(100)))
        .column("locale", optional, Value::Null, nullable(text(191)))
        .column("backendTheme", optional, Value::Null, nullable(text(191)))
        .column(
            "status",
            string,
            status::USER_ENABLED.into(),
            Column {
                options: status_options,
                ..text(30)
            },
        )
        .mapped(
            "userAuthTokens",
            Type::Of("Doctrine\\Common\\Collections\\Collection"),
            Value::Null,
            vec![
                OneToMany {
                    target_entity: Some(USER_AUTH_TOKEN.to_owned()),
                    mapped_by: Some("user".to_owned()),
                    index_by: Some("id".to_owned()),
                    fetch: "EAGER".to_owned(),
                    cascade: cascade(&["persist", "remove"]),
                    orphan_removal: true,
                }
                .into(),
            ],
        )
        .column("avatar", optional, Value::Null, nullable(text(250)))
        .column("about", optional, Value::Null, nullable(text(1024)))
        .register();
    register_methods();
}

fn register_methods() {
    accessors::<User>(&[
        "displayName",
        "email",
        "password",
        "plainPassword",
        "roles",
        "lastseenAt",
        "lastIp",
        "locale",
        "backendTheme",
        "status",
        "avatar",
        "about",
    ]);
    on::<User>("__construct", |this, _| {
        this.write("userAuthTokens", list::empty())?;
        Ok(Value::Null)
    });
    on::<User>("setStatus", |this, call| {
        this.set_status(&call.argument(0))?;
        Ok(Value::Null)
    });
    on::<User>("getId", |this, _| this.read("id"));
    on::<User>("isNewUser", |this, _| {
        Ok(Value::Bool(this.read("id")?.is_null()))
    });
    on::<User>("__toString", |this, _| this.read("displayName"));
    on::<User>("getUserIdentifier", |this, _| this.read("username"));
    on::<User>("getUsername", |this, _| this.read("username"));
    on::<User>("setUsername", |this, call| {
        this.set_username(&arr::text(&call.argument(0)))?;
        Ok(this.value())
    });
    on::<User>("setLocale", |this, call| {
        this.write("locale", json::find_scalar(&call.argument(0)))?;
        Ok(this.value())
    });
    on::<User>("getRoles", |this, _| {
        let roles = this.roles()?.into_iter().map(Value::from);
        Ok(PhpArray::list(roles).into())
    });
    on::<User>("eraseCredentials", |this, _| {
        this.write("plainPassword", Value::Null)?;
        Ok(Value::Null)
    });
    // What a session keeps of a user.
    on::<User>("__serialize", |this, _| {
        let data = ["id", "username", "password"].map(|name| this.read(name));
        let data: Vec<Value> = data.into_iter().collect::<Outcome<_>>()?;
        Ok(PhpArray::list(data).into())
    });
    on::<User>("__unserialize", |this, call| {
        let data = arr::cast(&call.argument(0));
        for (name, value) in ["id", "username", "password"]
            .into_iter()
            .zip(data.values())
        {
            this.write(name, value.clone())?;
        }
        Ok(Value::Null)
    });
    on::<User>("getUserAuthTokens", |this, _| {
        let tokens = this.read("userAuthTokens")?;
        php2rs_doctrine_orm::run_now::run_now(php2rs_doctrine_orm::collection_object::to_array(
            &tokens,
        ))
        .map(Value::Array)
    });
    on::<User>("setUserAuthToken", |this, call| {
        this.add_token(&call.argument(0))?;
        Ok(this.value())
    });
}
