//! Port of `src/Menu/BackendMenuBuilder.php`: the menu of the control panel.
//!
//! PHP keeps the menu of each user in the cache for the time of the setting
//! `caching/backend_menu`. Here it is made for each page.

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};

use crate::configuration::Config;
use crate::entity::{Content, Outcome};
use crate::presentation::{self, UserLink};
use crate::repository::content::{Page, latest};
use crate::routing::{Target, thrown};
use crate::security::voters::content;
use crate::services::Services;
use crate::site;
use crate::support::arr;
use crate::support::collection::{CONTENT_TYPE, Collection};
use crate::support::str::slug as slugify_dashed;

/// `MAX_LATEST_RECORDS`: the number of records below a content type.
const LATEST: i64 = 5;

/// `Knp\Menu\MenuItem`, with the parts that the control panel uses.
#[derive(Clone, Debug, Default)]
pub struct Item {
    /// The name by which other items find it.
    pub key: String,
    /// The address, `None` for a heading.
    pub uri: Option<String>,
    /// The label, the icon and the other extras.
    pub extras: PhpArray,
    /// The items below it.
    pub children: Vec<Self>,
}

impl Item {
    /// `getChild()`.
    pub fn child(&mut self, key: &str) -> Option<&mut Self> {
        self.children.iter_mut().find(|child| child.key == key)
    }

    /// `addChild()`: an item with the same key is replaced.
    pub fn add(&mut self, child: Self) {
        match self.child(&child.key) {
            Some(old) => *old = child,
            None => self.children.push(child),
        }
    }

    fn extra(&self, name: &str) -> Value {
        arr::isset(&self.extras, name).cloned().unwrap_or_default()
    }

    /// The label, or the key without a label.
    fn label(&self) -> Value {
        let name = self.extra("name");
        if name.is_truthy() {
            name
        } else {
            self.key.as_str().into()
        }
    }

    fn uri(&self) -> Value {
        self.uri.as_deref().map_or(Value::Null, Value::from)
    }
}

/// `buildAdminMenu()`: the menu as the scripts of the control panel read it.
pub fn build() -> Outcome<PhpArray> {
    let menu = Builder::new()?.menu()?;
    Ok(PhpArray::list(menu.children.iter().map(entry)))
}

fn entry(item: &Item) -> Value {
    let submenu = if item.children.is_empty() {
        item.extra("submenu")
    } else {
        let children = item.children.iter().map(|child| {
            php_array![
                "name" => child.label(),
                "icon" => child.extra("icon"),
                "editLink" => child.uri(),
                "active" => child.extra("active"),
            ]
            .into()
        });
        PhpArray::list(children).into()
    };
    php_array![
        "name" => item.label(),
        "singular_name" => item.extra("singular_name"),
        "slug" => item.extra("slug"),
        "singular_slug" => item.extra("singular_slug"),
        "icon" => item.extra("icon"),
        "link" => item.uri(),
        "link_new" => item.extra("link_new"),
        "singleton" => item.extra("singleton"),
        "type" => item.extra("type"),
        "active" => item.extra("active"),
        "submenu" => submenu,
    ]
    .into()
}

/// The text of the label, the icon and the permission of an item.
struct Entry<'a> {
    key: &'a str,
    label: &'a str,
    icon: &'a str,
    route: &'a str,
    parameters: PhpArray,
}

impl<'a> Entry<'a> {
    fn new(key: &'a str, label: &'a str, icon: &'a str, route: &'a str) -> Self {
        Self {
            key,
            label,
            icon,
            route,
            parameters: PhpArray::new(),
        }
    }

    fn with(mut self, name: &str, value: &str) -> Self {
        self.parameters.insert(name, value.into());
        self
    }
}

/// A menu with the items below it that have a permission of their own.
struct Submenu<'a> {
    entry: Entry<'a>,
    children: Vec<(&'a str, Entry<'a>)>,
}

struct Builder {
    services: std::sync::Arc<Services>,
    config: std::sync::Arc<Config>,
}

impl Builder {
    fn new() -> Outcome<Self> {
        let site = site::current()?;
        Ok(Self {
            services: site.services()?,
            config: std::sync::Arc::clone(site.config()),
        })
    }

    fn may(&self, permission: &str) -> Outcome<bool> {
        self.services.is_granted(permission, &Value::Null)
    }

    fn text(&self, key: &str) -> Outcome<String> {
        let parameters = PhpArray::new();
        let translator = self.services.translator();
        let text = translator.trans(Some(key.as_bytes()), &parameters, None, None)?;
        Ok(text.to_string_lossy().into_owned())
    }

    fn address(&self, route: &str, parameters: PhpArray) -> Outcome<String> {
        let urls = self.services.urls();
        let address = urls.generate(route, parameters, Target::Path);
        address.map_err(|error| thrown(&error))
    }

    fn item(&self, entry: Entry<'_>) -> Outcome<Item> {
        Ok(Item {
            key: entry.key.to_owned(),
            uri: Some(self.address(entry.route, entry.parameters)?),
            extras: php_array!["name" => self.text(entry.label)?, "icon" => entry.icon],
            children: Vec::new(),
        })
    }

    fn heading(&self, key: &str, label: &str, icon: &str) -> Outcome<Item> {
        let name = self.text(label)?;
        Ok(Item {
            key: key.to_owned(),
            extras: php_array!["name" => name, "type" => "separator", "icon" => icon],
            ..Item::default()
        })
    }

    /// `createAdminMenu()`.
    fn menu(&self) -> Outcome<Item> {
        let mut menu = Item::default();
        if self.may("dashboard")? {
            let icon = "fa-tachometer-alt";
            let entry = Entry::new("Dashboard", "caption.dashboard", icon, "bolt_dashboard");
            menu.add(self.item(entry)?);
        }
        menu.add(self.heading("Content", "caption.content", "fa-file")?);
        self.add_content_types(&mut menu)?;
        self.add_other_content_types(&mut menu)?;
        if self.may("extensionmenus")? {
            for extension in self.services.extensions() {
                if let Some(add) = extension.menu {
                    add(&mut menu)?;
                }
            }
        }
        menu.add(self.heading("Settings", "caption.settings", "fa-wrench")?);
        for (slug, submenu) in [
            ("configuration", configuration()),
            ("maintenance", maintenance()),
            ("filemanagement", files()),
        ] {
            let mut item = self.item(submenu.entry.with("slug", slug))?;
            item.extras.insert("slug", slug.into());
            for (permission, entry) in submenu.children {
                if self.may(permission)? {
                    item.add(self.item(entry)?);
                }
            }
            if !item.children.is_empty() {
                menu.add(item);
            }
        }
        Ok(menu)
    }

    fn content_types(&self) -> Vec<PhpArray> {
        let types = self
            .config
            .get("contenttypes")
            .map_or_default(|types| arr::cast(&types));
        types.values().map(arr::cast).collect()
    }

    fn may_with(&self, permission: &str, definition: &PhpArray) -> Outcome<bool> {
        let subject = Collection::value(CONTENT_TYPE, definition.clone());
        self.services.is_granted(permission, &subject)
    }

    /// `addContentItems()`: the content types that are in the menu itself.
    fn add_content_types(&self, menu: &mut Item) -> Outcome<()> {
        for definition in self.content_types() {
            let is_shown = matches!(
                definition.get_bytes(b"show_in_menu"),
                Some(Value::Bool(true))
            );
            if !is_shown || !self.may_with(content::MENU_LISTING, &definition)? {
                continue;
            }
            let part = |name| arr::isset(&definition, name).cloned().unwrap_or_default();
            let slug = arr::text_of(&definition, "slug");
            let parameters = php_array!["contentType" => slug.as_str()];
            let new = if self.may_with(content::CREATE, &definition)? {
                self.address("bolt_content_new", parameters.clone())?.into()
            } else {
                Value::Null
            };
            menu.add(Item {
                key: slug.clone(),
                uri: Some(self.address("bolt_content_overview", parameters)?),
                extras: php_array![
                    "name" => part("name"),
                    "singular_name" => part("singular_name"),
                    "slug" => slug.as_str(),
                    "singular_slug" => part("singular_slug"),
                    "icon" => part("icon_many"),
                    "link_new" => new,
                    "singleton" => part("singleton"),
                    "active" => slug == "pages",
                    "submenu" => self.latest_records(&slug)?,
                ],
                children: Vec::new(),
            });
        }
        Ok(())
    }

    /// `addContentOthers()`: the content types below another heading.
    fn add_other_content_types(&self, menu: &mut Item) -> Outcome<()> {
        for definition in self.content_types() {
            let shown = arr::isset(&definition, "show_in_menu");
            if matches!(shown, Some(Value::Bool(true)))
                || !self.may_with(content::VIEW, &definition)?
            {
                continue;
            }
            let label = match shown.filter(|shown| shown.is_truthy()) {
                Some(label) => arr::text(label),
                None => self.text("caption.other_content")?,
            };
            let part = |name| arr::isset(&definition, name).cloned().unwrap_or_default();
            let icon = part("icon_many");
            if menu.child(&label).is_none() {
                let slug = slugify_dashed(&label);
                menu.add(Item {
                    key: label.clone(),
                    uri: Some(self.address("bolt_menupage", php_array!["slug" => slug.as_str()])?),
                    extras: php_array![
                        "name" => label.as_str(),
                        "icon" => icon.clone(),
                        "slug" => slug,
                    ],
                    children: Vec::new(),
                });
            }
            let slug = arr::text_of(&definition, "slug");
            let parameters = php_array!["contentType" => slug.as_str()];
            let child = Item {
                key: slug,
                uri: Some(self.address("bolt_content_overview", parameters)?),
                extras: php_array![
                    "name" => part("name"),
                    "icon" => icon,
                    "singleton" => part("singleton"),
                ],
                children: Vec::new(),
            };
            if let Some(parent) = menu.child(&label) {
                parent.add(child);
            }
        }
        Ok(())
    }

    /// `getLatestRecords()`.
    fn latest_records(&self, slug: &str) -> Outcome<PhpArray> {
        let page = Page {
            number: 1,
            size: LATEST,
        };
        let records = latest(self.services.manager(), &[slug.to_owned()], page)?;
        let mut links = PhpArray::new();
        for record in records.entities::<Content>() {
            match record_link(&record) {
                Ok(link) => drop(links.push(link.into())),
                // A record without a definition must not stop the page.
                Err(error) if is_runtime_exception(&error) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(links)
    }
}

fn is_runtime_exception(error: &Thrown) -> bool {
    error.class == "RuntimeException"
}

fn record_link(record: &Content) -> Outcome<PhpArray> {
    let edit_link = presentation::user_link(record, UserLink::Edit)?;
    Ok(php_array![
        "id" => record.id()?.map_or(Value::Null, Value::from),
        "name" => presentation::title(record, None, 120)?,
        "editLink" => edit_link.map_or(Value::Null, Value::from),
        "icon" => record.content_type_icon()?,
    ])
}

/// An item that opens a file of the configuration.
fn config_file<'a>(key: &'a str, label: &'a str, icon: &'a str, file: &str) -> Entry<'a> {
    Entry::new(key, label, icon, "bolt_file_edit")
        .with("location", "config")
        .with("file", file)
}

/// An item that opens a folder.
fn folder<'a>(key: &'a str, label: &'a str, icon: &'a str, location: &str) -> Entry<'a> {
    Entry::new(key, label, icon, "bolt_filemanager").with("location", location)
}

fn configuration() -> Submenu<'static> {
    let (key, label) = ("Configuration", "caption.configuration");
    let files = [
        (
            "Main configuration",
            "caption.main_configuration",
            "fa-cog",
            "/bolt/config.yaml",
        ),
        (
            "ContentTypes",
            "caption.contenttypes",
            "fa-object-group",
            "/bolt/contenttypes.yaml",
        ),
        (
            "Taxonomies",
            "caption.taxonomies",
            "fa-tags",
            "/bolt/taxonomy.yaml",
        ),
        (
            "Menu set up",
            "caption.menu_setup",
            "fa-list",
            "/bolt/menu.yaml",
        ),
        (
            "Routing set up",
            "caption.routing_setup",
            "fa-directions",
            "/routes.yaml",
        ),
    ];
    let users = Entry::new(
        "Users &amp; Permissions",
        "caption.users_permissions",
        "fa-users",
        "bolt_users",
    );
    let mut children = vec![("user:list", users)];
    children.extend(files.map(|(key, label, icon, file)| {
        ("managefiles:config", config_file(key, label, icon, file))
    }));
    let all = "caption.all_configuration_files";
    children.push((
        "managefiles:config",
        folder("All configuration files", all, "fa-cogs", "config"),
    ));
    Submenu {
        entry: Entry::new(key, label, "fa-sliders-h", "bolt_menupage"),
        children,
    }
}

/// The page "The Kitchensink" is not in the list: Bolt shows it only in a
/// checkout of its own repository.
fn maintenance() -> Submenu<'static> {
    let entry = |key, label, icon, route| Entry::new(key, label, icon, route);
    Submenu {
        entry: entry(
            "Maintenance",
            "caption.maintenance",
            "fa-tools",
            "bolt_menupage",
        ),
        children: vec![
            (
                "extensions",
                entry(
                    "Extensions",
                    "caption.extensions",
                    "fa-plug",
                    "bolt_extensions",
                ),
            ),
            (
                "systemlog",
                entry(
                    "Log viewer",
                    "caption.logviewer",
                    "fa-clipboard",
                    "bolt_logviewer",
                ),
            ),
            (
                "api_admin",
                entry("Bolt API", "caption.api", "fa-code", "api_entrypoint"),
            ),
            (
                "clearcache",
                entry(
                    "Clear the cache",
                    "caption.clear_cache",
                    "fa-eraser",
                    "bolt_clear_cache",
                ),
            ),
            (
                "translation",
                entry(
                    "Translations",
                    "caption.translations",
                    "fa-language",
                    "translation_index",
                ),
            ),
            (
                "about",
                entry("About Bolt", "caption.about_bolt", "fa-award", "bolt_about"),
            ),
        ],
    }
}

fn files() -> Submenu<'static> {
    Submenu {
        entry: Entry::new(
            "File Management",
            "caption.file_management",
            "fa-folder-open",
            "bolt_menupage",
        ),
        children: vec![
            (
                "managefiles:files",
                folder(
                    "Uploaded files",
                    "caption.uploaded_files",
                    "fa-archive",
                    "files",
                ),
            ),
            (
                "managefiles:themes",
                folder(
                    "View/edit Templates",
                    "caption.view_edit_templates",
                    "fa-scroll",
                    "themes",
                ),
            ),
        ],
    }
}
