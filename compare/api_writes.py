#!/usr/bin/env python3
"""Compares the changes that clients make with the API of the port with those of
Bolt: the answers and the rows of the database.

    python3 compare/api_writes.py [--show N] [--only TEXT]

The servers and the variables are those of `editor.py`. The program gives the
user `eddie` the role ROLE_WEBSERVICE and takes it away at the end.
"""

import base64
import json
import sqlite3
import sys

import signed_in
from servers import DATABASES, PHP, RUST, Servers, run
from signed_in import PASSWORD, Browser

signed_in.HEADERS += [
    name for name in ["allow", "content-location", "link", "vary", "www-authenticate"]
    if name not in signed_in.HEADERS
]
ROLE = '["ROLE_WEBSERVICE"]'
FORMATS = {"": "application/json", ".jsonld": "application/ld+json", ".jsonapi": "application/vnd.api+json"}
ITEMS = {
    "contents": ["3", "20", "40", "9", "9999", "abc", "3abc", "0"],
    "fields": ["30", "120", "304", "1563", "99999", "abc"],
    "relations": ["1", "2", "100", "9999", "abc"],
}
# Documents that Bolt refuses.
WRONG = {
    "contents/3": [
        "{", "", "5", '"x"', "null", "true", "1.5", '{"status":5}', '{"status":null}', '{"status":["x"]}',
        '{"contentType":5}', '{"createdAt":"garbage"}', '{"createdAt":5}', '{"createdAt":""}', '{"publishedAt":"garbage"}',
        '{"id":"x"}', '{"id":4}', '{"id":"/api/contents/4"}', '{"id":"/api/fields/3"}', '{"fields":5}',
        '{"fields":"x"}', '{"fields":[5]}', '{"fields":[null]}',
    ],
    "fields/30": [
        "{", "5", "null", '{"name":5}', '{"name":null}', '{"content":"x"}', '{"content":"/api/contents/9999"}',
        '{"content":"/api/contents/9"}', '{"content":"/api/fields/3"}', '{"content":5}', '{"content":true}',
        '{"id":"31"}',
    ],
    "relations/1": [
        "{", "null", '{"fromContent":"x"}', '{"fromContent":5}', '{"fromContent":"/api/relations/1"}',
        '{"fromContent":"/api/contents/5","toContent":"/api/contents/9999"}', '{"id":2}',
        '{"fromContent":"/api/contents/5","toContent":"/api/contents/23","position":"x"}',
        '{"fromContent":"/api/contents/5","toContent":"/api/contents/23","position":null}',
        '{"fromContent":"/api/contents/5","toContent":"/api/contents/23","position":1.5}',
    ],
}
# In Bolt a PUT makes a new thing: it loses what the document does not have, or
# it fails. The port changes only what the document has.
KEPT = "Bolt loses the parts that the document does not have, or fails"
CHANGES = {
    "contents/3": [
        '{}', '[1]', '{"status":"draft"}', '{"contentType":"pages","status":"draft"}', '{"contentType":"nothing"}',
        '{"contentType":"pages","createdAt":"2020-01-02T03:04:05+00:00"}', '{"depublishedAt":null}',
        '{"contentType":"pages","fields":[]}', '{"fields":[{"name":"heading","value":["x"]}]}',
        '{"fields":[{"name":"nothing","value":"x"}]}',
    ],
    "fields/30": [
        '{}', '{"value":["new"]}', '{"value":"new"}', '{"value":5}', '{"value":null}', '{"name":"nothing"}',
        '{"content":"/api/contents/3","name":"heading","value":["new"]}',
    ],
    "relations/1": [
        '{}', '{"position":3}', '{"fromContent":"/api/contents/5","toContent":"/api/contents/23","position":3}',
        '{"fromContent":"/api/contents/2"}', '{"toContent":"/api/contents/2"}',
    ],
}
KNOWN = {f"PUT {path} {text}": KEPT for path, texts in CHANGES.items() for text in texts}
KNOWN |= {f"PUT {path} as JSON:API {number}": KEPT for path in CHANGES for number in range(2)}

KNOWN |= {
    f"PUT {name}": "Bolt has another text or fails for a wrong address in the document"
    for name in [
        'contents/3 {"id":"/api/contents/4"}', 'contents/3 {"id":"/api/fields/3"}',
        'contents/3.jsonld {"id":4}', 'fields/30.jsonld {"id":"31"}',
        'relations/1.jsonld {"id":2}',
    ]
}


def basic(user, password=PASSWORD):
    return {"Authorization": "Basic " + base64.b64encode(f"{user}:{password}".encode()).decode()}


class Clients(Servers):
    """The two servers. The client `eddie` has a session, because the check of
    a password takes most of the time of a request. All others are new."""

    def users(self, user):
        if user in self.browsers:
            return self.browsers[user]
        held = [Browser(PHP), Browser(RUST)]
        if user:
            for browser in held:
                if browser.ask("GET", "/api/relations/1", None, basic(user))[0] != 200:
                    sys.exit(f"{user} can not sign in")
            self.browsers[user] = held
        return held


def request(method, path, text=None, **headers):
    sent = {"Accept": "*/*", **{name.replace("_", "-"): value for name, value in headers.items()}}
    body = None if text is None else text.encode()
    return f"{method} {path}", lambda browser: browser.ask(method, f"/api/{path}", body, sent)


def put(path, text, kind="application/json", **more):
    return request("PUT", path, text, Content_Type=kind, **more)


def cases():
    for resource, numbers in ITEMS.items():
        for number in numbers:
            for end in FORMATS:
                path = f"{resource}/{number}{end}"
                yield f"DELETE {path}", "eddie", [
                    request("DELETE", path), request("GET", path), request("DELETE", path),
                ]
        path = f"{resource}/{numbers[0]}"
        for user in [None, "john_editor", "steve", "nobody"]:
            sent = basic(user) if user else {}
            for name in [path, f"{path}.json", f"{resource}/9999", f"{resource}/abc"]:
                yield f"DELETE {name} by {user}", "", [request("DELETE", name, **sent)]
            for text in ["{", "{}"]:
                yield f"PUT {path} {text} by {user}", "", [put(path, text, **sent)]
            yield f"PUT {path} as text by {user}", "", [put(path, "{", "text/plain", **sent)]
        yield f"DELETE {path} with a wrong password", "", [
            request("DELETE", path, **basic(f"other_{resource}", "wrong")),
        ]
        for accept in ["text/html", "application/ld+json", "garbage"]:
            yield f"DELETE {path} ({accept})", "eddie", [request("DELETE", path, Accept=accept)]
            yield f"PUT {path} ({accept})", "eddie", [put(path, "{", Accept=accept)]
        yield f"DELETE {path}?a=b", "eddie", [request("DELETE", f"{path}?a=b")]
        yield f"DELETE {path} as text", "eddie", [request("DELETE", path, "x", Content_Type="text/plain")]
        for number in ["0", "9999", "abc"]:
            yield f"PUT {resource}/{number}", "eddie", [put(f"{resource}/{number}", "{}")]
        for kind in ["text/plain", "application/json; charset=utf-8", "Application/JSON", "x", "application/json;"]:
            yield f"PUT {path} as {kind}", "eddie", [put(path, "{", kind)]
        yield f"PUT {path} without a type", "eddie", [request("PUT", path, "{")]
    for path, texts in WRONG.items():
        for text in texts:
            for end, kind in list(FORMATS.items())[:2]:
                yield f"PUT {path}{end} {text}", "eddie", [put(path + end, text, kind), request("GET", path)]
    for path, texts in CHANGES.items():
        for text in texts:
            yield f"PUT {path} {text}", "eddie", [put(path, text), request("GET", path)]
        for number, data in enumerate([{"attributes": {"position": 2, "status": "draft"}}, {}]):
            text = json.dumps({"data": {"type": "x", **data}})
            yield f"PUT {path} as JSON:API {number}", "eddie", [put(path, text, FORMATS[".jsonapi"])]


def with_role():
    """Gives the role and returns the roles that were there."""
    held = []
    for path in DATABASES:
        with sqlite3.connect(path) as database:
            roles = database.execute("SELECT roles FROM bolt_user WHERE username = 'eddie'").fetchone()
            held.append((path, roles))
            database.execute("UPDATE bolt_user SET roles = ? WHERE username = 'eddie'", (ROLE,))
    return held


def main():
    held = with_role()
    try:
        return run(cases(), KNOWN, servers=Clients)
    finally:
        for path, roles in held:
            with sqlite3.connect(path) as database:
                database.execute("UPDATE bolt_user SET roles = ? WHERE username = 'eddie'", roles)


if __name__ == "__main__":
    sys.exit(main())
