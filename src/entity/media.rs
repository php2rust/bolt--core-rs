//! Port of `src/Entity/Media.php`: a file of the media library.

use php2rs_compatibility_tools::value::Value;
use php2rs_doctrine_orm::mapping::attributes::{
    Column, JoinColumn, JoinColumnProperties, ManyToOne,
};
use php2rs_doctrine_orm::object::construct;

use crate::entity::declaration::{EntityClass, Type, column, nullable, text};
use crate::entity::user::User;
use crate::entity::{Entity, Outcome, accessors, dates, entity, on};
use crate::support::arr;

entity! {
    /// A file of the media library.
    Media, "Bolt\\Entity\\Media"
}

impl Media {
    /// `new Media()`.
    pub fn new() -> Outcome<Self> {
        construct(Self::CLASS, &[]).map(Self::from_object)
    }

    /// `getFilenamePath()`: the path below the folder of the location.
    pub fn filename_path(&self) -> Outcome<String> {
        let path = arr::text(&self.read("path")?);
        let filename = arr::text(&self.read("filename")?);
        Ok(if path.is_empty() || path == "0" {
            filename
        } else {
            let path = format!("{path}/{filename}");
            symfony_filesystem::Path::canonicalize(path.as_bytes())
                .map_or(path, |path| String::from_utf8_lossy(&path).into_owned())
        })
    }

    /// `setPath()`.
    pub fn set_path(&self, path: &str) -> Outcome<()> {
        self.write("path", path.strip_prefix('/').unwrap_or(path))
    }

    /// `setType()`.
    pub fn set_kind(&self, kind: &str) -> Outcome<()> {
        self.write("type", if kind == "jpeg" { "jpg" } else { kind })
    }
}

pub(super) fn declare() {
    let string = Type::Of("string");
    let mut class = EntityClass::new(Media::CLASS)
        .id(Value::Null)
        .column("location", string, "".into(), text(191))
        .column(
            "path",
            string,
            "".into(),
            Column {
                length: Some(1000),
                ..column("text")
            },
        )
        .column("filename", string, "".into(), text(191))
        .column("type", string, "".into(), text(191));
    for name in ["width", "height", "filesize", "cropX", "cropY"] {
        let kind = Type::Nullable("int");
        class = class.column(name, kind, Value::Null, nullable(column("integer")));
    }
    class = class
        .column(
            "cropZoom",
            Type::Nullable("float"),
            Value::Null,
            nullable(column("float")),
        )
        .mapped(
            "author",
            Type::Nullable(User::CLASS),
            Value::Null,
            vec![
                ManyToOne {
                    target_entity: Some(User::CLASS.to_owned()),
                    ..ManyToOne::default()
                }
                .into(),
                JoinColumn(JoinColumnProperties {
                    nullable: Some(true),
                    ..JoinColumnProperties::default()
                })
                .into(),
            ],
        );
    for name in ["createdAt", "modifiedAt"] {
        let kind = Type::Of("DateTimeInterface");
        class = class.column(name, kind, Value::Null, column("datetime"));
    }
    for (name, length) in [
        ("title", 191),
        ("description", 1000),
        ("originalFilename", 1000),
        ("copyright", 191),
    ] {
        let kind = Type::Nullable("string");
        class = class.column(name, kind, Value::Null, nullable(text(length)));
    }
    class.register();
    register_methods();
}

fn register_methods() {
    accessors::<Media>(&[
        "location",
        "path",
        "filename",
        "type",
        "width",
        "height",
        "filesize",
        "cropX",
        "cropY",
        "cropZoom",
        "author",
        "createdAt",
        "modifiedAt",
        "title",
        "description",
        "originalFilename",
        "copyright",
    ]);
    on::<Media>("__construct", |this, _| {
        let now = dates::now();
        this.write("createdAt", now.clone())?;
        this.write("modifiedAt", now)?;
        Ok(Value::Null)
    });
    on::<Media>("getId", |this, _| this.read("id"));
    on::<Media>("getFilenamePath", |this, _| {
        this.filename_path().map(Value::from)
    });
    on::<Media>("setPath", |this, call| {
        this.set_path(&arr::text(&call.argument(0)))?;
        Ok(this.value())
    });
    on::<Media>("setType", |this, call| {
        this.set_kind(&arr::text(&call.argument(0)))?;
        Ok(this.value())
    });
}
