#!/usr/bin/env python3
"""Compares the API of the port with that of Bolt: the status, the headers and
the text of each answer.

    python3 compare/api.py [--only TEXT] [--show N]

Bolt answers at BOLT_PHP (http://127.0.0.1:8041) and the port at BOLT_RUST
(http://127.0.0.1:8042), each with its own copy of the same database.
"""

import argparse
import concurrent.futures
import difflib
import http.client
import json
import re
import sys
import urllib.parse

from signed_in import PHP, RUST

HEADERS = [
    "allow", "cache-control", "content-location", "content-type", "etag", "expires", "link",
    "referrer-policy", "vary", "www-authenticate", "x-content-type-options", "x-frame-options",
    "x-xss-protection",
]
RESOURCES = ["contents", "fields", "relations"]
FORMATS = ["", ".json", ".jsonld", ".jsonapi"]
TYPES = [
    "*/*", "application/json", "application/ld+json", "application/vnd.api+json", "text/html", "image/png",
    "application/*", "application/*+json", "*", "garbage", "application/problem+json",
    "application/json;q=0.1, application/ld+json", "application/json; version=1", "*/*; charset=utf-8",
    "Application/LD+JSON", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
    "application/vnd.openapi+json", "application/vnd.openapi+yaml", "text/*", "application/xml", ",", ";q=1",
]
FILTERS = {
    "contents": [
        "page=2", "page=4", "page=5", "page=99", "page=0", "page=-1", "page=abc", "page=", "page[]=1", "page=1.9",
        "page=99999999999999999999", "pageSize=5", "itemsPerPage=2", "pagination=false", "partial=true", "id=5",
        "id[]=5&id[]=7", "id=abc", "id[]=", "id[]=5&id[]=x", "id=/api/contents/5", "id=/api/fields/5",
        "id=/api/contents/5.jsonld", "id=05", "id=%205", "id[a]=5", "id[3]=5", "contentType=page", "contentType=pages",
        "contentType[]=pages&contentType[]=entries", "contentType=", "contentType=blocks", "contentType=PAGES",
        "status=draft", "status=published", "status[x]=published", "title=x", "listFormat=x",
        "createdAt=2026-11-25%2009:02:29", "createdAt=yesterday", "depublishedAt=", "nothing=1", "order[id]=desc",
        "author=1", "author=x", "author[]=1&author[]=2", "author=/api/contents/5", "author=1.5", "fields=1",
        "fields[]=1&fields[]=30", "taxonomies=1", "relationsFromThisContent=1", "relationsToThisContent=1",
        "contentType=pages&page=1", "contentType=pages&page=2", "b=2&a=1&page=2", "a%20b=c%2Fd%26&page=2",
        "contentType=pages&author=1&fields=22", "filter[contentType]=pages", "filter[contentType]=pages&page[page]=2",
        "page[page]=2", "page[number]=2", "sort=-id", "sort=id,-title", "include=fields", "fields[Content]=status",
        "a[b][0]=1&a[b][1]=2", "a[0][b]=1", "status=published&status=draft", "taxonomies.slug=love",
    ],
    "fields": [
        "page=2", "name=title", "name=tit", "name=TITLE", "name=title&page=2", "name[]=title&name[]=slug", "version=1",
        "version=x", "sortorder=0", "sortorder=5", "id=30", "content=5", "content=/api/contents/5", "content=0",
        "content[]=5&content[]=6&name=slug", "parent=/api/fields/120", "parent=120", "translations=1", "type=text",
        "value=x", "include=content", "locale=nl",
    ],
    "relations": [
        "page=2", "page=3", "page=4", "id=1", "id[]=1&id[]=22", "id=abc", "id=100", "position=0", "position=1", "position=",
        "toContent=x", "fromContent=abc", "fromContent=5", "fromContent=/api/contents/5",
        "fromContent[]=5&fromContent[]=/api/contents/11", "toContent=5", "include=fromContent",
        "include=fromContent,toContent", "include=other", "name=x",
    ],
}
ITEMS = {
    "contents": [1, 3, 5, 9, 10, 20, 40, 56, 74, 80, 104, 122, 140, 0, -1, 9999, "abc", "3abc", "03"],
    "fields": [1, 2, 30, 120, 169, 400, 600, 304, 1563, 700, 800, 1000, 1525, 0, 99999, "abc"],
    "relations": [1, 2, 3, 100, 0, 9999, "abc"],
}
DOCUMENTS = [
    "docs", "docs.jsonld", "docs.jsonopenapi", "docs.html", "docs.yamlopenapi", "docs.json", "docs.jsonapi",
    "docs.xml", "docs?format=json", "nothing", "", "index.json", ".well-known/genid/1", "validation_errors/1",
    "contexts/Content", "contexts/Field", "contexts/Relation", "contexts/Error", "contexts/ConstraintViolation",
    "contexts/ConstraintViolationList", "contexts/Entrypoint", "contexts/Field.jsonld", "contexts/Field.json",
    "contexts/Nope", "contexts/content", "errors/404.json", "errors/404.jsonld", "errors/404.jsonapi",
    "errors/500.jsonld", "errors/abc", "contents/3.xml", "contents/3.html", "contents.xml",
    "contents/3/", "contents/", "contents/3/other", "contents/3/fields.xml",
]
# PHP looks for a part of the number of a record, which is an error of the
# query. The port gives the relations of the record.
KNOWN = {
    # Symfony 8 writes an empty object as `{}`, Symfony 6.4 as `{  }`.
    r"yaml": "an empty object in YAML",
    # Bolt has a route here that no request can use.
    # PHP gives `[]` for a field that is a collection or a set, and an error
    # for a list with one of them in JSON:API.
    r"sortorder=0|fields/(304|1563)": "a field with other fields",
    r"validation_errors": "a page that is not there",
    r"relations\S*\?(from|to)Content(\[\])?=(5|/api/contents)": "relations of a record",
}


def cases():
    """The requests: method, path and headers."""
    yield from ((f"GET {path}", "GET", path, {}) for path in DOCUMENTS)
    for path in ["docs", "contexts/Field", "relations/1", "relations/0", "relations", "docs.jsonld", "contents/3.jsonapi"]:
        for accept in TYPES:
            yield f"GET {path} ({accept})", "GET", path, {"Accept": accept}
    for resource in RESOURCES:
        for end in FORMATS:
            yield f"GET {resource}{end}", "GET", resource + end, {}
            for number in ITEMS[resource]:
                yield f"GET {resource}/{number}{end}", "GET", f"{resource}/{number}{end}", {}
        for query in FILTERS[resource]:
            for end in FORMATS[1:]:
                path = f"{resource}{end}?{query}"
                yield f"GET {path}", "GET", path, {}
        for method in ["HEAD", "OPTIONS", "POST", "PATCH"]:
            for path in [resource, f"{resource}/3", f"{resource}/3.jsonld?a=b"]:
                yield f"{method} {path}", method, path, {}
    for number in [1, 3, 9, 104, 0, 9999, "abc"]:
        for end in ["", ".jsonld", ".jsonapi", ".jsonld?name=slug", ".jsonld?content=5", ".jsonapi?page=2", ".json?page=0"]:
            yield f"GET contents/{number}/fields{end}", "GET", f"contents/{number}/fields{end}", {}
    for locale in ["nl", "ja", "de"]:
        yield f"GET contents/3 in {locale}", "GET", "contents/3", {"Accept-Language": locale}
        yield f"GET contents/3?_locale={locale}", "GET", f"contents/3?_locale={locale}", {}


def ask(server, method, path, headers):
    """Sends a request and gives the answer as lines of text."""
    host = urllib.parse.urlsplit(server).netloc
    connection = http.client.HTTPConnection(host, timeout=120)
    sent = {"Accept": "*/*", **headers}
    connection.request(method, urllib.parse.quote(f"/api/{path}" if path else "/api/", safe="/?=&%[]:,.-+@"), headers=sent)
    answer = connection.getresponse()
    body = answer.read().decode("utf-8", "replace").replace(host, "HOST")
    lines = [str(answer.status)]
    for name in HEADERS:
        for value in answer.headers.get_all(name) or []:
            if name == "expires":
                value = "DATE"
            # The names of the servers are in the documents.
            if name == "etag" and ("HOST" in body or method == "HEAD"):
                value = "TAG"
            lines.append(f"{name}: {value.replace(host, 'HOST')}")
    connection.close()
    kind = answer.headers.get("content-type", "")
    if "json" in kind and body:
        try:
            return lines, body, json.dumps(json.loads(body), indent=1, ensure_ascii=False)
        except ValueError:
            return lines, body, f"NO JSON: {body}"
    if "html" in kind:
        body = re.sub(r"[0-9a-f]*\.[\w-]{20,}\.[\w-]{20,}", "TOKEN", body)
        body = re.sub(r"\s*\n\s*", "\n", body)
    return lines, body, body


def compare(case):
    """The differences of one case."""
    name, method, path, headers = case
    php, rust = (ask(server, method, path, headers) for server in (PHP, RUST))
    if php[:2] == rust[:2]:
        return name, []
    if php[0] == rust[0] and php[2] == rust[2]:
        at = next(i for i, (a, b) in enumerate(zip(php[1] + "\0", rust[1] + "\0")) if a != b)
        return name, [f"-{php[1][max(at - 60, 0):at + 60]}", f"+{rust[1][max(at - 60, 0):at + 60]}"]
    lines = [[*answer[0], *answer[2].splitlines()] for answer in (php, rust)]
    return name, [line[:300] for line in difflib.unified_diff(*lines, lineterm="", n=0)][2:]


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--only", default="")
    parser.add_argument("--show", type=int, default=8)
    options = parser.parse_args()
    chosen = [case for case in cases() if options.only in case[0]]
    different = known = 0
    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        for name, lines in pool.map(compare, chosen):
            if not lines:
                continue
            reason = next((reason for text, reason in KNOWN.items() if re.search(text, name)), None)
            if reason:
                known += 1
                continue
            different += 1
            print(f"DIFFERENT {name}")
            for line in lines[: options.show]:
                print(f"    {line}")
    print(f"{len(chosen)} cases, {different} different, {known} known")
    sys.exit(different > 0)


if __name__ == "__main__":
    main()
