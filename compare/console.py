#!/usr/bin/env python3
"""Compares the commands of the port with those of Bolt: the exit code, the
output, the rows of the database and the files of the site.

    python3 compare/console.py [--show N] [--only TEXT]

BOLT_PHP_CONSOLE is the command that starts `bin/console` of a site, such as
`docker exec -i -w /site bolt timeout 20 php bin/console`, and BOLT_RUST_CONSOLE
that of the port. BOLT_PHP_FOLDER and BOLT_RUST_FOLDER are the folders of their
sites, with the database in `var/data/bolt.sqlite`. Before each case the program
makes both folders the same as BOLT_START_FOLDER, without `vendor` and the
caches; the port gets the migrations as SQL files. Do not give it the folder of a site that you use.
"""

import argparse
import concurrent.futures
import difflib
import os
import pathlib
import re
import shlex
import shutil
import sqlite3
import subprocess
import sys

CONSOLES = [shlex.split(os.environ[f"BOLT_{name}_CONSOLE"]) for name in ("PHP", "RUST")]
FOLDERS = [pathlib.Path(os.environ[f"BOLT_{name}_FOLDER"]) for name in ("PHP", "RUST")]
START = pathlib.Path(os.environ["BOLT_START_FOLDER"])
DATABASE = "var/data/bolt.sqlite"
KEPT = {"vendor", "var/cache", "var/log", "var/sessions"}
# How Symfony 8 writes many spaces.
SPACES = re.compile(r"\x1b\[(\d+)X\x1b\[\1C")
CHANGING = [
    # Symfony 8 moves the cursor where Symfony 6.4 writes spaces.
    (re.compile(r"\x1b\[(\?25[lh]|\d+[GXC]|0?J|K)"), ""),
    # The help texts of the port have no `php`.
    (re.compile(r"\bphp (?=bin/console)"), ""),
    # Where the error is: the port has no lines of PHP files.
    (re.compile(r"In [\w.()'/ -]+ line [\w/]+:"), "In FILE:"),
    (re.compile(r"(?m)^\d\d:\d\d:\d\d (CRITICAL|ERROR|WARNING) .*\n"), ""),
    (re.compile(r"(?m)^\[?\d{4}-\d\d-\d\dT.*(CRITICAL|ERROR).*\n"), ""),
    # Bolt shows a name here that is not that of the command.
    (re.compile(r"app:delete-user"), "bolt:delete-user"),
    # The parts of `bolt:info` that name the program.
    (re.compile(r"(?m)^ \* (PHP version|Memory limit): .*\n"), ""),
    (re.compile(r"(Install type|Symfony version): .*"), r"\1: X"),
    (re.compile(r"(?<=sqlite )3\.[\d.]+"), "X"),
    (re.compile(r"Symfony [\d.]+.*"), "Symfony"),
    # The RFC that an address must obey.
    (re.compile(r"RFC (2822|5322)"), "RFC"),
    # The commands for migrations: options that choose a file with settings, a
    # connection or the form of the PHP code, and the folder of the site.
    (re.compile(r" *\[--(configuration|em|conn|namespace|formatted|nowdoc|line-length|check-database-platform|purger)\b[^\]]*\]+"), ""),
    (re.compile(r'"[^"]*(?=/migrations/Version)'), '"SITE'),
    # Proposed passwords, hashes and used resources.
    (re.compile(r"(?m)(?<=^ Password \(input is hidden\) \[).*(?=\]:)"), "PASSWORD"),
    (re.compile(r"\$2y\$\d\d\$[\w./]{53}"), "HASH"),
    (re.compile(r"(Version(20\d{12}))\.(php|sql)"), r"\1.FILE"),
    (re.compile(r"took [\d.]+ms(, used \S+ memory)?"), "took TIME"),
    (re.compile(r"(?<=File Generated on ).*"), "TIME"),
    (re.compile(r"finished in [\d.]+ms, used \S+ memory,"), "finished in TIME,"),
    (re.compile(r"finished in [\d.]+ms,"), "finished in TIME,"),
    (re.compile(r"[\d.]+ ms( / Consumed memory: [\d.]+\s+(// )?MB)?"), "RESOURCES"),
]
# The options that all commands have.
GENERAL_OPTION = re.compile(r"  (-\w(\|vv\|vvv)?,|   ) --(help|quiet|silent|version|ansi|no-interaction|verbose|env|no-debug|profile|configuration|em|conn|namespace|formatted|nowdoc|line-length|check-database-platform|purger)\b")
# The order of the classes is that of the files in PHP, which is any order.
UNORDERED = ("doctrine:fixtures:load", "doctrine:mapping:info", "doctrine:schema:create --dump-sql", "doctrine:schema:drop --dump-sql")
# Different for a good reason, which PLAN.md gives.
KNOWN = {
    "bolt:add-user --developer": "PHP stops with a TypeError when the name is empty.",
    "doctrine:mapping:describe User": "The order of the classes.",
    "doctrine:schema:create": "The first table that is there: the order of the classes.",
    "extensions:configure --remove-services": "The port has no such files.",
    "help extensions:configure": "The port has no such files.",
    "security:hash-password secret12": "Symfony 8 warns about the argument.",
    r"security:hash-password secret12 'Bolt\Entity\User'": "Symfony 8 warns about the argument.",
    "lint:yaml nothing.yaml": "Symfony 8 has more options.",
    "lint:yaml": "Symfony 8 has more options.",
    "help lint:yaml": "Symfony 8 has more options.",
    "help lint:xliff": "The text of Symfony 8.",
    "help security:hash-password": "The text of Symfony 8.",
    "help bolt:add-user --format=json": "The general options.",
    "help bolt:list-users --format=json": "The general options.",
    "list bolt": "The general options, and the text of `bolt:server`.",
    "bolt:delete-user nobody -v": "The port has no lines of PHP files.",
    "doctrine:migrations:migrate -n -v": "The port has no lines of PHP files, for the migration that fails.",
}
HASH = re.compile(r"^\$2y\$\d\d\$[\w./]{53}$")
SECRET = re.compile(r"(APP_SECRET=)\w+")
# The version of a new migration, but not those of MIGRATIONS.
STAMP = re.compile(r"(?<=Version)20\d{12}(?<!00000\d)")
NOW = re.compile(r"^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d$")


# More migrations for the commands that run them: the description, whether it
# has a transaction, and the statements of both directions.
MIGRATIONS = {
    "Version20270101000001": ("", True, ["CREATE TABLE extra_a (id INTEGER NOT NULL)"], ["DROP TABLE extra_a"]),
    "Version20270101000002": ("Add the names; 'x'", True, ["ALTER TABLE extra_a ADD name CLOB DEFAULT 'a;''b' NOT NULL", "INSERT INTO extra_a VALUES (1, 'it''s')"], ["ALTER TABLE extra_a DROP name"]),
    "Version20270101000003": ("Nothing to do", True, [], []),
    "Version20270101000004": ("No transaction", False, ["CREATE INDEX extra_i ON extra_a (id)"], ["DROP INDEX extra_i"]),
}
# One that fails after its first statement.
WRONG = {"Version20270101000001": ("Wrong", True, ["CREATE TABLE extra_a (id INTEGER)", "DROP TABLE nothing"], [])}


def case(line, answers=None, migrations=None):
    """Commands with `&&` between them, the input of each command, and the
    migrations that are in the folder of the site before the commands."""
    return line, answers, migrations or {}


USERS = [
    case("bolt:list-users"),
    case("bolt:list-users --max-results=2"),
    case("bolt:list-users --max-results=0"),
    case("bolt:list-users --max-results=x"),
    case("bolt:list-users --send-to=not-an-address"),
    case("bolt:list-users extra"),
    case("bolt:list-users --nope"),
    case("bolt:add-user new secret12 new@example.org 'New User' -n"),
    case("bolt:add-user new secret12 new@example.org 'New User' --admin -n"),
    case("bolt:add-user new secret12 new@example.org 'New User' --developer -n"),
    case("bolt:add-user new secret12 new@example.org 'New User' --admin --developer -n"),
    case("bolt:add-user new secret12 new@example.org 'New User' -n -v"),
    case("bolt:add-user new secret12 not-an-address 'New User' -n"),
    case("bolt:add-user new secret12 '' 'New User' -n"),
    case("bolt:add-user new x new@example.org 'New User' -n"),
    case("bolt:add-user 'New User!' secret12 new@example.org N -n"),
    case("bolt:add-user admin secret12 new@example.org 'New User' -n"),
    case("bolt:add-user new secret12 admin@example.org 'New User' -n"),
    case("bolt:add-user", "new\nsecret12\nnew@example.org\nNew User\n"),
    case("bolt:add-user --developer", "\nnew\nsecret12\nnew@example.org\nNew User\n"),
    case("bolt:add-user", "a\nnew\nx\nsecret12\nnope\nnew@example.org\nN\nNew User\n"),
    case("bolt:add-user new", "secret12\nnew@example.org\nNew User\n"),
    case("bolt:add-user new secret12 new@example.org", "New User\n"),
    case("bolt:delete-user eddie"),
    case("bolt:delete-user eddie -n"),
    case("bolt:delete-user nobody"),
    case("bolt:delete-user"),
    case("bolt:delete-user", "eddie\n"),
    case("bolt:delete-user", "\neddie\n"),
    case("bolt:delete-user admin"),
    case("bolt:reset-password eddie secret12"),
    case("bolt:reset-password eddie x"),
    case("bolt:reset-password nobody secret12"),
    case("bolt:reset-password eddie", "secret12\n"),
    case("bolt:reset-password", "eddie\nsecret12\n"),
    case("bolt:reset-password -n"),
]
SITE = [
    case("bolt:info"),
    case("bolt:welcome", "n\n"),
    case("bolt:reset-secret"),
    case("extensions:list"),
    case("extensions:show"),
    case("extensions:show BoltNewsWidget"),
    case("extensions:show bolt/newswidget"),
    case(r"extensions:show 'Bolt\NewsWidget\Extension'"),
    case("extensions:show Dashboard", "0\n"),
    case("extensions:configure"),
    case("extensions:configure --with-config"),
    case("extensions:configure --remove-services"),
    case("bolt:update-list-format"),
    case("cache:list-format-clear"),
    case("cache:thumbs"),
    case("bolt:copy-assets"),
    case("bolt:copy-themes", "n\n"),
]
PACKAGES = [
    case("dbal:run-sql 'SELECT id, username, status FROM bolt_user'"),
    case("dbal:run-sql 'SELECT id, title FROM nothing'"),
    case("dbal:run-sql \"UPDATE bolt_user SET status = 'x' WHERE id = 6\""),
    case("dbal:run-sql"),
    case("doctrine:mapping:info"),
    case("doctrine:mapping:describe User"),
    case(r"doctrine:mapping:describe 'Bolt\Entity\Content'"),
    case("doctrine:mapping:describe Nothing"),
    case(r"doctrine:query:dql 'SELECT u.id, u.username FROM Bolt\Entity\User u ORDER BY u.id' --hydrate=array"),
    case(r"doctrine:query:dql 'SELECT u.id FROM Bolt\Entity\User u' --max-result=2 --first-result=1 --hydrate=scalar"),
    case(r"doctrine:query:dql 'SELECT u FROM Bolt\Entity\User u' --show-sql"),
    case("doctrine:query:dql 'SELECT x'"),
    case("doctrine:schema:validate"),
    case("doctrine:schema:validate --skip-sync"),
    case("doctrine:schema:validate --skip-mapping -v"),
    case("doctrine:schema:update --dump-sql"),
    case("doctrine:schema:update --force"),
    case("doctrine:schema:update"),
    case("doctrine:schema:create --dump-sql"),
    case("doctrine:schema:create"),
    case("doctrine:schema:drop --dump-sql"),
    case("doctrine:schema:drop"),
    case("doctrine:schema:drop --force"),
    case("doctrine:schema:drop --force --full-database"),
    case("security:hash-password secret12"),
    case("security:hash-password secret12 -n"),
    case(r"security:hash-password secret12 'Bolt\Entity\User'"),
    case("security:hash-password -n"),
    case("lint:yaml config/bolt"),
    case("lint:yaml config/bolt --format=json"),
    case("lint:yaml nothing.yaml"),
    case("lint:yaml -", "a: b: c\n"),
    case("lint:yaml -", "a: [1, 2\n"),
    case("lint:yaml"),
    case("lint:xliff translations"),
    case("lint:xliff -", "<xliff><a></xliff>\n"),
    case("mailer:test"),
    case("mailer:test -n"),
]
DM = "doctrine:migrations"
FIRST, SECOND, LAST = (rf"'DoctrineMigrations\Version2027010100000{number}'" for number in (1, 2, 4))
SETUP = [
    *(
        case(line, None, MIGRATIONS)
        for line in [
            f"{DM}:status", f"{DM}:list", f"{DM}:up-to-date", f"{DM}:up-to-date -l", f"{DM}:up-to-date -u",
            f"{DM}:current", f"{DM}:latest", f"{DM}:sync-metadata-storage",
            f"{DM}:migrate -n", f"{DM}:migrate -n -v", f"{DM}:migrate -n -vv", f"{DM}:migrate -n --dry-run",
            f"{DM}:migrate -n --dry-run --query-time", f"{DM}:migrate -n --query-time", f"{DM}:migrate -n next",
            f"{DM}:migrate -n current+2", f"{DM}:migrate -n current+9", f"{DM}:migrate -n current",
            f"{DM}:migrate -n nothing", f"{DM}:migrate -n {FIRST}", f"{DM}:migrate -n --all-or-nothing",
            f"{DM}:migrate -n {SECOND} --all-or-nothing", f"{DM}:migrate -n --all-or-nothing --no-all-or-nothing",
            f"{DM}:migrate -n --write-sql=out.sql", f"{DM}:migrate -n --write-sql=nothing/out.sql",
            f"{DM}:migrate -n --write-sql=out.sql --dry-run -v", f"{DM}:migrate -n first --dry-run",
            f"{DM}:migrate -n && {DM}:migrate -n", f"{DM}:migrate -n && {DM}:migrate -n next",
            f"{DM}:migrate -n && {DM}:migrate -n prev", f"{DM}:migrate -n && {DM}:migrate -n {FIRST} -vv",
            f"{DM}:migrate -n && {DM}:migrate -n current-2 && {DM}:status",
            f"{DM}:migrate -n && {DM}:up-to-date && {DM}:status", f"{DM}:migrate -n && {DM}:current",
            f"{DM}:execute -n {FIRST}", f"{DM}:execute -n {FIRST} {SECOND} --up", f"{DM}:execute -n nothing",
            f"{DM}:execute -n {FIRST} --dry-run", f"{DM}:execute -n {FIRST} --write-sql=out.sql", f"{DM}:execute -n",
            f"{DM}:migrate -n && {DM}:execute -n {SECOND} --down", f"{DM}:execute -n {SECOND} --down",
            f"{DM}:version -n --add {FIRST}", f"{DM}:version -n --add --all", f"{DM}:version -n --delete --all",
            f"{DM}:version -n --delete {FIRST}", f"{DM}:version -n --add {FIRST} && {DM}:version -n --add {FIRST}",
            f"{DM}:version -n --add --range-from={FIRST} --range-to={SECOND} && {DM}:list",
            f"{DM}:version -n --add --range-from={FIRST}", f"{DM}:version -n --add --all --range-from={FIRST}",
            f"{DM}:version -n --add", f"{DM}:version -n {FIRST}", f"{DM}:version -n --add nothing",
            f"{DM}:version -n --delete nothing", f"{DM}:rollup -n", f"{DM}:diff -n", f"{DM}:dump-schema -n",
            f"{DM}:diff -n --from-empty-schema",
        ]
    ),
    *(case(f"{DM}:{line}", answers, MIGRATIONS) for line in ["migrate", "execute " + FIRST, "version --add --all", "diff --from-empty-schema"] for answers in ["yes\n", "no\n", ""]),
    *(case(f"{DM}:{line}", None, WRONG) for line in ["migrate -n", "migrate -n -v", "migrate -n --all-or-nothing", f"execute -n {FIRST}"]),
    *(
        case(line)
        for line in [
            f"{DM}:status", f"{DM}:list", f"{DM}:up-to-date", f"{DM}:latest", f"{DM}:generate", f"{DM}:diff",
            f"{DM}:diff --allow-empty-diff", f"{DM}:diff --from-empty-schema",
            f"{DM}:diff --from-empty-schema --filter-expression=/user/", f"{DM}:diff --filter-expression=/user/",
            f"{DM}:migrate -n", f"{DM}:migrate -n first", f"{DM}:migrate -n first -vv", f"{DM}:rollup -n",
            "doctrine:schema:drop --force --full-database && doctrine:migrations:status",
            "doctrine:schema:drop --force --full-database && doctrine:migrations:list",
            "doctrine:schema:drop --force --full-database && doctrine:migrations:version -n --add --all",
            "doctrine:schema:drop --force --full-database && doctrine:migrations:diff",
            "doctrine:schema:drop --force --full-database && doctrine:migrations:dump-schema",
            "doctrine:schema:drop --force --full-database && doctrine:migrations:migrate -n",
        ]
    ),
]
COMMANDS = [
    "bolt:add-user", "bolt:copy-assets", "bolt:copy-themes", "bolt:delete-user", "bolt:info", "bolt:list-users",
    "bolt:reset-password", "bolt:reset-secret", "bolt:update-list-format", "bolt:welcome", "cache:clear",
    "cache:list-format-clear", "cache:thumbs", "dbal:run-sql", "doctrine:mapping:info", "doctrine:query:dql",
    "doctrine:schema:create", "doctrine:schema:drop", "doctrine:schema:update", "doctrine:schema:validate",
    *(f"doctrine:migrations:{name}" for name in ("diff", "migrate", "execute", "status", "list", "up-to-date", "current", "latest", "version", "generate", "rollup", "dump-schema", "sync-metadata-storage")),
    "extensions:configure", "extensions:list", "extensions:show", "lint:xliff", "lint:yaml", "mailer:test",
    "security:hash-password",
]
GENERAL = [
    *(case(f"help {name}") for name in COMMANDS),
    *(case(f"help {name} --format=json") for name in ["bolt:add-user", "bolt:list-users"]),
    *(case(f"{line} --ansi", "n\n") for line in ["bolt:list-users", "bolt:info", "bolt:welcome", "extensions:list"]),
    case("bolt:list-users -q"),
    case("bolt:delete-user nobody -v"),
    case("bolt:list-user"),
    case("bolt:nothing"),
    case("nothing"),
    case("list bolt"),
    case("b:list-users"),
]
CASES = USERS + SITE + PACKAGES + SETUP + GENERAL


def errors(lines):
    """Symfony 8 breaks long messages between words, and Symfony 6.4 in them.
    An error with the same text as the one that it caused shows one time."""
    blocks = [[]]
    for line in lines:
        if line.startswith("  "):
            blocks[-1].append(line.strip())
        elif line and line != "In FILE:":
            blocks += [[line], []]
        elif blocks[-1]:
            blocks.append([])
    shown = []
    for block in map("".join, blocks):
        block = block.replace(" ", "")
        if block and block not in shown:
            shown.append(block)
    return shown


def rows(path):
    """The rows of all tables, and the tables themselves."""
    found = set()
    with sqlite3.connect(path) as database:
        tables = database.execute("SELECT name, sql FROM sqlite_master").fetchall()
        found.update(f"table {name}: {sql}" for name, sql in tables)
        for name in database.execute("SELECT name FROM sqlite_master WHERE type = 'table'").fetchall():
            for row in database.execute(f'SELECT * FROM "{name[0]}"'):
                # The time of a migration is that of the computer.
                row = [*row[:2], "MS"] if name[0].startswith("doctrine_migration") and row[2] is not None else row
                found.add(f"{name[0]} {[readable(cell) for cell in row]}")
    return found


def readable(cell):
    if isinstance(cell, str) and HASH.match(cell):
        return "HASH"
    if isinstance(cell, str) and NOW.match(cell):
        return "TIME"
    return cell


def text(output):
    output = SPACES.sub(lambda found: " " * int(found[1]), output)
    for pattern, replacement in CHANGING:
        output = pattern.sub(replacement, output)
    output = STAMP.sub("STAMP", output)
    # A box is as wide as its text, and a changed value moves the borders.
    return [line.rstrip() for line in output.splitlines()]


def files(folder):
    """The files of a site with their size and time, without those in KEPT."""
    found = {}
    for path, folders, names in folder.walk():
        folders[:] = [name for name in folders if str((path / name).relative_to(folder)) not in KEPT]
        for name in names:
            relative = str((path / name).relative_to(folder))
            if relative not in KEPT:
                about = (path / name).lstat()
                found[relative] = (about.st_size, about.st_mtime_ns)
    return found


def php_text(text):
    return "'" + text.replace("\\", "\\\\").replace("'", "\\'") + "'"


def php_migration(name, about):
    description, transactional, up, down = about
    up, down = ("\n".join(f"$this->addSql({php_text(each)});" for each in side) for side in (up, down))
    return f"""<?php
namespace DoctrineMigrations;
final class {name} extends \\Doctrine\\Migrations\\AbstractMigration {{
public function getDescription(): string {{ return {php_text(description)}; }}
public function isTransactional(): bool {{ return {str(transactional).lower()}; }}
public function up(\\Doctrine\\DBAL\\Schema\\Schema $schema): void {{ {up} }}
public function down(\\Doctrine\\DBAL\\Schema\\Schema $schema): void {{ {down} }}
}}
"""


def sql_migration(about):
    description, transactional, up, down = about
    up, down = ("".join(f"{each};\n" for each in side) for side in (up, down))
    transactional = "" if transactional else "-- transactional: no\n"
    return f"-- description: {description}\n{transactional}\n-- up\n{up}\n-- down\n{down}"


def statements(path):
    """The statements of a migration, of both directions."""
    held = path.read_text()
    if path.suffix == ".php":
        sides = held.partition("function down")[::2]
        return [[re.sub(r"\\(.)", r"\1", each) for each in re.findall(r"addSql\('((?:[^'\\]|\\.)*)'\)", side)] for side in sides]
    sides = held.partition("\n-- down")[::2]
    return [re.findall(r"(?m)^(?!--)(.+);$", side) for side in sides]


def new_migrations(folder, extra):
    """The migrations that the commands made."""
    known = {path.stem for path in (START / "migrations").glob("Version*")} | extra.keys()
    paths = sorted(path for path in (folder / "migrations").glob("Version*") if path.stem not in known)
    return [f"{direction} {each}" for path in paths for direction, side in zip(("up", "down"), statements(path)) for each in side or ["nothing"]]


def add_migrations(side, folder, extra):
    """PHP has classes, and the port SQL files."""
    extra = dict(extra)
    folder = folder / "migrations"
    if side == 1:
        for path in folder.glob("*.php"):
            extra[path.stem] = ("", True, *statements(path))
            path.unlink()
    for name, about in extra.items():
        written = php_migration(name, about) if side == 0 else sql_migration(about)
        (folder / f"{name}{('.php', '.sql')[side]}").write_text(written)


def reset(folder):
    wanted, present = files(START), files(folder)
    for name in present.keys() - wanted.keys():
        (folder / name).unlink()
    for name, about in wanted.items():
        if present.get(name) != about:
            (folder / name).parent.mkdir(parents=True, exist_ok=True)
            (folder / name).unlink(missing_ok=True)
            shutil.copy2(START / name, folder / name, follow_symlinks=False)


def content(path):
    if path.is_symlink():
        return str(path.readlink()).encode()
    return path.read_bytes() if path.exists() else b""


def changed_files(folder):
    """The lines of the files that a command changed."""
    lines = []
    before, after = files(START), files(folder)
    for name in sorted(before.keys() | after.keys()):
        if name.startswith((DATABASE, "migrations/Version")):
            continue
        if name not in after:
            lines.append(f"- {name}")
            continue
        if after[name] == before.get(name):
            continue
        old, new = (content(site / name) for site in (START, folder))
        if old != new:
            old, new = (held.decode(errors="replace").splitlines() for held in (old, new))
            lines.append(f"+ {name}")
            lines += list(difflib.unified_diff(old, new, lineterm="", n=0))[3:]
    lines = [SECRET.sub(r"\1X", STAMP.sub("STAMP", line)) for line in lines]
    return [re.sub(r"(?<=File Generated on ).*", "TIME", line) for line in lines]


def comparable(line, output):
    """The output without what is different in all commands."""
    if line in UNORDERED:
        return sorted(output)
    if line == f"{DM}:status":
        # The port has no classes to show, and the columns follow their length.
        shown = [re.sub(r"^\| (Storage|Database)\b", "|", re.sub(r"[ -]+", " ", row)) for row in output]
        return [row for row in shown if not re.match(r"^\| \| (Type|Driver) |^\| Migration Namespaces", row)]
    if not line.startswith("help "):
        return output
    # The widths of the columns follow the longest option.
    # Commands with only general options say so in PHP.
    output = [row.removesuffix(" [options]") for row in output if row]
    shown = [re.sub(r"(?<=\S)  +", "  ", row) for row in output if not GENERAL_OPTION.match(row)]
    return shown


def run(side, line, answers):
    result = subprocess.run(
        [*CONSOLES[side], *shlex.split(line)],
        input=(answers or "").encode(),
        capture_output=True,
        timeout=300,
        check=False,
    )
    return [
        f"exit code {result.returncode}",
        *comparable(line, text(result.stdout.decode(errors="replace"))),
        "errors:",
        *errors(text(result.stderr.decode(errors="replace"))),
    ]


def start(side, line, answers, migrations):
    folder = FOLDERS[side]
    reset(folder)
    add_migrations(side, folder, migrations)
    output = [row for each in line.split(" && ") for row in run(side, each, answers)]
    before, after = rows(START / DATABASE), rows(folder / DATABASE)
    changes = sorted(f"- {row}" for row in before - after) + sorted(f"+ {row}" for row in after - before)
    return [
        *output,
        "database:",
        *changes,
        "files:",
        *changed_files(folder),
        *new_migrations(folder, migrations),
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--show", type=int, default=20)
    parser.add_argument("--only", default="")
    parser.add_argument("--known", action="store_true", help="show the known differences too")
    options = parser.parse_args()
    cases = [each for each in CASES if options.only in each[0]]
    different = known = 0
    with concurrent.futures.ThreadPoolExecutor(2) as both:
        for line, answers, migrations in cases:
            php, rust = both.map(lambda side: start(side, line, answers, migrations), (0, 1))
            if php == rust:
                continue
            if line in KNOWN and not options.known:
                known += 1
                continue
            different += 1
            print(f"DIFFERENT {line} {answers!r}")
            shown = list(difflib.unified_diff(php, rust, "php", "rust", lineterm="", n=0))[2:]
            print("\n".join(f"    {row[:200]}" for row in shown[: options.show]))
    print(f"{len(cases)} cases, {different} different, {known} known")
    sys.exit(different > 0)


if __name__ == "__main__":
    main()
