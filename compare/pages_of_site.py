#!/usr/bin/env python3
"""Compares the pages about the site itself: the log, the cache, the
extensions, About, the examples, and the widgets of the dashboard.

    python3 compare/pages_of_site.py [--show N] [--only TEXT]

The servers and the variables are those of `files.py`. The program is also the
proxy between the two servers and the web sites that the widgets read: the
cases set it in `general/curl_options`. BOLT_PROXY_HOST is the address of this
computer for the servers, 172.17.0.1 without it.
"""

import contextlib
import json
import os
import pathlib
import re
import socketserver
import ssl
import subprocess
import sys
import tempfile
import threading

from files import FOLDERS, Sites
import stores
from servers import CHANGING, DATABASES, Servers, get, run
from signed_in import CHANGING as SIGNED_IN
from signed_in import PHP, USERS

PROXY = os.environ.get("BOLT_PROXY_HOST", "172.17.0.1")
# For PHP and for the port.
PORTS = [2527, 2528]
KNOWN = {}
# The dashboard is not without its widgets here.
SIGNED_IN[:] = [change for change in SIGNED_IN if "widget-" not in change[0].pattern]
CHANGING += [
    (re.compile(r'(?<=Generated at ")[^"]*'), "TIME"),
    # The examples have a random icon.
    (re.compile(r'fa-fw fa-[\w-]+(?= me-2"></i>Do Something)'), "ICON"),
    # The two programs and their settings.
    (re.compile(r"(?s)<li>Install type.*?(?=<li>Operating system)"), "PROGRAMS"),
    (re.compile(r'(?s)<i data-bs-toggle="popover"[^\n]*?data-bs-content="This value is.*?></i>'), "LIMIT"),
    (re.compile(r"\s*<li>Memory limit: .*?</li>"), ""),
    # PHP uses curl, the port does not.
    (re.compile(r"(?<=<small>)(Could not resolve|HTTP/|Failed to|Connection|Recv|Proxy|CONNECT)[^<]*"), "ERROR"),
]
NEWS = {
    "one item": [{"fieldValues": {
        "title": "New <b>version</b>", "content": "<p>Read this</p>", "link": "https://example.org/",
    }, "modifiedAt": "2025-01-01"}],
    "no link": [{"fieldValues": {"title": "T", "content": "C", "link": None}, "modifiedAt": ""}],
    "two items": [
        {"fieldValues": {"title": str(n), "content": "", "link": ""}, "modifiedAt": ""} for n in (1, 2)
    ],
    "named items": {"a": {"fieldValues": {"title": "A", "content": "", "link": ""}, "modifiedAt": ""}},
    "nothing": [],
}
WEATHER = {
    "weather": "☀️ |Sunny|40%|+21°C|→10km/h|Paris, France|🌕|15|0.0mm|1015hPa\n",
    "weather with markup": "x|<b>y</b>|&|'|\"|a b|c|d|e|f",
    "weather that is not known": "Unknown location; please try ~48,2",
}


class Site(socketserver.StreamRequestHandler):
    """One connection of a server with `news.boltcms.io` or `wttr.in`."""

    def head(self, stream):
        first = stream.readline().decode()
        while stream.readline().strip():
            pass
        return first

    def handle(self):
        host = self.head(self.rfile).split()[1]
        self.wfile.write(b"HTTP/1.1 200 OK\r\n\r\n")
        try:
            with self.server.tls.wrap_socket(self.connection, server_side=True) as secured:
                path = self.head(secured.makefile("rb")).split()[1]
                self.server.asked.append(re.sub(r"hash=.*", "hash", f"{host}{path}"))
                status, text = self.server.texts.get(host.split(":")[0], (404, ""))
                body = text.encode()
                secured.sendall(b"HTTP/1.1 %d X\r\nContent-Length: %d\r\nConnection: close\r\n\r\n"
                                % (status, len(body)) + body)
        except (ssl.SSLError, ConnectionError, IndexError):
            pass


class Proxy(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(self, port):
        super().__init__(("0.0.0.0", port), Site)
        self.texts, self.asked = {}, []
        self.tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        with tempfile.TemporaryDirectory() as folder:
            names = [f"{folder}/key.pem", f"{folder}/certificate.pem"]
            subprocess.run(
                ["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2",
                 "-subj", "/CN=test", "-keyout", names[0], "-out", names[1]],
                check=True, capture_output=True)
            self.tls.load_cert_chain(names[1], names[0])
        threading.Thread(target=self.serve_forever, daemon=True).start()


class Here(Sites):
    """The files are put back, but not compared: the proxies are different."""

    def compare(self, user, steps):
        return Servers.compare(self, user, steps)


def side(browser):
    """0 for PHP, 1 for the port."""
    return 0 if browser.server == PHP else 1


def change(file, *pairs):
    """Changes the text of a file of both sites, and clears the cache."""

    def step(browser):
        path = FOLDERS[side(browser)] / file
        text = path.read_text()
        for old, new in pairs:
            if old not in text:
                sys.exit(f"{file} does not have {old!r}")
            text = text.replace(old, new.replace("PORT", str(PORTS[side(browser)])), 1)
        path.write_text(text)
        # Bolt can write its old cache again at the end of the first request.
        browser.ask("GET", "/bolt/clearcache")
        return browser.ask("GET", "/bolt/clearcache")

    return f"change {file}", step


def answers(proxies, news=(404, ""), weather=(404, "")):
    """What the other web sites say."""

    def step(browser):
        proxies[side(browser)].texts = {"news.boltcms.io": news, "wttr.in": weather}
        return browser.ask("GET", "/bolt/about")

    return "answers", step


THROUGH_PROXY = change("config/bolt/config.yaml", (
    "\n  verify_peer: false",
    f"\n  verify_peer: false\n  verify_host: false\n  proxy: 'http://{PROXY}:PORT'",
))


def log(rows):
    """Adds rows to the log of a server."""

    def step(browser):
        address = DATABASES[side(browser)]
        # A word of the language in PostgreSQL.
        user = '"user"' if address.startswith("postgres") else "user"
        with contextlib.closing(stores.connect(address)) as database:
            for number, row in enumerate(rows):
                cells = [json.dumps(cell) if isinstance(cell, (dict, list)) else cell for cell in row]
                stores.run(
                    database, address,
                    "INSERT INTO bolt_log (message, context, level, level_name, created_at, extra,"
                    f" {user}, content, location) VALUES (?, ?, 200, 'INFO', ?, ?, ?, ?, ?)",
                    [*cells[:2], f"2099-01-01 00:{number // 60:02}:{number % 60:02}", *cells[2:]])
            database.commit()
        return browser.ask("GET", "/bolt/logviewer")

    return "log", step


ROWS = [
    ("plain", None, None, None, None, None),
    ("<b>markup</b> {title}", {"title": "<i>x</i>"}, {"ip": "1.2.3.4"}, {"id": 1, "username": "a&b"}, 3, {}),
    ("{a} and {b}", {"{a}": "one", "b": "two"}, {"list": ["x", "y"]}, None, 0, {"file": "x.php", "line": 3}),
    ("numbers", {"n": 1, "f": 1.5, "t": True, "z": None}, [], {"id": 7, "username": None}, None, ["a", "b"]),
    ("", [], {}, [], None, None),
]


def pages():
    views = ["", "about", "logviewer", "extensions", "extensions/Bolt%5CArticle%5CExtension",
             "kitchensink", "clearcache"]
    for name in USERS:
        yield f"{name} sees the pages", name, [get(f"/bolt/{view}") for view in views]
    for name in ["Bolt%5CArticle", "Bolt/Redactor/Extension", "Bolt/NewsWidget", "Bolt",
                 "Article", "Nothing", "Bolt%5CWeatherWidget%5CExtension/", "%5CExtension"]:
        yield f"extension {name}", "admin", [get(f"/bolt/extensions/{name}")]
    yield "log", "admin", [log(ROWS), log([(str(n), {}, {}, None, n, {}) for n in range(40)])] + [
        get(f"/bolt/logviewer?page={page}") for page in ["1", "2", "3", "99", "x", "-1", "0"]
    ]
    general = "config/bolt/config.yaml"
    yield "length of the log", "admin", [
        log([(str(n), {}, {}, None, n, {}) for n in range(9)]),
        change(general, ("\ncanonical:", "\nlog: { amount: 3 }\ncanonical:")),
        get("/bolt/logviewer"), get("/bolt/logviewer?page=2"),
    ]


def widgets(proxies):
    location = change("config/extensions/bolt-weatherwidget.yaml", ("\nlocation:", "\nlocation: Den Haag"))
    for name, items in NEWS.items():
        yield f"news: {name}", "admin", [
            THROUGH_PROXY, answers(proxies, news=(200, json.dumps(items))), get("/bolt/"), get("/bolt/"),
        ]
    yield "news: wrong JSON", "admin", [THROUGH_PROXY, answers(proxies, news=(200, "{")), get("/bolt/")]
    yield "news: error", "admin", [THROUGH_PROXY, answers(proxies, news=(500, "x")), get("/bolt/")]
    for name, text in WEATHER.items():
        yield name, "admin", [
            THROUGH_PROXY, location, answers(proxies, weather=(200, text)), get("/bolt/"),
            answers(proxies), get("/bolt/"), get("/bolt/clearcache"), get("/bolt/"),
        ]
    yield "weather with backgrounds", "admin", [
        THROUGH_PROXY, change("config/bolt/config.yaml", ("\nomit_backgrounds: true", "\nomit_backgrounds: false")),
        answers(proxies, weather=(200, WEATHER["weather"])), get("/bolt/"),
    ]


TYPES = """
notices:
    name: Notices
    singular_name: Notice
    slug: notices
    singular_slug: notice
    fields:
        title: { type: text, localize: true }
        slug: { type: slug, uses: [ title, nothing ] }
        Author: { type: text }
        wrong: { type: other }
        fields: { type: set, fields: { value: { type: text }, status: { type: text } } }
        list: { type: collection, fields: { name: { type: set, fields: { a: { type: text } } }, icon: { type: text } } }
unused:
    name: Unused locales
    singular_name: Unused
    slug: tags
    singular_slug: unused
    locales: [ en, nl ]
    fields: { title: { type: text } }
other_key:
    name: Other Name
    singular_name: Other
    fields: { title: { type: text }, slug: { type: slug, uses: title } }
"""


def notices():
    types = "config/bolt/contenttypes.yaml"
    general = "config/bolt/config.yaml"
    yield "notices: content types", "admin", [
        change(types, ("\npages:", f"\n{TYPES.strip()}\npages:")), get("/bolt/"),
    ]
    for name, text in [
        ("canonical", "canonical: https://example.org"),
        ("canonical without a scheme", "canonical: example.org:9000"),
    ]:
        yield f"notices: {name}", "admin", [
            change(general, ("\ncanonical: '%env(default::BOLT_CANONICAL)%'", f"\n{text}")), get("/bolt/"),
        ]
    yield "notices: maintenance", "admin", [
        change(general, ("\nmaintenance_mode: false", "\nmaintenance_mode: true")), get("/bolt/"), get("/pages"),
    ]


def cases(proxies):
    # PHP can have the settings of another program in its cache.
    yield "start", "admin", [get("/bolt/clearcache")]
    yield from pages()
    yield from widgets(proxies)
    yield from notices()


if __name__ == "__main__":
    own = [Proxy(port) for port in PORTS]
    result = run(cases(own), KNOWN, servers=Here)
    print("asked:", *sorted({address for proxy in own for address in proxy.asked}), sep="\n    ")
    sys.exit(result)
