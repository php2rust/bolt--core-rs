#!/usr/bin/env python3
"""Compares the administration pages of the port with those of Bolt.

    python3 compare/administration.py [--show N] [--only TEXT]

The site is that of `editor.py`. `servers.py` says what the program compares.
"""

import re
import sys

from servers import run
from signed_in import USERS, Browser, sign_in

# Cases where the port does not do what Bolt does.
KNOWN = {
    "profile with errors": "Bolt writes the address of the user as the browser in its log",
}
NEW = {
    "username": "new_user",
    "displayName": "New User",
    "plainPassword": "secret%1",
    "email": "new@example.org",
    "locale": '["nl"]',
    "avatar": {"filename": "avatars/a.png"},
    "about": "About <b>me</b>",
    "roles": '["ROLE_EDITOR","ROLE_ADMIN"]',
    "status": '["enabled"]',
}
OLD = {
    "displayName": "Changed",
    "plainPassword": "",
    "email": "changed@example.org",
    "locale": '["ja"]',
    "avatar": {"filename": ""},
    "about": "",
}


def get(path):
    return f"GET {path}", lambda browser: browser.ask("GET", path)


def names(prefix, values):
    """The names of the form fields: `user[avatar][filename]`."""
    for name, value in values.items():
        if isinstance(value, dict):
            yield from names(f"{prefix}[{name}]", value)
        elif value is not None:
            yield f"{prefix}[{name}]", value


def user(path, values, token=None, **changes):
    """Sends the form of a user."""

    def step(browser):
        browser.ask("GET", path)
        own = browser.token("user[_token]") if token is None else token
        fields = dict(names("user", values | changes | {"_token": own}))
        return browser.ask("POST", path, fields)

    return f"POST {path}", step


def follow(link, token=None):
    """A link of the list of users: `user-status/3` and the text after its token."""

    def step(browser):
        browser.ask("GET", "/bolt/users")
        found = re.search(r"_csrf_token=([\w.-]+)", browser.body)
        own = (found.group(1) if found else "") if token is None else token
        path, _, more = link.partition("?")
        return browser.ask("GET", f"/bolt/{path}?_csrf_token={own}&{more}")

    return f"GET {link}", step


def enter(name, password):
    """Another person signs in, and sees the dashboard."""

    def step(browser):
        other = Browser(browser.server)
        sign_in(name, password)[1](other)
        return other.ask("GET", "/bolt/profile-edit")

    return f"{name} signs in", step


def list_of_users():
    for query in [
        "",
        "?page=1",
        "?page=2",
        "?page=x",
        "?sortBy=id",
        "?sortBy=-id",
        "?sortBy=lastseenAt",
        "?sortBy=-email",
        "?sortBy=nothing",
        "?sortBy=id%20DESC",
        "?sortBy=",
        "?filter=jane",
        "?filter=ROLE_ADMIN&sortBy=-displayName",
        "?filter=%3Cb%3Ejane",
        "?filter=nobody",
        "?filter=%25",
    ]:
        yield f"users {query}", "admin", [get(f"/bolt/users{query}")]


def wrong_users():
    yield "short name", {"displayName": "x"}
    yield "no display name", {"displayName": "  "}
    yield "long display name", {"displayName": "x" * 51}
    yield "no username", {"username": ""}
    yield "short username", {"username": "x"}
    yield "username with other characters", {"username": "Név Ünal-9"}
    yield "known username", {"username": "jane_chief"}
    yield "address in capitals", {"email": "JANE_ADMIN@example.org"}
    yield "known address", {"email": "jane_admin@example.org"}
    yield "no address", {"email": ""}
    yield "wrong address", {"email": "not an address"}
    yield "short password", {"plainPassword": "12345"}
    yield "no password", {"plainPassword": ""}
    yield "other locale", {"locale": '["xx"]'}
    yield "no locale", {"locale": None}
    yield "wrong role", {"roles": '["ROLE_NOTHING"]'}
    yield "no role", {"roles": "[]"}
    yield "roles without JSON", {"roles": "ROLE_ADMIN"}
    yield "wrong status", {"status": '["other"]'}
    yield "no avatar", {"avatar": None}
    yield "disabled", {"status": '["disabled"]'}
    yield "more fields", {"other": "x"}
    yield "markup", {"displayName": "<b>x</b> & 'y' \"z\"", "about": "<script>"}
    yield "wrong token", {"token": "wrong"}


def cases():
    yield from list_of_users()
    for name in USERS:
        paths = ["users", "user-edit/add", "user-edit/3", "user-edit/99", "profile-edit"]
        yield f"{name} sees the pages of users", name, [get(f"/bolt/{path}") for path in paths]
    add = "/bolt/user-edit/add"
    yield "new user", "admin", [
        user(add, NEW), get("/bolt/users"), enter("new_user", "secret%1"),
    ]
    for name, changes in wrong_users():
        token = changes.pop("token", None)
        yield f"new user: {name}", "admin", [user(add, NEW, token, **changes), get("/bolt/users")]
    edit = "/bolt/user-edit/3"
    yield "user", "admin", [
        user(edit, OLD, roles='["ROLE_USER"]', status='["disabled"]'),
        get("/bolt/users"),
        get(edit),
        enter("jane_chief", "admin%1"),
    ]
    yield "user with another password", "admin", [
        user(edit, OLD, plainPassword="other%1", roles='["ROLE_ADMIN"]', status='["enabled"]'),
        enter("jane_chief", "admin%1"),
        enter("jane_chief", "other%1"),
    ]
    yield "user with another name", "admin", [
        user(edit, OLD, username="other", roles='["ROLE_ADMIN"]', status='["enabled"]'), get(edit),
    ]
    for name, changes in [
        ("short password", {"plainPassword": "123"}),
        ("known address", {"email": "tom_admin@example.org"}),
        ("no role and no status", {}),
        ("wrong locale", {"locale": "nl"}),
    ]:
        yield f"user: {name}", "admin", [user(edit, OLD, **changes), get(edit), get("/bolt/users")]
    yield "users without permission", "john_editor", [
        user(edit, OLD), user(add, NEW), follow("user-status/3?status=disabled"),
        follow("user-delete/3"),
    ]
    for name in USERS:
        yield f"profile of {name}", name, [
            user("/bolt/profile-edit", OLD, roles='["ROLE_DEVELOPER"]', status='["disabled"]'),
            get("/bolt/profile-edit"),
            get("/bolt/"),
        ]
    yield "profile with another password", "jane_chief", [
        user("/bolt/profile-edit", OLD, plainPassword="other%1"),
        get("/bolt/"),
        enter("jane_chief", "other%1"),
    ]
    yield "profile with errors", "jane_chief", [
        user("/bolt/profile-edit", OLD, email="x", displayName=""), get("/bolt/profile-edit"),
    ]
    for query in ["status=disabled", "status=enabled", "status=x", "", "status[]=x"]:
        yield f"status {query}", "admin", [
            follow(f"user-status/3?{query}"), get("/bolt/users"),
        ]
    for link in ["user-delete/3", "user-delete/1", "user-delete/99", "user-status/99"]:
        yield link, "admin", [follow(link), get("/bolt/users"), get("/bolt/content/pages")]
        yield f"{link} without a token", "admin", [follow(link, "x"), get("/bolt/users")]


if __name__ == "__main__":
    sys.exit(run(cases(), KNOWN))
