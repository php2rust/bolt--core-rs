# Plan

The port follows bolt/core 6.1.10 on Symfony 6.4, Doctrine ORM 3 and Twig 3.
The original has about 29,000 lines of PHP, 59 routes, 94 templates for the
editors, and themes with about 30 templates.

## Phases

1. **Public pages.** Configuration files and database entities (ready), content
   queries with `{% setcontent %}`, routes, and the pages of the theme
   `base-2021`: homepage, lists, records, taxonomies, search, errors.
2. **Sign-in and dashboard.** Sign-in, remember-me, permissions, the menus and
   the lists of records.
3. **Editor.** All field types, storage with translations, status changes,
   duplicates, deletion, relations and taxonomies.
4. **Administration.** Users, profile, password reset, media, file manager and
   file editor, logs, translations, maintenance mode, extensions.
5. **Images.** Thumbnails and uploads.
6. **API.** The routes of API Platform that Bolt has.
7. **Console.** The commands, the installation of the database, its updates
   and the test content.

A phase is ready when its pages are the same as those of the original for a
site with test content, and each remaining difference has a reason.

## Differences and limits

- **Templates are compiled into the program.** The Twig port compiles templates
  when the program is built. A theme is a part of the build, so a change of a
  theme in the browser needs a new build. Twig code in the content of a field
  (`allow_twig: true`) needs an interpreter, which the Twig port does not have
  yet. This is off by default in Bolt.
- **HTML and SVG clean-up** uses Rust libraries, because the licences of the
  original libraries do not permit a translation under the MIT licence.
- **The Redactor editor** is a commercial product and is not included. A plain
  editor takes its place.
- **Extensions in PHP** cannot run. An extension must be ported too.
