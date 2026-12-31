//! The mapping of `src/Entity/Content.php`.

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::Value;
use php2rs_doctrine_orm::mapping::attributes::{
    HasLifecycleCallbacks, Index, JoinColumn, JoinColumnProperties, ManyToMany, ManyToOne,
    OneToMany, OrderBy, PrePersist, PreUpdate,
};

use super::Content;
use crate::entity::Entity;
use crate::entity::declaration::{EntityClass, Type, cascade, column, nullable, text};
use crate::entity::field::Field;
use crate::entity::relation::Relation;
use crate::entity::taxonomy::Taxonomy;
use crate::entity::user::User;

const COLLECTION: Type = Type::Of("Doctrine\\Common\\Collections\\Collection");

fn index(column: &str, name: &str) -> Index {
    Index {
        name: Some(name.to_owned()),
        columns: Some(vec![column.to_owned()]),
        ..Index::default()
    }
}

fn relations(mapped_by: &str) -> OneToMany {
    OneToMany {
        target_entity: Some(Relation::CLASS.to_owned()),
        mapped_by: Some(mapped_by.to_owned()),
        ..OneToMany::default()
    }
}

pub(super) fn declare() {
    let string = Type::Nullable("string");
    let class = EntityClass::new(Content::CLASS)
        .implements("Stringable")
        .attribute(HasLifecycleCallbacks)
        .attribute(index("content_type", "content_type_idx"))
        .attribute(index("status", "status_idx"))
        .id(Value::Null)
        .column("contentType", string, Value::Null, text(191))
        .mapped(
            "author",
            Type::Nullable(User::CLASS),
            Value::Null,
            vec![
                ManyToOne {
                    target_entity: Some(User::CLASS.to_owned()),
                    fetch: "EAGER".to_owned(),
                    ..ManyToOne::default()
                }
                .into(),
                JoinColumn(JoinColumnProperties {
                    nullable: Some(true),
                    ..JoinColumnProperties::default()
                })
                .into(),
            ],
        )
        .column("status", string, Value::Null, text(191));
    let class = with_dates(class)
        .column("title", string, Value::Null, nullable(text(191)))
        .column("listFormat", string, Value::Null, nullable(text(191)));
    with_collections(class)
        .plain(
            "contentTypeDefinition",
            Type::Nullable("object"),
            Value::Null,
        )
        .callback(
            "updateModifiedAt",
            vec![PrePersist.into(), PreUpdate.into()],
        )
        .callback("setTitle", vec![PrePersist.into(), PreUpdate.into()])
        .callback("setListFormat", vec![PrePersist.into(), PreUpdate.into()])
        .register();
}

fn with_dates(mut class: EntityClass) -> EntityClass {
    let date = Type::Nullable("DateTime");
    class = class.column("createdAt", date, Value::Null, column("datetime"));
    for name in ["modifiedAt", "publishedAt", "depublishedAt"] {
        class = class.column(name, date, Value::Null, nullable(column("datetime")));
    }
    class
}

fn with_collections(class: EntityClass) -> EntityClass {
    class
        .mapped(
            "fields",
            COLLECTION,
            Value::Null,
            vec![
                OneToMany {
                    target_entity: Some(Field::CLASS.to_owned()),
                    mapped_by: Some("content".to_owned()),
                    index_by: Some("id".to_owned()),
                    fetch: "EAGER".to_owned(),
                    cascade: cascade(&["persist"]),
                    orphan_removal: true,
                }
                .into(),
                OrderBy {
                    value: php_array!["sortorder" => "ASC"],
                }
                .into(),
            ],
        )
        .mapped(
            "taxonomies",
            COLLECTION,
            Value::Null,
            vec![
                ManyToMany {
                    mapped_by: Some("content".to_owned()),
                    cascade: cascade(&["persist"]),
                    ..ManyToMany::new(Taxonomy::CLASS)
                }
                .into(),
            ],
        )
        .mapped(
            "relationsFromThisContent",
            COLLECTION,
            Value::Null,
            vec![relations("fromContent").into()],
        )
        .mapped(
            "relationsToThisContent",
            COLLECTION,
            Value::Null,
            vec![relations("toContent").into()],
        )
}
