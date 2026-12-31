#!/usr/bin/env python3
"""Compares the pages with the translations of a site, and the files that they
write, of the port with those of Bolt.

    python3 compare/translations.py [--show N] [--only TEXT]

The servers and the variables are those of `files.py`.
"""

import hashlib
import json
import pathlib
import re
import sys

import files
from pages_of_site import side
from servers import get, run

files.PARTS[:] = ["translations"]
# PHP can have another name for the project folder, as in a container.
files.CHANGING.append((re.compile(r"(?<=open\?file=)[^\"&]*?(?=/src/)"), "FOLDER"))
# What Symfony 8 writes in another way than Symfony 6.4, on which Bolt runs.
VERSIONS = [
    (re.compile(r'<(unit|trans-unit) id="[^"]*"'), r"<\1"),
    (re.compile(r'<segment state="[^"]*">'), "<segment>"),
    (re.compile(r'"Plural-Forms: [^\n]*\n'), ""),
]
OWN = pathlib.Path(__file__).parent.parent / "translations"
KNOWN = {
    f"{kind}: {name}": "Bolt fails with an error of PHP"
    for kind in ("new", "edit", "delete")
    for name in ("no key", "no JSON")
}
KNOWN["files of Bolt"] = "Bolt lists the domains in the order of the folder, the port sorts them"
# Files of a site in the formats that Symfony reads.
XLIFF = """<?xml version="1.0" encoding="utf-8"?>
<xliff xmlns="urn:oasis:names:tc:xliff:document:2.0" version="2.0" srcLang="en" trgLang="en">
  <file id="shop.en">
    <unit id="a" name="cart"><notes><note category="state">new</note><note category="file-source" priority="2">src/B.php:12</note>
      <note category="file-source">src/A.php:3</note></notes><segment><source>cart</source><target>Cart &amp; more</target></segment></unit>
    <unit id="b" name="old"><notes><note category="state">obsolete</note><note category="approved">true</note></notes>
      <segment><source>old</source><target></target></segment></unit>
    <unit id="c" name="with.html"><segment state="translated"><source>with.html</source><target>&lt;b&gt;É&lt;/b&gt;</target></segment></unit>
  </file>
</xliff>
"""
OLD_XLIFF = """<?xml version="1.0"?>
<xliff version="1.2" xmlns="urn:oasis:names:tc:xliff:document:1.2">
  <file source-language="en" target-language="nl" datatype="plaintext" original="file.ext"><body>
    <trans-unit id="1" resname="cart"><source>cart</source><target state="needs-translation">Mandje</target><note from="a" priority="1">N</note></trans-unit>
  </body></file>
</xliff>
"""
SITE = {
    "shop.en.xlf": XLIFF,
    "shop.nl.xlf": OLD_XLIFF,
    "shop.de.yaml": "cart: Wagen\nmore:\n    two: 'Zwei Wörter'\n    'null': ~\n",
    "shop.fr.json": '{"cart": "Panier", "more": {"two": "Deux"}}',
    "shop.it.po": 'msgid ""\nmsgstr ""\n\nmsgid "cart"\nmsgstr "Carrello"\n',
    "shop.pl.csv": "cart;Koszyk\n",
    "shop.es.ini": 'cart = "Carro"\n',
    "shop+intl-icu.cs.xlf": XLIFF.replace("Cart", "{n, plural, one {Vůz} other {Vozy}}"),
    "app.v2.en.yaml": "a: b\n",
    "note.txt": "text",
    "deeper/shop.en.yaml": "deep: Deep\n",
}


def written(folder):
    """The files with translations, without the differences of the versions."""
    found = {}
    for path in (folder / "translations").rglob("*"):
        text = "folder" if path.is_dir() else path.read_text()
        for pattern, new in VERSIONS:
            text = pattern.sub(new, text)
        found[str(path.relative_to(folder))] = hashlib.md5(text.encode()).hexdigest()
    return found


files.files = written


def place(names):
    """Puts files in the folder of the server."""
    def step(browser):
        for name, contents in names.items():
            path = files.FOLDERS[side(browser)] / "translations" / name
            path.parent.mkdir(exist_ok=True)
            path.write_text(contents)
        # Bolt can write its old cache again at the end of the first request,
        # and it can fail when its cache names a file that is not there now.
        browser.ask("GET", "/bolt/clearcache")
        browser.ask("GET", "/bolt/clearcache")
        return browser.ask("GET", "/bolt/")

    return "files", step


def send(method, path, data):
    def step(browser):
        body = data if isinstance(data, bytes) else json.dumps(data).encode()
        return browser.ask(method, f"/bolt/_trans/{path}", body, {"Content-Type": "application/json"})

    return f"{method} {path} {str(data)[:60]}", step


def cases():
    yield "no files", "admin", [
        place({}), get("/bolt/_trans"), get("/bolt/_trans/bolt"), get("/bolt/_trans/bolt/en/messages"),
        get("/bolt/_trans/default"), get("/bolt/_trans/other"), get("/bolt/_trans/other/en/messages"),
    ]
    core = {path.name: path.read_text() for path in OWN.iterdir()}
    yield "files of Bolt", "admin", [
        place(core), get("/bolt/_trans"), get("/bolt/_trans/bolt/en/messages"), get("/bolt/_trans/bolt/nl/security"),
        send("POST", "bolt/nl/messages", {"key": "not_available", "message": "Weg"}),
    ]
    site = place(SITE)
    yield "pages", "admin", [site, get("/bolt/_trans")] + [
        get(f"/bolt/_trans/bolt/{place}") for place in ("en/shop", "nl/shop", "de/shop", "cs/shop", "xx/shop", "en/none", "en/app.v2")
    ]
    for user in ["jane_chief", "john_editor", "tom_admin"]:
        yield f"user {user}", user, [site, get("/bolt/_trans"), send("POST", "bolt/en/shop", {"key": "a", "message": "b"})]
    contents = {
        "message": {"key": "cart", "message": "New <b>&</b> 'é' ü ]]> \n x"}, "new key": {"key": "new.key", "message": "0"},
        "spaces": {"key": " a b ", "message": "  c  "}, "no text": {"key": "cart", "message": ""}, "no message": {"key": "cart"},
        "empty key": {"key": "", "message": "a"}, "no key": {"message": "a"}, "no JSON": b"{", "long": {"key": "k" * 90, "message": "m" * 300},
    }
    for kind, method, end in [("new", "POST", "/new"), ("edit", "POST", ""), ("delete", "DELETE", "")]:
        for name, data in contents.items():
            yield f"{kind}: {name}", "admin", [site, send(method, f"bolt/en/shop{end}", data), get("/bolt/_trans/bolt/en/shop")]
        for locale in ["nl", "de", "fr", "it", "pl", "es", "cs", "hu"]:
            yield f"{kind}: locale {locale}", "admin", [
                site, send(method, f"bolt/{locale}/shop{end}", {"key": "cart", "message": "É"}), get(f"/bolt/_trans/bolt/{locale}/shop"),
            ]
            yield f"{kind}: locale {locale}, other key", "admin", [
                site, send(method, f"bolt/{locale}/shop{end}", {"key": "more.key", "message": "É"}), get(f"/bolt/_trans/bolt/{locale}/shop"),
            ]
        yield f"{kind}: another domain", "admin", [site, send(method, f"bolt/en/other{end}", {"key": "a", "message": "b"})]
        yield f"{kind}: another name", "admin", [site, send(method, f"other/en/shop{end}", {"key": "a", "message": "b"})]
        yield f"{kind}: no files", "admin", [send(method, f"bolt/en/messages{end}", {"key": "a", "message": "b"})]
    # The text of a site replaces that of Bolt.
    yield "a text of the control panel", "admin", [
        place({"messages.en.yaml": "action.logout: Go <away>\n"}), get("/bolt/"),
    ]


if __name__ == "__main__":
    sys.exit(run(cases(), KNOWN, servers=files.Sites))
