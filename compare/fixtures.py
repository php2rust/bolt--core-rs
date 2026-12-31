#!/usr/bin/env python3
"""Compares the test content that the port and Bolt make: all rows of the
database after a command.

    python3 compare/fixtures.py [--show N] [--only TEXT]

It needs the same settings as `console.py`. The names of images are not compared,
because Bolt chooses them without the seed; dates can differ by some minutes,
because Bolt chooses them from the last year.

The site must have the setting `fixtures_seed`, and `caching/formatter` must be
off: Bolt keeps the text for lists under the number of a record, and a new record
has none, so all records would get the text of the first one.
"""

import argparse
import concurrent.futures
import datetime
import re
import sqlite3

import console

LOAD = "doctrine:fixtures:load -n"
DROP = "doctrine:schema:drop --force --full-database"
USER = "someone\nsecret%123\nsomeone@example.org\nSome One\n"
CASES = [
    (f"{LOAD} --group=without-images", None),
    (f"{LOAD} --group=without-images --dry-run", None),
    (f"{LOAD} --group=without-images --purge-with-truncate", None),
    (f"{LOAD} --group=without-images --purge-exclusions=bolt_media -v", None),
    (f"{LOAD} --group=nothing", None),
    ("doctrine:fixtures:load --group=without-images", "yes\n"),
    ("doctrine:fixtures:load --group=without-images", "no\n"),
    ("doctrine:fixtures:load --group=nothing", "no\n"),
    (f"{DROP} && bolt:setup --no-fixtures", USER),
    (f"{DROP} && bolt:setup", USER + "no\n"),
    ("help bolt:setup", None),
]
DATE = re.compile(r'^(?:\[")?(\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d)(?:\+00:00"\])?$')
IMAGE = re.compile(r'("filename": ?)"(?:[^"\\]|\\.)*"')
MINUTES = 6


def tables(path):
    with sqlite3.connect(path) as database:
        names = [row[0] for row in database.execute("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")]
        return {name: database.execute(f'SELECT * FROM "{name}" ORDER BY 1, 2').fetchall() for name in names}


def same(php, rust):
    if php == rust:
        return True
    if not (isinstance(php, str) and isinstance(rust, str)):
        return False
    if DATE.match(php) and DATE.match(rust):
        php, rust = (datetime.datetime.fromisoformat(DATE.match(date)[1]) for date in (php, rust))
        return abs((php - rust).total_seconds()) < MINUTES * 60
    if console.HASH.match(php) and console.HASH.match(rust):
        return True
    return IMAGE.sub(r"\1X", php) == IMAGE.sub(r"\1X", rust)


def differences(php, rust):
    """The cells that are different, table by table."""
    for name in sorted(php.keys() | rust.keys()):
        ours, theirs = rust.get(name, []), php.get(name, [])
        if len(ours) != len(theirs):
            yield f"{name}: {len(theirs)} rows, {len(ours)} in the port"
        if name.startswith("doctrine_migration"):
            continue
        for number, (their, our) in enumerate(zip(theirs, ours), 1):
            for column, (left, right) in enumerate(zip(their, our)):
                if not same(left, right):
                    yield f"{name} row {number} column {column}: {str(left)[:150]!r} {str(right)[:150]!r}"


def start(side, line, answers):
    folder = console.FOLDERS[side]
    console.reset(folder)
    if line.startswith(DROP):
        # A new site has no migrations.
        for migration in folder.glob("migrations/Version*"):
            migration.unlink()
    output = [row for each in line.split(" && ") for row in console.run(side, each, answers)]
    return output, tables(folder / console.DATABASE)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--show", type=int, default=20)
    parser.add_argument("--only", default="")
    options = parser.parse_args()
    cases = [each for each in CASES if options.only in each[0]]
    different = 0
    with concurrent.futures.ThreadPoolExecutor(2) as both:
        for line, answers in cases:
            php, rust = both.map(lambda side: start(side, line, answers), (0, 1))
            shown = [row for row in console.difflib.unified_diff(php[0], rust[0], "php", "rust", lineterm="", n=0)][2:]
            shown += differences(php[1], rust[1])
            amount = sum(map(len, php[1].values()))
            print(f"{'DIFFERENT' if shown else 'same'} {line} {answers!r}: {amount} rows")
            print("".join(f"    {row[:400]}\n" for row in shown[: options.show]), end="")
            different += bool(shown)
    print(f"{len(cases)} cases, {different} different")
    raise SystemExit(different > 0)


if __name__ == "__main__":
    main()
