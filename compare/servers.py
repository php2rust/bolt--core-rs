"""What the scripts share that compare changes of the database: each case is a
list of steps of one user. After the steps the program compares the answers and
all rows of the tables.

BOLT_PHP_DB and BOLT_RUST_DB are the databases of the two servers: SQLite files,
or addresses as in `stores.py`. Each case
starts with the rows that were there at the start of the program; the program
puts them back at its end.
"""

import argparse
import concurrent.futures
import datetime
import difflib
import json
import os
import re
import sqlite3
import sys

import stores
from signed_in import HEADERS, PASSWORD, PHP, RUST, Browser, sign_in

DATABASES = [os.environ["BOLT_PHP_DB"], os.environ["BOLT_RUST_DB"]]
TABLES = {
    "bolt_content": "*",
    "bolt_field": "*",
    "bolt_field_translation": "*",
    "bolt_taxonomy": "*",
    "bolt_taxonomy_content": "*",
    "bolt_relation": "*",
    "bolt_media": "*",
    "bolt_user": "id, display_name, username, email, password, roles, locale, backend_theme, status, avatar, about",
    "bolt_reset_password_request": "id, user_id",
    "bolt_log": "id, message, context, level, level_name, extra, user, content",
}
TOKEN = re.compile(r"(?<=token=)[\w.-]+")
HASH = re.compile(r"\$2y\$\d\d\$[\w./]{53}")
# The name of a second file with the same name.
TIMED = re.compile(r"\b\d{10}_")
CHANGING = [
    (TIMED, "TIME_"),
    # Bolt keeps the links that the rich text editors offer in its cache.
    (re.compile(r'\{\s*"name": ?"[^"]*",\s*"url": ?"[^"]*"\s*\},?\s*'), ""),
    (TOKEN, "TOKEN"),
    (re.compile(r"path=[0-9a-f]{8}(?=\\/)"), "path=RANDOM"),
    (re.compile(r'(?<=datetime-relative" title=")[^"]*">[^<]*'), "TIME"),
    (re.compile(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\+00:00"), "TIME"),
    # Where a user signed in from.
    (re.compile(r"<code>(172|127)\.[\d.]+</code>"), "ADDRESS"),
    # The password that Bolt suggests for a user.
    (re.compile(r"(?s)<code>.{12}</code><i [^>]*data-copy-to-clipboard=.*?</i>"), "PASSWORD"),
    (re.compile(r"(<editor-password(?:\s+:\w+='[^']*')*?\s+:value=)'[^']+'"), r"\1PASSWORD"),
    # Symfony 8 has these for each field with an error, Symfony 6.4 does not.
    (re.compile(r' aria-describedby="\w+_error\d+"'), ""),
    (re.compile(r' aria-invalid="true"'), ""),
    (re.compile(r'(?<=<li)(?: id="\w+_error\d+")'), ""),
    # Bolt adds the name of a field to the definition that all records share, when
    # a record before has no value for the field.
    (re.compile(r',"name":"\w+"\}(?=[,}])'), "}"),
    # The page of a record says when it was made.
    (re.compile(datetime.datetime.now(datetime.UTC).strftime(r"%B %-d, %Y \d\d:\d\d")), "NOW"),
]


def token(browser, name):
    """The token of the forms (`editrecord`) or of the links of the lists."""
    held = browser.__dict__.setdefault("tokens", {})
    if name not in held:
        if name == "editrecord":
            browser.ask("GET", "/bolt/new/pages")
            held[name] = browser.token("_csrf_token")
        elif name == "batch":
            browser.ask("GET", "/bolt/content/pages")
            found = re.search(r'csrftoken="&quot;([^&]*)&quot;"', browser.body)
            held[name] = found.group(1) if found else ""
        else:
            browser.ask("GET", "/bolt/edit/3")
            found = re.search(rf"/bolt/{name}/\d+[^\"' ]*token=([\w.-]+)", browser.body)
            held[name] = found.group(1) if found else ""
    return held[name]


def get(path):
    return f"GET {path}", lambda browser: browser.ask("GET", path)


def rows(path):
    found = {}
    for table, columns in TABLES.items():
        if path.startswith("postgres"):
            # A word of the language there.
            columns = columns.replace(" user,", ' "user",')
        found[table] = set(stores.query(path, f"SELECT {columns} FROM {table}"))
    return found


def readable(row):
    now = re.compile(r"^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d$")
    today = sqlite3.connect(":memory:").execute("SELECT date('now')").fetchone()[0]
    cells = ["NOW" if isinstance(v, str) and now.match(v) and v.startswith(today) else v for v in row]
    line = json.dumps(cells, ensure_ascii=False, sort_keys=True)
    line = HASH.sub("HASH", TOKEN.sub("TOKEN", TIMED.sub("TIME_", line)))
    return re.sub(r'client_ip\\": ?\\"[\d.]+', "client_ip", line)


def changes(before, after):
    """The rows that a server removed and added."""
    lines = []
    for table in TABLES:
        lines += sorted(f"- {table} {readable(row)}" for row in before[table] - after[table])
        lines += sorted(f"+ {table} {readable(row)}" for row in after[table] - before[table])
    return lines


def text(answer):
    shown = answer
    for pattern, replacement in CHANGING:
        shown = pattern.sub(replacement, shown)
    # Long JSON in an attribute: one line for each object.
    return shown.replace("{", "\n{")


class Servers:
    """The two servers, with the state of their databases at the start."""

    def __init__(self, tokens):
        self.tokens = tokens
        self.browsers = {}
        self.refused = 0
        self.both = concurrent.futures.ThreadPoolExecutor(2)
        self.names = [PHP, RUST]
        self.saved = [stores.save(path) for path in DATABASES]
        self.start = [rows(path) for path in DATABASES]

    def reset(self):
        for path, saved in zip(DATABASES, self.saved):
            stores.restore(path, saved)

    def users(self, user):
        if user not in self.browsers:
            held = [Browser(name) for name in self.names]
            for browser in held:
                location = sign_in(user, PASSWORD)[1](browser)[1]["location"]
                if location and "login" in location[0]:
                    sys.exit(f"{user} can not sign in")
                for name in self.tokens:
                    token(browser, name)
            self.browsers[user] = held
            self.reset()
        return self.browsers[user]

    def compare(self, user, steps):
        found = []
        browsers = self.users(user)
        self.reset()
        for title, step in steps:
            php, rust = self.both.map(step, browsers)
            self.refused += php[0] >= 400
            if php[0] != rust[0]:
                found.append(f"{title}: status: PHP {php[0]}, port {rust[0]}")
                continue
            for header in HEADERS:
                if php[1][header] != rust[1][header]:
                    found.append(f"{title}: {header}: PHP {php[1][header]}, port {rust[1][header]}")
            found += difference(f"{title}: text", *(text(a[2]).splitlines() for a in (php, rust)))
        stored = [changes(b, rows(path)) for b, path in zip(self.start, DATABASES)]
        return found + difference("rows", *stored), len(stored[0])


def difference(title, php, rust):
    if php == rust:
        return []
    lines = list(difflib.unified_diff(php, rust, "PHP", "port", lineterm="", n=0))
    return [title, *(line[:400] for line in lines[2:])]


def run(cases, known, names=(), servers=Servers):
    """Runs the cases. `known` has the reason of each case that is different,
    `names` the tokens that a case can need, and `servers` a class like `Servers`."""
    parser = argparse.ArgumentParser()
    parser.add_argument("--show", type=int, default=12, help="lines for each case")
    parser.add_argument("--only", default="", help="a part of the names of the cases")
    options = parser.parse_args()
    servers = servers(names)
    count = different = accepted = stored = 0
    try:
        for name, user, steps in cases:
            if options.only not in name:
                continue
            count += 1
            found, changed = servers.compare(user, steps)
            stored += changed
            if found and name in known:
                accepted += 1
            elif found:
                different += 1
                print(f"DIFFERENT {name}")
                print("\n".join("    " + line for line in found[: options.show]))
    finally:
        servers.reset()
    print(f"{count} cases with {stored} changed rows compared, "
          f"{servers.refused} answers are refusals, {different} different, "
          f"{accepted} known")
    return 1 if different else 0
