#!/usr/bin/env python3
"""Compares what the editor of the port stores with what Bolt stores.

    python3 compare/editor.py [--show N] [--only TEXT]

The addresses of the servers and the users are those of `signed_in.py`, and the
site is the one in the repository of bolt/core, with its example records. The
option `allowEmptyString` in its contenttypes.yaml, which Symfony 6.4 refuses,
is removed. The program also needs the SQLite files of the two servers:
BOLT_PHP_DB and BOLT_RUST_DB. Each case starts with the records that were there at the start of
the program; the program puts them back at its end.

A case is a list of steps of one user. After the steps the program compares the
answers and all rows of the tables.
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
import urllib.parse

from signed_in import HEADERS, PASSWORD, PHP, RUST, USERS, Browser, sign_in

DATABASES = [os.environ["BOLT_PHP_DB"], os.environ["BOLT_RUST_DB"]]
TABLES = {
    "bolt_content": "*",
    "bolt_field": "*",
    "bolt_field_translation": "*",
    "bolt_taxonomy": "*",
    "bolt_taxonomy_content": "*",
    "bolt_relation": "*",
    "bolt_media": "*",
    "bolt_log": "id, message, context, level, level_name, extra, user, content",
}
TOKEN = re.compile(r"(?<=token=)[\w.-]+")
CHANGING = [
    # Bolt keeps the links that the rich text editors offer in its cache.
    (re.compile(r'\{\s*"name": ?"[^"]*",\s*"url": ?"[^"]*"\s*\},?\s*'), ""),
    (TOKEN, "TOKEN"),
    (re.compile(r"path=[0-9a-f]{8}(?=\\/)"), "path=RANDOM"),
    (re.compile(r'(?<=datetime-relative" title=")[^"]*">[^<]*'), "TIME"),
    (re.compile(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\+00:00"), "TIME"),
    # The page of a record says when it was made.
    (re.compile(datetime.datetime.now(datetime.UTC).strftime(r"%B %-d, %Y \d\d:\d\d")), "NOW"),
]
# Cases where the port does not do what Bolt does.
KNOWN = {
    "new test with the defaults": "Bolt stores the default of an image as an object of PHP",
    "eddie saves": "an error in the scripts of the editor stops the listeners of Bolt",
    "eddie saves an own record": "Bolt makes a record without a content type from an unknown id",
    "bulk without records": "Bolt fails",
    "preview of a showcase": "Bolt fails on a date in a list of fields",
}
JSON = {"X-Requested-With": "XMLHttpRequest"}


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


def save(path, fields, headers=None, **general):
    """Sends the form of the editor."""

    def step(browser):
        form = {
            "_csrf_token": token(browser, "editrecord"),
            "_edit_locale": "en",
            "status": '["published"]',
            "publishedAt": "2026-03-04 05:06:07",
            "depublishedAt": "",
        } | general
        pairs = [(name, value) for name, value in form.items() if value is not None]
        pairs += fields.items() if isinstance(fields, dict) else fields
        return browser.ask("POST", path, pairs, headers)

    return f"POST {path}", step


def follow(path, name, **query):
    """A link with a token, such as those to delete a record."""

    def step(browser):
        sent = urllib.parse.urlencode({"token": token(browser, name)} | query)
        return browser.ask("GET", f"{path}?{sent}")

    return f"GET {path}", step


def bulk(action, records, headers=None):
    def step(browser):
        fields = {"records": records, "_csrf_token": token(browser, "batch")}
        return browser.ask("POST", f"/bolt/bulk/{action}", fields, headers)

    return f"POST /bolt/bulk/{action}", step


def values(kind="fields", **fields):
    """The names of form fields: `title="x"` is `fields[title]`."""
    pairs = []

    def add(name, value):
        if isinstance(value, dict):
            for key, item in value.items():
                add(f"{name}[{key}]", item)
        elif isinstance(value, list):
            pairs.extend((f"{name}[]", item) for item in value)
        else:
            pairs.append((name, value))

    for name, value in fields.items():
        add(f"{kind}[{name}]", value)
    return pairs


SHOWCASE = values(
    title="A <b>new</b> title",
    slug="a-new-title",
    html="<p>Text <script>alert(1)</script><a href='javascript:x'>x</a></p>",
    markdown="# Head\n\n* one",
    textarea="one\r\ntwo",
    image={"filename": "foal.jpg", "alt": "A foal", "media": ""},
    imagelist={"0": {"filename": "joey.jpg", "alt": "J", "media": ""},
               "1": {"filename": "kitten.jpg", "alt": "K", "media": ""}},
    file={"filename": "joey.jpg", "title": "A file", "media": ""},
    filelist={"0": {"filename": "joey.jpg", "title": "J", "media": ""}},
    checkbox="true",
    switch="",
    datetime="2026-05-06 07:08:09",
    date="2026-05-06",
    integerfield="42",
    floatfield="4.25",
    selectfield='["bar"]',
    multiselect='["Koopa","Rafael"]',
    selectentry='["21"]',
    author="Me",
    hiddenfield="hidden",
    embed={"url": "https://example.org/v", "title": "V", "width": "640", "height": "480"},
)
SET = values("sets", set={"title": "In the set", "textarea": "Text of the set"})
COLLECTION = values(
    "collections",
    collection={
        "order": ["7", "3", "5"],
        "set": {"3": {"title": "Second", "textarea": "s"}, "7": {"title": "First"}},
        "textarea": {"5": "Third"},
    },
)
LINKS = values("taxonomy", categories=['["love","movies"]'], tags=['["zombies","brand new"]'])
RELATIONS = values("relationship", entries=['[22]'], pages=['[3,4]'])
PAGE = values(heading="Head", slug="head")


def records():
    """Saves of records of each content type."""
    yield "new page", ["/bolt/new/pages", PAGE]
    yield "new entry", ["/bolt/new/entries", values(title="T", slug="t") + LINKS]
    yield "new showcase", [
        "/bolt/new/showcases",
        SHOWCASE + SET + COLLECTION + LINKS + RELATIONS,
    ]
    yield "showcase 38", [
        "/bolt/edit/38",
        SHOWCASE + SET + COLLECTION + LINKS + RELATIONS,
    ]
    yield "showcase, only the title", ["/bolt/edit/39", values(title="Only the title")]
    yield "showcase, empty values", [
        "/bolt/edit/40",
        values(
            title="", slug="", html="", checkbox="", datetime="", date="", integerfield="",
            floatfield="", selectfield="[]", multiselect="[]", image={"filename": "", "alt": ""},
        )
        + values("sets", set={"title": "", "textarea": ""})
        + values("taxonomy", categories=["[]"], tags=["[]"])
        + values("relationship", entries=["[]"], pages=["[]"]),
    ]
    yield "showcase, only relations", ["/bolt/edit/41", RELATIONS]
    yield "showcase, only taxonomies", ["/bolt/edit/42", LINKS]
    yield "showcase, only a collection", ["/bolt/edit/43", COLLECTION]
    yield "showcase, only a set", ["/bolt/edit/44", SET]
    yield "showcase, files that are not there", [
        "/bolt/edit/45",
        values(image={"filename": "nothing.jpg", "alt": "x"}, file={"filename": "../../.env", "title": "x"}),
    ]
    yield "test", [
        "/bolt/edit/74",
        values(
            title="Test", text_markup="<b>b</b> & <i>i</i>", text_plain="<b>b</b> & c",
            text_not_sanitised="<script>1</script>", text_sanitised="<script>1</script>x",
            html_field="<p style='color:red' onclick='x'>P</p>", selectfield='["foo"]',
            multiselect='["Koopa"]', markdown_field="*x*", textarea_field="<b>",
            attachment={"filename": "foal.jpg", "title": "x"},
            picture={"filename": "foal.jpg", "alt": "x"},
        )
        + values("sets", set_field={"title": "x", "year": "1999"})
        + values(
            "collections",
            collection_field={
                "order": ["2", "1"],
                "photo": {"1": {"filename": "kitten.jpg", "alt": "K"}},
                "paragraph": {"2": "A paragraph"},
            },
        )
        + values("taxonomy", **{"groups": ['["main"]'], "groups-sortorder": "5"}),
    ]
    yield "new test with the defaults", ["/bolt/new/tests", values(title="x")]
    yield "simple test", ["/bolt/edit/104", values(title="Simple", slug="simple")]
    yield "block", ["/bolt/edit/56", values(title="B", slug="b") + values("relationship", pages=['[5]'])]
    yield "home page", ["/bolt/edit/1", values(title="Welcome <b>", slug="welcome")]
    yield "slug of another record", ["/bolt/edit/4", values(slug="this-is-a-page")]
    yield "slug with a space", ["/bolt/edit/4", values(slug="Ünicode ẞ & more")]
    yield "zero width text", ["/bolt/edit/4", values(heading="{\u200b{ 1 }\u200b}")]
    yield "template in the title", ["/bolt/edit/4", values(heading="{{ 1 + 1 }}")]
    yield "unknown field", ["/bolt/edit/4", values(nothing="x")]
    yield "unknown content type", ["/bolt/new/nothing", PAGE]
    yield "unknown taxonomy", ["/bolt/edit/20", values("taxonomy", nothing=['["x"]'])]
    yield "new record, slug that exists", ["/bolt/new/pages", values(heading="x", slug="this-is-a-page")]
    yield "new record without a slug", ["/bolt/new/pages", values(heading="x")]
    yield "copy", ["/bolt/duplicate/38", SHOWCASE + SET + COLLECTION + LINKS]


def validation():
    """Records of the content type with constraints."""
    title = values(title="A title that is long enough")
    pages = values("relationship", pages=["[3]"])
    good_set = values("sets", set={"title": "Good", "textarea": "x"})
    yield "good", title + pages + good_set
    yield "title too short", values(title="Short") + pages
    yield "title too long", values(title="x" * 51) + pages
    yield "title in the set", title + pages + values("sets", set={"title": "x", "textarea": "x"})
    yield "no relation", title + good_set
    yield "too many relations", title + values("relationship", pages=["[3,4,5]"])
    items = {
        "order": ["1", "2"],
        "set": {"1": {"title": "x", "textarea": "x"}},
        "textarea": {"2": "Too short"},
    }
    yield "collection", title + pages + values("collections", collection=items)
    good = items | {"set": {"1": {"title": "Good"}}, "textarea": {"2": "x" * 120}}
    yield "good collection", title + pages + values("collections", collection=good)
    yield "all of it", values(title="") + values("collections", collection=items)


def general():
    """Saves with other general fields."""
    title = values(heading="Changed")
    yield "Dutch title", "/bolt/edit/3", title, {"_edit_locale": "nl"}
    yield "Norwegian title", "/bolt/edit/3", title, {"_edit_locale": "nb"}
    yield "locale that is not there", "/bolt/edit/3", title, {"_edit_locale": "fr"}
    yield "no locale", "/bolt/edit/3", title, {"_edit_locale": None}
    yield "new Dutch page", "/bolt/new/pages", PAGE, {"_edit_locale": "nl"}
    for status in ["draft", "held", "timed", "nothing"]:
        yield f"status {status}", "/bolt/edit/3", title, {"status": f'["{status}"]'}
    yield "status without JSON", "/bolt/edit/3", title, {"status": "draft"}
    yield "no dates", "/bolt/edit/3", title, {"publishedAt": ""}
    yield "end date", "/bolt/edit/3", title, {"depublishedAt": "2030-01-02T03:04:05+02:00"}
    yield "relative date", "/bolt/edit/3", title, {"publishedAt": "2026-01-01 noon"}
    yield "wrong date", "/bolt/edit/3", title, {"publishedAt": "not a date"}
    yield "wrong token", "/bolt/edit/3", title, {"_csrf_token": "x"}


def cases():
    for name, (path, fields) in records():
        shown = [get(path)] if "/edit/" in path else [get("/bolt/")]
        yield name, "admin", [save(path, fields), *shown]
    for name, path, fields, changed in general():
        yield name, "admin", [save(path, fields, **changed), get(path)]
    for name, fields in validation():
        path = "/bolt/edit/140"
        yield f"validation: {name}", "admin", [save(path, fields), save(path, fields, JSON)]
        yield f"validation of a new record: {name}", "admin", [
            save("/bolt/new/validationdemos", fields)
        ]
    title = values(heading="Changed")
    yield "with JavaScript", "admin", [save("/bolt/edit/3", title, JSON)]
    yield "new with JavaScript", "admin", [save("/bolt/new/pages", PAGE, JSON)]
    yield "wrong token with JavaScript", "admin", [
        save("/bolt/edit/3", title, JSON, _csrf_token="x")
    ]
    yield "two saves", "admin", [
        save("/bolt/edit/38", SHOWCASE + SET + COLLECTION + LINKS + RELATIONS),
        save("/bolt/edit/38", SHOWCASE + SET + COLLECTION + LINKS + RELATIONS),
        get("/bolt/edit/38"),
    ]
    yield "record that is not there", "admin", [get("/bolt/edit/9999"), get("/bolt/duplicate/9999")]
    for user in USERS:
        yield f"{user} saves", user, [save("/bolt/edit/3", title), get("/bolt/edit/3")]
        yield f"{user} saves an own record", user, [
            save("/bolt/new/pages", PAGE),
            save("/bolt/edit/158", title),
        ]
        yield f"{user} changes the status", user, [
            save("/bolt/edit/3", title, status='["draft"]')
        ]
        yield f"{user} deletes", user, [follow("/bolt/delete/38", "delete"), get("/bolt/content/showcases")]
        yield f"{user} publishes", user, [follow("/bolt/status/3", "status", status="held")]
    yield "delete a page", "admin", [follow("/bolt/delete/3", "delete"), get("/bolt/content/pages")]
    yield "delete a record that is not there", "admin", [follow("/bolt/delete/9999", "delete")]
    yield "delete with a wrong token", "admin", [follow("/bolt/delete/3", "delete", token="x")]
    yield "unknown status", "admin", [follow("/bolt/status/3", "status", status="x")]
    yield "no status", "admin", [follow("/bolt/status/3", "status")]
    for action in ["status/draft", "status/published", "status/x", "delete"]:
        yield f"bulk {action}", "admin", [bulk(action, "3,4,38"), get("/bolt/content/pages")]
    yield "bulk without records", "admin", [bulk("delete", "")]
    referer = {"Referer": "http://bolt.test/bolt/content/pages?page=1"}
    yield "bulk with a referrer", "admin", [bulk("status/held", "3", referer)]
    yield "preview", "admin", [
        save("/preview/3", values(heading="Preview <b>x</b>")),
        get("/preview/3"),
    ]
    yield "preview of a showcase", "admin", [
        save("/preview/38", SHOWCASE + SET + COLLECTION + LINKS)
    ]


def rows(path):
    found = {}
    with sqlite3.connect(path) as database:
        for table, columns in TABLES.items():
            kept = found[table] = set()
            for row in database.execute(f'SELECT {columns} FROM {table}'):
                kept.add(tuple(row))
    return found


def readable(row):
    now = re.compile(r"^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d$")
    today = sqlite3.connect(":memory:").execute("SELECT date('now')").fetchone()[0]
    cells = ["NOW" if isinstance(v, str) and now.match(v) and v.startswith(today) else v for v in row]
    line = json.dumps(cells, ensure_ascii=False, sort_keys=True)
    line = TOKEN.sub("TOKEN", line)
    return re.sub(r'client_ip\\":\\"[\d.]+', "client_ip", line)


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

    def __init__(self):
        self.browsers = {}
        self.refused = 0
        self.both = concurrent.futures.ThreadPoolExecutor(2)
        self.names = [PHP, RUST]
        self.saved = [self.copy_of(path) for path in DATABASES]
        self.start = [rows(path) for path in DATABASES]

    @staticmethod
    def copy_of(path):
        copy = sqlite3.connect(":memory:")
        with sqlite3.connect(path) as database:
            database.backup(copy)
        return copy

    def reset(self):
        for path, saved in zip(DATABASES, self.saved):
            with sqlite3.connect(path, timeout=20) as database:
                saved.backup(database)

    def users(self, user):
        if user not in self.browsers:
            held = [Browser(name) for name in self.names]
            for browser in held:
                location = sign_in(user, PASSWORD)[1](browser)[1]["location"]
                if location and "login" in location[0]:
                    sys.exit(f"{user} can not sign in")
                for name in ["editrecord", "delete", "status", "batch"]:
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


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--show", type=int, default=12, help="lines for each case")
    parser.add_argument("--only", default="", help="a part of the names of the cases")
    options = parser.parse_args()
    servers = Servers()
    count = different = known = stored = 0
    try:
        for name, user, steps in cases():
            if options.only not in name:
                continue
            count += 1
            found, changed = servers.compare(user, steps)
            stored += changed
            if found and name in KNOWN:
                known += 1
            elif found:
                different += 1
                print(f"DIFFERENT {name}")
                print("\n".join("    " + line for line in found[: options.show]))
    finally:
        servers.reset()
    print(f"{count} cases with {stored} changed rows compared, "
          f"{servers.refused} answers are refusals, {different} different, "
          f"{known} known")
    return 1 if different else 0


if __name__ == "__main__":
    sys.exit(main())
