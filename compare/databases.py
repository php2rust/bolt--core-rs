#!/usr/bin/env python3
"""Compares the commands of the port with those of Bolt on another database than
SQLite: the exit code, the output, and all rows and columns afterwards.

    python3 compare/databases.py [--show N] [--only TEXT]

It needs the settings of `console.py`, whose commands must have the DATABASE_URL
of two different empty databases. BOLT_PHP_DB and BOLT_RUST_DB are the addresses
of the same databases for this program, such as
`mysql://root:root@127.0.0.1:3306/php`. All tables in them are removed before
each case. The packages `pymysql` and `psycopg` read them. The site needs the
settings that `fixtures.py` describes.
"""

import argparse
import concurrent.futures
import difflib
import re

import console
import fixtures
import stores

DM = "doctrine:migrations"
MADE = "doctrine:schema:create -q"
FILLED = f"{MADE} && {fixtures.LOAD} --group=without-images"
CASES = [
    "doctrine:schema:create --dump-sql", MADE, f"{MADE} && {MADE}", f"{MADE} && doctrine:schema:validate",
    f"{MADE} && doctrine:schema:update --dump-sql", f"{MADE} && doctrine:schema:drop --dump-sql",
    f"{MADE} && doctrine:schema:drop --force", f"{MADE} && doctrine:schema:drop --force --full-database",
    "doctrine:schema:update --dump-sql", "doctrine:schema:update --force", "doctrine:schema:validate",
    FILLED, f"{FILLED} && {fixtures.LOAD} --group=without-images",
    f"{FILLED} && {fixtures.LOAD} --group=without-images --purge-with-truncate",
    f"{FILLED} && {fixtures.LOAD} --group=without-images --dry-run",
    f"{FILLED} && bolt:list-users", f"{FILLED} && bolt:delete-user steve", f"{FILLED} && bolt:update-list-format",
    f"{FILLED} && doctrine:query:dql \"SELECT c.id, c.status FROM Bolt\\\\Entity\\\\Content c WHERE c.id < 9\"",
    f"{FILLED} && dbal:run-sql 'SELECT id, content_type, title FROM bolt_content ORDER BY id'",
    "bolt:list-users", "dbal:run-sql 'SELECT nothing'",
    f"{MADE} && bolt:add-user -n someone secret%123 someone@example.org 'Some One' --admin",
    f"{MADE} && bolt:add-user -n a%b secret%123 someone@example.org 'Some One' --admin",
    f"{DM}:status", f"{DM}:up-to-date", f"{DM}:sync-metadata-storage", f"{DM}:diff --from-empty-schema -n",
    f"{DM}:diff --from-empty-schema -n && {DM}:migrate -n && {DM}:up-to-date && doctrine:schema:validate",
    f"{DM}:diff --from-empty-schema -n && {DM}:migrate -n && {DM}:diff -n",
    f"{DM}:diff --from-empty-schema -n && {DM}:migrate -n && {DM}:migrate -n first",
    f"{DM}:diff --from-empty-schema -n && {DM}:migrate -n --dry-run",
    f"{MADE} && {DM}:dump-schema -n && {DM}:rollup -n && {DM}:status",
    f"{MADE} && {DM}:diff --from-empty-schema -n && {DM}:migrate -n",
]

ORDER = "the port makes the tables in another order"
FIRST = f"{DM}:diff --from-empty-schema -n && {DM}:migrate -n"
# Cases where the port does not do what Bolt does, for each database.
KNOWN = {
    "mysql": {f"{MADE} && {MADE}": ORDER},
    "postgresql": {
        f"{MADE} && {MADE}": ORDER,
        f"{FILLED} && bolt:delete-user steve": ORDER,
        "doctrine:schema:create --dump-sql": "a constraint has the word NOT DEFERRABLE, which is the default",
        "doctrine:schema:update --dump-sql": "a constraint has the word NOT DEFERRABLE, which is the default",
        f"{FILLED} && bolt:update-list-format": "Bolt fails: its query has a text in double quotes",
        "bolt:list-users": "PostgreSQL shows the query, which has other aliases",
        f"{FIRST} && {DM}:up-to-date && doctrine:schema:validate": "Bolt fails: the migration makes the schema public",
        f"{FIRST} && {DM}:diff -n": "Bolt fails: the migration makes the schema public",
        f"{FIRST} && {DM}:migrate -n first": "Bolt fails: the migration makes the schema public",
        f"{FIRST} --dry-run": "Bolt fails later: the migration makes the schema public",
        f"{MADE} && {FIRST}": "the migration of Bolt makes the schema public",
    },
}


def without_name(shown, address):
    """The output without the name of the database, which is not the same."""
    name = re.escape(address.rsplit("/", 1)[-1])
    return [re.sub(rf"(?<=`){name}(?=`)|(?<='){name}(?=\.)|(?<=\| Name \| ){name}(?= \|)", "DATABASE", row) for row in shown]


def start(side, line):
    folder = console.FOLDERS[side]
    console.reset(folder)
    for migration in folder.glob("migrations/Version*"):
        migration.unlink()
    stores.clear(stores.ADDRESSES[side])
    output = []
    for each in line.split(" && "):
        shown = console.run(side, each, None)
        # The order of the tables follows that of the files in PHP.
        output += sorted(shown) if "--dump-sql" in each or f"{DM}:diff" in each else shown
    return without_name(output, stores.ADDRESSES[side]), stores.tables(stores.ADDRESSES[side])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--show", type=int, default=20)
    parser.add_argument("--only", default="")
    options = parser.parse_args()
    cases = [each for each in CASES if options.only in each]
    different = known = 0
    reasons = KNOWN[stores.ADDRESSES[0].partition(":")[0]]
    with concurrent.futures.ThreadPoolExecutor(2) as both:
        for line in cases:
            php, rust = both.map(lambda side: start(side, line), (0, 1))
            shown = list(difflib.unified_diff(php[0], rust[0], "php", "rust", lineterm="", n=0))[2:]
            shown += fixtures.differences(php[1], rust[1])
            if shown and line in reasons:
                known += 1
            elif shown:
                different += 1
                print(f"DIFFERENT {line}")
                print("\n".join(f"    {row[:300]}" for row in shown[: options.show]))
    print(f"{len(cases)} cases, {different} different, {known} known")
    raise SystemExit(different > 0)


if __name__ == "__main__":
    main()
