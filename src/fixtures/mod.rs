//! Port of `src/DataFixtures`: test content for a new site.

use std::env;
use std::sync::Arc;

use doctrine_fixtures::{Act, Fixture, Manager, References, Source};
use php2rs_compatibility_tools::value::{PhpArray, Thrown};
use php2rs_doctrine_orm::exception::from_dbal;
use php2rs_doctrine_orm::run_now::run_now;

use crate::entity::{Content, Entity, Media, Outcome, Relation, User};
use crate::files::{FileLocation, media};
use crate::kernel::Application;
use crate::services::Services;
use crate::support::{arr, str};
use crate::{repository, site};

mod array_rand;
mod content;
mod fake_content;
mod fetch;
mod presets;
mod random_records;
mod values;

const CONTENT: &str = "Bolt\\DataFixtures\\ContentFixtures";
const IMAGE_FETCH: &str = "Bolt\\DataFixtures\\ImageFetchFixtures";
const IMAGES: &str = "Bolt\\DataFixtures\\ImagesFixtures";
const RELATIONS: &str = "Bolt\\DataFixtures\\RelationsFixtures";
const TAXONOMIES: &str = "Bolt\\DataFixtures\\TaxonomyFixtures";
const USERS: &str = "Bolt\\DataFixtures\\UserFixtures";
/// The groups of all fixtures but the one that reads images from a server.
const GROUPS: [&str; 2] = ["with-images", "without-images"];
/// The tags that a taxonomy without options gets.
const TAGS: &str = include_str!("tags.txt");

/// The fixtures of a site, for `doctrine:fixtures:load`.
pub(crate) struct Fixtures(pub Application);

impl Source for Fixtures {
    fn database(&self) -> Outcome<String> {
        let manager = self.0.manager()?;
        let name = run_now(async {
            let name = manager.get_connection().get_database().await;
            name.map_err(|error| from_dbal(&error))
        })?;
        Ok(name.as_ref().map_or_default(arr::text))
    }

    fn run(&self, act: Act<'_>) -> Outcome<()> {
        // `getOption()` of `BaseFixture`: the option of this program, which is
        // not there when `bolt:setup` runs the command.
        let append = env::args().any(|argument| argument == "--append");
        self.0.kernel()?.with_services(|services| {
            let content = content::ContentFixtures::new(services.public_folder(), append)?;
            let (fetch, images) = (fetch::ImageFetchFixtures, ImagesFixtures(services));
            let users = UserFixtures { services, append };
            let taxonomies = TaxonomyFixtures { append };
            let fixtures: [&dyn Fixture; 6] = [
                &content,
                &fetch,
                &images,
                &RelationsFixtures,
                &taxonomies,
                &users,
            ];
            let manager: Manager = Arc::clone(services.manager());
            act(&manager, &fixtures)
        })
    }
}

struct UserFixtures<'a> {
    services: &'a Services,
    append: bool,
}

impl UserFixtures<'_> {
    fn user(&self, data: &PhpArray) -> Outcome<User> {
        let user = User::new()?;
        user.write("displayName", arr::text_of(data, "displayname"))?;
        user.set_username(&arr::text_of(data, "username"))?;
        // When users are added to those of a site, nobody knows the passwords.
        let password = match arr::isset(data, "password") {
            Some(password) if !self.append => arr::text(password),
            _ => str::generate_password()?,
        };
        self.services.set_password(&user, &password)?;
        user.write("email", arr::text_of(data, "email"))?;
        user.write("roles", arr::part(data, "roles"))?;
        user.write("locale", "en")?;
        user.write("backendTheme", "default")?;
        user.write("status", arr::text_of(data, "status"))?;
        Ok(user)
    }
}

impl Fixture for UserFixtures<'_> {
    fn class(&self) -> &str {
        USERS
    }

    fn groups(&self) -> &[&str] {
        &GROUPS
    }

    fn load(&self, manager: &Manager, references: &References) -> Outcome<()> {
        let mut taken = Vec::new();
        for user in repository::user::first(manager, 100)? {
            let name = user.identifier()?;
            references.add(&format!("user_{name}"), user.object())?;
            taken.extend([name, arr::text(&user.read("email")?)]);
        }
        for data in presets::parse(include_str!("users.yaml"))?.values() {
            let data = arr::cast(data);
            let name = arr::text_of(&data, "username");
            if taken.contains(&name) {
                continue;
            }
            let user = self.user(&data)?;
            manager.persist(user.object())?;
            references.add(&format!("user_{name}"), user.object())?;
        }
        run_now(manager.flush())
    }
}

struct TaxonomyFixtures {
    append: bool,
}

impl Fixture for TaxonomyFixtures {
    fn class(&self) -> &str {
        TAXONOMIES
    }

    fn groups(&self) -> &[&str] {
        &GROUPS
    }

    fn load(&self, manager: &Manager, references: &References) -> Outcome<()> {
        if self.append {
            return Ok(());
        }
        let mut order = 1;
        for definition in site::current()?.section("taxonomies").values() {
            let definition = arr::cast(definition);
            let kind = arr::text_of(&definition, "slug");
            let options: PhpArray = if arr::is_empty(&definition, "options") {
                TAGS.lines().map(|tag| (tag, tag.into())).collect()
            } else {
                arr::part(&definition, "options")
            };
            for (key, name) in &options {
                let slug = arr::key_text(key);
                let mut sort_order = 0;
                if !arr::is_empty(&definition, "has_sortorder") {
                    sort_order = order;
                    order += 1;
                }
                let name = arr::text(name);
                let taxonomy = repository::taxonomy::find_or_new(
                    manager,
                    &kind,
                    &slug,
                    Some(&name),
                    sort_order,
                )?;
                manager.persist(taxonomy.object())?;
                let reference = format!("taxonomy_{kind}_{}", str::slug(&slug));
                references.add(&reference, taxonomy.object())?;
            }
        }
        run_now(manager.flush())
    }
}

struct ImagesFixtures<'a>(&'a Services);

impl Fixture for ImagesFixtures<'_> {
    fn class(&self) -> &str {
        IMAGES
    }

    fn groups(&self) -> &[&str] {
        &GROUPS
    }

    fn load(&self, manager: &Manager, references: &References) -> Outcome<()> {
        let site = site::current()?;
        let Some(location) = FileLocation::of(site.config(), "files")? else {
            return Ok(());
        };
        for file in random_records::images(&location.folder)? {
            let title = faker::sentence(6, true);
            let media: Media = media::of_file(self.0, site.config(), &location, &file)
                .map_err(|error| Thrown::new("RuntimeException", error.to_string(), 0))?;
            media.write("title", title)?;
            let author: User = random_records::entity(references, "")?;
            media.write("author", author.value())?;
            media.write("description", faker::paragraphs(3).join("\n\n"))?;
            media.write("copyright", "© Unsplash")?;
            manager.persist(media.object())?;
        }
        run_now(manager.flush())
    }
}

struct RelationsFixtures;

impl RelationsFixtures {
    /// How many relations each pair of content types gets.
    const AMOUNT: usize = 15;
}

impl Fixture for RelationsFixtures {
    fn class(&self) -> &str {
        RELATIONS
    }

    fn groups(&self) -> &[&str] {
        &GROUPS
    }

    fn dependencies(&self) -> &[&str] {
        &[USERS, TAXONOMIES, CONTENT]
    }

    fn load(&self, manager: &Manager, references: &References) -> Outcome<()> {
        for content_type in site::current()?.section("contenttypes").values() {
            let content_type = arr::cast(content_type);
            let from = format!("content_{}", arr::text_of(&content_type, "slug"));
            for to in arr::part(&content_type, "relations").keys() {
                let to = format!("content_{}", arr::key_text(to));
                for _ in 0..Self::AMOUNT {
                    let source: Content = random_records::entity(references, &from)?;
                    let target: Content = random_records::entity(references, &to)?;
                    manager.persist(Relation::new(&source, &target)?.object())?;
                }
            }
        }
        run_now(manager.flush())
    }
}
