#!/usr/bin/env python3
"""Compares the control panel of the port with that of Bolt.

    python3 compare/signed_in.py [--show N] [--only TEXT]

Bolt answers at BOLT_PHP (http://127.0.0.1:8041) and the port at BOLT_RUST
(http://127.0.0.1:8042), each with its own copy of the same database with the
example records of Bolt. A case is a list of steps of one browser: the program
does the same steps with both and compares the status, the headers and the text
of each answer.

All users have the password of `admin`, and all but `steve` are enabled:

    UPDATE bolt_user SET password =
        (SELECT password FROM bolt_user WHERE username = 'admin');
    UPDATE bolt_user SET status = 'enabled' WHERE username != 'steve';
"""

import argparse
import concurrent.futures
import difflib
import html
import http.client
import itertools
import os
import re
import sys
import urllib.parse

PHP = os.environ.get("BOLT_PHP", "http://127.0.0.1:8041")
RUST = os.environ.get("BOLT_RUST", "http://127.0.0.1:8042")
PASSWORD = "admin%1"
AGENT = "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0"
HEADERS = [
    "cache-control",
    "content-type",
    "expires",
    "location",
    "referrer-policy",
    "set-cookie",
    "vary",
    "link",
    "www-authenticate",
    "x-content-type-options",
    "x-frame-options",
    "x-xss-protection",
]
# What differs in each answer: tokens and random names.
CHANGING = [
    (re.compile(r"[0-9a-f]*\.[\w-]{20,}\.[\w-]{20,}"), "TOKEN"),
    # A notification of the port has no list of the PHP functions.
    (re.compile(r"(?s)(<div class=\"bolt__notification .*?<ul>\n).*?\s*</ul>"), r"\1</ul>"),
    # The widgets of other packages stand next to the dashboard.
    (re.compile(r'(?s) *<aside class="admin__body--aside">\s*<div class="widget" id="widget-(news|conf|weather).*?</aside>\n'), ""),
]
USERS = ["admin", "jane_chief", "tom_admin", "john_editor", "eddie"]
LISTS = [
    "/bolt/",
    "/bolt/?page=2",
    "/bolt/?page=900",
    "/bolt/?filter=a",
    "/bolt/?filter=%3Cb%3Ea%3C/b%3E",
    "/bolt/content/homepage",
    "/bolt/content/pages",
    "/bolt/content/page",
    "/bolt/content/entries",
    "/bolt/content/entries?page=2",
    "/bolt/content/entries?page=99",
    "/bolt/content/entries?page=0",
    "/bolt/content/entries?sortBy=title",
    "/bolt/content/entries?sortBy=-id&filter=a",
    "/bolt/content/entries?sortBy=author",
    "/bolt/content/entries?sortBy=nothing",
    "/bolt/content/entries?taxonomy=categories%3Dlove",
    "/bolt/content/entries?taxonomy=categories",
    "/bolt/content/entries?filter=zzzzq",
    "/bolt/content/pages?filter=%3Cb%3Ex&filterKey=title",
    "/bolt/content/blocks",
    "/bolt/content/people",
    "/bolt/content/products",
    "/bolt/content/nothing",
    "/bolt/menu/content",
    "/bolt/menu/configuration",
    "/bolt/menu/maintenance",
    "/bolt/menu/filemanagement",
    "/bolt/menu/zzz",
    "/bolt/login",
    "/bolt/nothing",
]
PERMISSIONS = [
    "/bolt/",
    "/bolt/content/pages",
    "/bolt/content/homepage",
    "/bolt/content/blocks",
    "/bolt/menu/maintenance",
    "/bolt/nothing",
    "/page/2",
]


class Browser:
    """One browser with its cookies."""

    def __init__(self, server, agent=AGENT):
        self.server = server
        self.address = urllib.parse.urlsplit(server)
        self.agent = agent
        self.cookies = {}
        self.body = ""

    def ask(self, method, path, fields=None, headers=None):
        connection = http.client.HTTPConnection(
            self.address.hostname, self.address.port, timeout=60
        )
        sent = {"Host": "bolt.test", **(headers or {})}
        if self.agent:
            sent["User-Agent"] = self.agent
        if self.cookies:
            sent["Cookie"] = "; ".join(f"{n}={v}" for n, v in self.cookies.items())
        body = None
        if isinstance(fields, bytes):
            # The caller gives the type of these.
            body = fields
        elif fields is not None:
            body = urllib.parse.urlencode(fields)
            sent["Content-Type"] = "application/x-www-form-urlencoded"
        connection.request(method, path, body, sent)
        answer = connection.getresponse()
        self.body = answer.read().decode("utf-8", "replace")
        kept = {name: [] for name in HEADERS}
        for name, value in answer.getheaders():
            name = name.lower()
            if name == "set-cookie":
                self.keep(value)
                value = re.sub(r"expires=[^;]*", "expires=*", value)
                # A second can pass before the server writes the header.
                value = value.replace("Max-Age=2591999", "Max-Age=2592000")
                value = re.sub(r"^(PHPSESSID|REMEMBERME)=(?!deleted)[^;]+", r"\1=*", value)
            if name in kept:
                kept[name].append("*" if name == "expires" else value)
        connection.close()
        return answer.status, kept, self.text()

    def keep(self, cookie):
        name, _, value = cookie.partition(";")[0].partition("=")
        if value == "deleted" or "Max-Age=0" in cookie:
            self.cookies.pop(name, None)
        else:
            self.cookies[name] = value

    def text(self):
        text = html.unescape(self.body)
        for pattern, replacement in CHANGING:
            text = pattern.sub(replacement, text)
        return text.replace(" admin__body--container--has-sidebar", "")

    def token(self, name):
        found = re.search(rf'name="{re.escape(name)}"[^>]* value="([^"]*)"', self.body)
        return html.unescape(found.group(1)) if found else ""


def get(path):
    return path, lambda browser: browser.ask("GET", path)


def sign_in(username, password, **more):
    def step(browser):
        browser.ask("GET", "/bolt/login")
        fields = {
            "login[username]": username,
            "login[password]": password,
            "login[_token]": browser.token("login[_token]"),
        }
        fields |= {f"login[{name}]": value for name, value in more.items()}
        return browser.ask("POST", "/bolt/login", fields)

    return f"sign in as {username}", step


def forget(name):
    def step(browser):
        browser.cookies.pop(name, None)
        return 0, {name: [] for name in HEADERS}, ""

    return f"remove the cookie {name}", step


def cases():
    yield "no user", [get(path) for path in PERMISSIONS + ["/bolt/login", "/bolt/logout"]]
    for path in LISTS:
        yield f"admin {path}", [sign_in("admin", PASSWORD), get(path)]
    for user in USERS:
        yield f"permissions of {user}", [
            sign_in(user, PASSWORD),
            *[get(path) for path in PERMISSIONS],
        ]


def sign_ins():
    """The cases that count wrong passwords, one after the other."""
    page = get("/bolt/menu/maintenance")
    login = get("/bolt/login")
    yield "wrong password", [sign_in("admin", "wrong"), login, login]
    yield "unknown user", [sign_in("nobody", "wrong"), login]
    yield "disabled user", [sign_in("steve", PASSWORD), login, page]
    yield "no name", [sign_in("", "wrong"), login]
    yield "no password", [sign_in("admin", ""), login]
    yield "wrong token", [sign_in("admin", PASSWORD, _token="x"), login, page]
    yield "by address", [sign_in("admin@example.org", PASSWORD), page]
    yield "page before sign-in", [
        get("/bolt/content/pages?page=1"),
        sign_in("admin", PASSWORD),
    ]
    yield "sign out", [
        sign_in("admin", PASSWORD),
        page,
        get("/bolt/logout"),
        login,
        page,
    ]
    yield "remember me", [
        sign_in("admin", PASSWORD, remember_me="1"),
        page,
        forget("PHPSESSID"),
        page,
        get("/bolt/logout"),
        page,
    ]
    yield "without remember me", [
        sign_in("admin", PASSWORD),
        forget("PHPSESSID"),
        page,
    ]
    yield "too many wrong passwords", [
        step for _ in range(6) for step in (sign_in("throttled", "wrong"), login)
    ]


def compare(case):
    name, steps = case
    browsers = [Browser(PHP), Browser(RUST)]
    found = []
    for title, step in steps:
        try:
            php, rust = (step(browser) for browser in browsers)
        except OSError as error:
            return name, len(steps), [f"{title}: no answer: {error}"]
        if php[0] != rust[0]:
            found.append(f"{title}: status: PHP {php[0]}, port {rust[0]}")
            continue
        for header in HEADERS:
            if php[1][header] != rust[1][header]:
                found.append(
                    f"{title}: {header}: PHP {php[1][header]}, port {rust[1][header]}"
                )
        if php[2] != rust[2]:
            found.append(f"{title}: text")
            lines = difflib.unified_diff(
                php[2].splitlines(), rust[2].splitlines(), "PHP", "port", lineterm="", n=0
            )
            found.extend(line[:300] for line in lines)
    return name, len(steps), found


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--show", type=int, default=12, help="lines for each case")
    parser.add_argument("--only", default="", help="a part of the names of the cases")
    options = parser.parse_args()
    chosen, ordered = (
        [case for case in some if options.only in case[0]] for some in (cases(), sign_ins())
    )
    different = steps = 0
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        results = itertools.chain(pool.map(compare, chosen), map(compare, ordered))
        for name, count, found in results:
            steps += count
            if found:
                different += 1
                print(f"DIFFERENT {name}")
                print("\n".join("    " + line for line in found[: options.show]))
    print(f"{len(chosen) + len(ordered)} cases with {steps} answers compared, {different} different")
    return 1 if different else 0


if __name__ == "__main__":
    sys.exit(main())
