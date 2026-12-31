# Plan

The port follows bolt/core 6.1.10 on Symfony 6.4, Doctrine ORM 3 and Twig 3.
The original has about 29,000 lines of PHP, 59 routes, 94 templates for the
editors, and themes with about 30 templates.

## Phases

1. **Public pages** (ready). Configuration files, database entities, content
   queries with `{% setcontent %}`, routes, and the pages of the theme
   `base-2021`: homepage, lists, records, taxonomies, search, errors. The
   functions of the packages that `bolt/core` adds to Twig, such as
   `jasny/twig-extensions`, come later.
2. **Sign-in and dashboard** (ready). Sign-in, remember-me, permissions, the
   menus and the lists of records.
3. **Editor** (ready). All field types, storage with translations, status changes,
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
- **Extensions in PHP** cannot run. An extension must be ported too. The three
  that `bolt/project` installs (news, weather and configuration notices on the
  dashboard) are not ported yet.
