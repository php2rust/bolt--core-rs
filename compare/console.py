#!/usr/bin/env python3
"""Compares the commands of the port with those of Bolt: the exit code, the
output, the rows of the database and the files of the site.

    python3 compare/console.py [--show N] [--only TEXT]

BOLT_PHP_CONSOLE is the command that starts `bin/console` of a site, such as
`docker exec -i -w /site bolt timeout 20 php bin/console`, and BOLT_RUST_CONSOLE
that of the port. BOLT_PHP_FOLDER and BOLT_RUST_FOLDER are the folders of their
sites, with the database in `var/data/bolt.sqlite`. Before each case the program
makes both folders the same as BOLT_START_FOLDER, without `vendor` and the
caches. Do not give it the folder of a site that you use.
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
    # Proposed passwords, hashes and used resources.
    (re.compile(r"(?m)(?<=^ Password \(input is hidden\) \[).*(?=\]:)"), "PASSWORD"),
    (re.compile(r"\$2y\$\d\d\$[\w./]{53}"), "HASH"),
    (re.compile(r"[\d.]+ ms( / Consumed memory: [\d.]+(\n // | )MB)?"), "RESOURCES"),
]
# The options that all commands have.
GENERAL_OPTION = re.compile(r"  (-\w(\|vv\|vvv)?,|   ) --(help|quiet|silent|version|ansi|no-interaction|verbose|env|no-debug|profile)\b")
# The order of the classes is that of the files in PHP, which is any order.
UNORDERED = ("doctrine:mapping:info", "doctrine:schema:create --dump-sql", "doctrine:schema:drop --dump-sql")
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
}
HASH = re.compile(r"^\$2y\$\d\d\$[\w./]{53}$")
SECRET = re.compile(r"(APP_SECRET=)\w+")
STAMP = re.compile(r"\b20\d{12}\b")
NOW = re.compile(r"^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d$")


def case(line, answers=None):
    return line, answers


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
COMMANDS = [
    "bolt:add-user", "bolt:copy-assets", "bolt:copy-themes", "bolt:delete-user", "bolt:info", "bolt:list-users",
    "bolt:reset-password", "bolt:reset-secret", "bolt:update-list-format", "bolt:welcome", "cache:clear",
    "cache:list-format-clear", "cache:thumbs", "dbal:run-sql", "doctrine:mapping:info", "doctrine:query:dql",
    "doctrine:schema:create", "doctrine:schema:drop", "doctrine:schema:update", "doctrine:schema:validate",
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
CASES = USERS + SITE + PACKAGES + GENERAL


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
                found.add(f"{name[0]} {[readable(cell) for cell in row]}")
    return found


def readable(cell):
    if isinstance(cell, str) and HASH.match(cell):
        return "HASH"
    return "TIME" if isinstance(cell, str) and NOW.match(cell) else cell


def text(output):
    for pattern, replacement in CHANGING:
        output = pattern.sub(replacement, output)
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
        if name.startswith(DATABASE):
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
    return [SECRET.sub(r"\1X", STAMP.sub("STAMP", line)) for line in lines]


def comparable(line, output):
    """The output without what is different in all commands."""
    if line in UNORDERED:
        return sorted(output)
    if not line.startswith("help "):
        return output
    # The widths of the columns follow the longest option.
    shown = [re.sub(r"(?<=\S)  +", "  ", row) for row in output if not GENERAL_OPTION.match(row)]
    return shown


def start(side, line, answers):
    folder = FOLDERS[side]
    reset(folder)
    arguments = shlex.split(line)
    result = subprocess.run(
        [*CONSOLES[side], *arguments], input=(answers or "").encode(), capture_output=True, timeout=120, check=False
    )
    before, after = rows(START / DATABASE), rows(folder / DATABASE)
    changes = sorted(f"- {row}" for row in before - after) + sorted(f"+ {row}" for row in after - before)
    return [
        f"exit code {result.returncode}",
        *comparable(line, text(result.stdout.decode(errors="replace"))),
        "errors:",
        *errors(text(result.stderr.decode(errors="replace"))),
        "database:",
        *changes,
        "files:",
        *changed_files(folder),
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
        for line, answers in cases:
            php, rust = both.map(lambda side: start(side, line, answers), (0, 1))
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
