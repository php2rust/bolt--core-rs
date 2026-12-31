//! Port of `src/Entity/UserAuthToken.php`, `ResetPasswordRequest.php` and
//! `Log.php`.

use php2rs_compatibility_tools::date::DateTimeImmutable;
use php2rs_compatibility_tools::date::object::date_of;
use php2rs_compatibility_tools::value::Value;
use php2rs_doctrine_orm::mapping::attributes::{
    Column, HasLifecycleCallbacks, JoinColumn, JoinColumnProperties, ManyToOne, PrePersist, Table,
};

use php2rs_doctrine_orm::object::construct;

use crate::entity::declaration::{EntityClass, Type, cascade, column, nullable, text};
use crate::entity::user::User;
use crate::entity::{Entity, Outcome, accessors, dates, entity, on};
use crate::support::arr;

/// A browser in which a user signed in.
pub const USER_AUTH_TOKEN: &str = UserAuthToken::CLASS;
/// A request for a new password.
pub const RESET_PASSWORD_REQUEST: &str = ResetPasswordRequest::CLASS;
/// An entry of the log.
pub const LOG: &str = Log::CLASS;

entity! {
    /// A browser in which a user signed in.
    UserAuthToken, "Bolt\\Entity\\UserAuthToken"
}

entity! {
    /// A request for a new password.
    ResetPasswordRequest, "Bolt\\Entity\\ResetPasswordRequest"
}

entity! {
    /// An entry of the log.
    Log, "Bolt\\Entity\\Log"
}

impl ResetPasswordRequest {
    /// `new ResetPasswordRequest($user, $expiresAt, $selector, $hashedToken)`.
    pub fn make(arguments: &[Value; 4]) -> Outcome<Self> {
        construct(Self::CLASS, arguments).map(Self::from_object)
    }
}

pub(super) fn declare() {
    declare_token();
    declare_reset_request();
    declare_log();
}

fn declare_token() {
    EntityClass::new(USER_AUTH_TOKEN)
        .id(Value::Null)
        .mapped(
            "user",
            Type::Nullable(User::CLASS),
            Value::Null,
            vec![
                ManyToOne {
                    target_entity: Some(User::CLASS.to_owned()),
                    cascade: cascade(&["persist"]),
                    inversed_by: Some("userAuthTokens".to_owned()),
                    ..ManyToOne::default()
                }
                .into(),
            ],
        )
        .column("useragent", Type::Of("string"), "".into(), text(255))
        .column(
            "validity",
            Type::Of("DateTimeInterface"),
            Value::Null,
            column("datetime"),
        )
        .register();
    accessors::<UserAuthToken>(&["user", "useragent", "validity"]);
    on::<UserAuthToken>("getId", |this, _| this.read("id"));
    on::<UserAuthToken>("__construct", |this, _| {
        this.write("validity", dates::now())?;
        Ok(Value::Null)
    });
}

fn declare_reset_request() {
    let mixed = Type::Of("mixed");
    EntityClass::new(RESET_PASSWORD_REQUEST)
        .id(Value::Null)
        .mapped(
            "user",
            Type::Of("object"),
            Value::Null,
            vec![
                ManyToOne {
                    target_entity: Some(User::CLASS.to_owned()),
                    ..ManyToOne::default()
                }
                .into(),
                JoinColumn(JoinColumnProperties {
                    nullable: Some(false),
                    ..JoinColumnProperties::default()
                })
                .into(),
            ],
        )
        .implements("SymfonyCasts\\Bundle\\ResetPassword\\Model\\ResetPasswordRequestInterface")
        .column("selector", mixed, Value::Null, text(20))
        .column("hashedToken", mixed, Value::Null, text(100))
        .column(
            "requestedAt",
            mixed,
            Value::Null,
            column("datetime_immutable"),
        )
        .column(
            "expiresAt",
            mixed,
            Value::Null,
            column("datetime_immutable"),
        )
        .register();
    on::<ResetPasswordRequest>("__construct", |this, call| {
        this.write("user", call.argument(0))?;
        this.write("expiresAt", call.argument(1))?;
        this.write("selector", call.argument(2))?;
        this.write("hashedToken", call.argument(3))?;
        this.write("requestedAt", Value::new_object(DateTimeImmutable::now()))?;
        Ok(Value::Null)
    });
    for (method, name) in [
        ("getId", "id"),
        ("getUser", "user"),
        ("getRequestedAt", "requestedAt"),
        ("getExpiresAt", "expiresAt"),
        ("getHashedToken", "hashedToken"),
    ] {
        on::<ResetPasswordRequest>(method, move |this, _| this.read(name));
    }
    on::<ResetPasswordRequest>("isExpired", |this, _| {
        let expires = date_of(&this.read("expiresAt")?);
        let now = DateTimeImmutable::now().get_timestamp();
        Ok(Value::Bool(
            expires.is_none_or(|date| date.get_timestamp() <= now),
        ))
    });
}

fn named(name: &str, column: Column) -> Column {
    Column {
        name: Some(name.to_owned()),
        ..column
    }
}

fn declare_log() {
    let list = Type::Nullable("array");
    let json = |name| named(name, nullable(column("json")));
    EntityClass::new(LOG)
        .attribute(HasLifecycleCallbacks)
        .attribute(Table {
            name: Some("log".to_owned()),
            ..Table::default()
        })
        .id(Value::Null)
        .column(
            "message",
            Type::Of("string"),
            "".into(),
            named("message", column("text")),
        )
        .column("context", list, Value::Null, json("context"))
        .column(
            "level",
            Type::Of("int"),
            0.into(),
            named("level", column("smallint")),
        )
        .column(
            "levelName",
            Type::Of("string"),
            "".into(),
            named("level_name", text(50)),
        )
        .column(
            "createdAt",
            Type::Of("DateTime"),
            Value::Null,
            named("created_at", column("datetime")),
        )
        .column("extra", list, Value::Null, json("extra"))
        .column("user", list, Value::Null, json("`user`"))
        .column(
            "content",
            Type::Nullable("int"),
            Value::Null,
            nullable(column("integer")),
        )
        .column("location", list, Value::Null, json("location"))
        .callback("onPrePersist", vec![PrePersist.into()])
        .register();
    accessors::<Log>(&[
        "id",
        "message",
        "context",
        "level",
        "levelName",
        "createdAt",
        "extra",
        "user",
        "content",
        "location",
    ]);
    on::<Log>("__construct", |this, _| {
        this.write("createdAt", dates::now())?;
        Ok(Value::Null)
    });
    on::<Log>("onPrePersist", |this, _| {
        let context = arr::cast(&this.read("context")?);
        if let Some(id) = arr::isset(&context, "content_id") {
            this.write("content", id.clone())?;
        }
        Ok(Value::Null)
    });
}
