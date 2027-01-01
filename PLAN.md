# Plan

The port follows bolt/core 6.1.10 on Symfony 6.4, Doctrine ORM 3 and Twig 3.
The original has about 29,000 lines of PHP, 59 routes, 94 templates for the
editors, and themes with about 30 templates.

## Phases

1. **Public pages** (ready). Configuration files, database entities, content
   queries with `{% setcontent %}`, routes, and the pages of the theme
   `base-2021`: homepage, lists, records, taxonomies, search, errors.
2. **Sign-in and dashboard** (ready). Sign-in, remember-me, permissions, the
   menus and the lists of records.
3. **Editor** (ready). All field types, storage with translations, status changes,
   duplicates, deletion, relations and taxonomies.
4. **Administration** (ready). Users, profile, password reset, media, file
   manager and file editor, uploads, embeds, logs, translations, maintenance
   mode, extensions and the widgets of the dashboard.
5. **Images** (ready). Thumbnails.
6. **API** (ready). The routes of API Platform that Bolt has: JSON-LD, JSON:API, JSON,
   the documents for clients and GraphQL.
7. **Console** (ready). The commands, the installation of the database, its updates
   and the test content.

A phase is ready when its pages are the same as those of the original for a
site with test content, and each remaining difference has a reason.

## Differences and limits

- **Templates are compiled into the program.** The Twig port compiles templates
  when the program is built. A theme is a part of the build, so a change of a
  theme in the browser needs a new build.
- **Twig code in content** (`allow_twig: true`) and a text for
  `template_from_string()` work as in PHP: the program reads them when it runs.
  A field that shows itself is an error, where PHP stops at its memory limit.
  As in PHP, a person who can change such a field can use all functions of Twig.
- **Functions of Twig.** Themes have all functions, filters, tags and tests of
  Bolt and its packages, except for these: `knp_menu_*`, `backtrace`, the filters
  of the profiler of Symfony (such as `abbr_class` and `file_excerpt`) and the
  `doctrine_*` filters. `redirect()` gives an answer with the headers of all
  other pages, where PHP stops the program. An empty list as YAML is `{}`, as in
  Symfony 8, not `{  }`.
- **Collections.** The configuration in a template is a collection of Laravel. It
  has the methods that read it. Those that need a PHP function as an argument,
  that change the collection, and a few rare ones, such as `median` and `zip`,
  are not ported.
- **Dates.** `localdate` of a date field uses the text of the field. In PHP it gives
  error 500.
- **HTML and SVG clean-up** uses Rust libraries, because the licences of the
  original libraries do not permit a translation under the MIT licence.
- **A repeated code in a date format**, such as `MMMM`, gives a repeated text. In
  PHP this gives another text for some languages, because the library there
  reads the format a second time.
- **Notifications for the editors** have no list of PHP functions.
- **A sign-in without a `User-Agent`** gives error 500 in PHP. Here it works.
- **The Redactor and Article editors** are commercial products and are not
  included. The pages ask for their scripts at the same addresses as in PHP, so
  the owner of a licence can put them there.
- **The editor of records.** An action on many records skips those that do not
  exist, where PHP fails. A form for an unknown record gives error 404. The page
  that duplicates a record shows the names and links of the original record; PHP
  shows the number 0 and the word `Array`. The default value of an image or a
  file is stored as an image or a file, not as an object of PHP. Related records
  can be saved again.
- **The editor option `allowEmptyString`** of a constraint, which the example
  configuration of Bolt has, does not exist in Symfony 6.4 or later. Remove it.
- **Extensions in PHP** cannot run. An extension must be ported too, and so must
  the code in `src` of a site: [MIGRATING.md](MIGRATING.md) says how. The three
  that `bolt/project` installs (news, weather and configuration notices on the
  dashboard) are ported. The notices have no checks of PHP itself, such as its
  extensions. The news widget sends only the version of Bolt.
- **Changes work at once.** PHP needs a cleared cache after a change of the
  configuration or of a translation. The list of records for the link button of
  an editor stays in the cache for 30 minutes, as in PHP, but a change of a
  record makes a new one.
- **Users.** The page after a request for a new password always leads back to
  the form. The page About has no data about PHP.
- **Files.** The port refuses to delete the folder of a location itself, where
  Bolt deletes all its files when the request has no path. The address
  `config.maxupload` does not read `php.ini`.
- **Uploads.** An SVG file is cleaned by the crate `svg-hush`. The uploads and
  the lists of the text editors ask for the permission of the location that the
  request names, and refuse a folder outside of it. A request can have only one
  file. A refused file leaves no new folder. A file from an address on the web
  is read only up to the maximum size, and more addresses count as private.
- **Embeds.** The title that goes in the code of a video is escaped; Bolt does
  not escape it. Bolt needs the package `nyholm/psr7` for embeds, but it
  requires this only for its own tests: without it, each embed fails there.
- **Thumbnails.** The pixels are those of GD, and a PNG file has exactly them.
  JPEG, WebP and AVIF files come from other encoders, so their bytes and small
  parts of their colours are different. Transparent colours keep 8 bits, GD has
  7. The size of an image is limited to 50 million pixels. There is no support
  for BMP and TGA. The copies of each location are apart, and the location must
  be one of the configuration.
- **Translations.** Symfony 8 writes other `id` values in XLIFF files, the
  state of a segment and a line `Plural-Forms` in PO files. A request without a
  key gives error 400, where PHP gives 500. When two files have the same
  message, the order is that of their names; in PHP it is that of the file
  system. The option `auto_add_missing_translations` needs the profiler of
  Symfony and is not ported. The last message of a domain cannot be deleted, as
  in PHP.
- **Select fields** with wrong options for a list of records are empty, where
  PHP gives error 500.
- **API, changes.** A `PUT` changes only the members that the document has. In
  Bolt it loses data or gives error 500. The texts of some errors for a wrong
  `id` are different.
- **API, lists.** The filters for the records of a relation work, where PHP gives
  error 500. The value of a field of the type collection or set shows its
  members, where PHP gives an empty list. As in PHP, the fields and relations of
  a record can be read without a permission.
- **API, documents.** The parameter `spec_version` has no effect, and an error at
  `/api/errors` has no HTML page. The pages for people use the scripts of API
  Platform, which are not included.
- **GraphQL.** The texts of errors in a query are those of the crate
  `apollo-compiler`. The changes of records and fields work, where most of them
  fail in PHP; the address of a field is its `id`, not a random value; the
  cursors with `last` are correct. Bolt switches the introspection off, and the
  port has none. There are no uploads and no GraphiQL.
- **Commands.** `bin/console` is the program of the site. `bolt:server` shows how
  to start it. The commands for the PHP container and its packages have no
  meaning here and are not ported: `debug:*`, `secrets:*`,
  `extensions:services` and `assets:install`.
- **Migrations of the database** are SQL files (`migrations/Version*.sql`), not
  PHP classes, so a site can change its database without a new build. A quote
  in a text is written as two quotes. The PHP classes of an old site are not
  read: if its database is current, run `doctrine:migrations:rollup` or
  `doctrine:migrations:version --add --all`. These options are not ported:
  `--configuration`, `--em`, `--conn`, `--namespace`, `--formatted`,
  `--nowdoc`, `--line-length` and `--check-database-platform`.
- **Test content.** With the same `general/fixtures_seed`, the port makes the
  same records, values and relations as PHP. Images are not chosen with the
  seed, as in PHP. `doctrine:fixtures:load --append` works for content types with a
  taxonomy, where PHP stops with an error. The cache of Bolt gives all new
  records the list text of the first one; the port writes the correct text. A
  site without images needs the group `with-images`, which reads them from the
  server of Bolt, or an image in `public/files`. The options `--em` and
  `--purger` are not ported.
- **Databases.** SQLite, MySQL 8.4 and PostgreSQL 17 are compared with PHP. The
  commands make the tables in another order. With MySQL, a filter or a search
  that compares a date with another text finds nothing, where PHP gives error
  500, because the port sends the values apart from the query. With PostgreSQL,
  the first migration and the command `bolt:update-list-format` work, where they
  fail in PHP. Lists for which Bolt asks no order, such as the taxonomies of a
  record, can have another order there on each request, as in PHP.
