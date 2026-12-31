#!/usr/bin/env python3
"""Compares the public pages of the port with those of Bolt.

    python3 compare/pages.py [--limit N] [--show N] [PATH...]

Bolt answers at BOLT_PHP (http://127.0.0.1:8041) and the port at BOLT_RUST
(http://127.0.0.1:8042), each with its own copy of the same database. The
program follows the links of Bolt's pages, asks both for each page and compares
the status, the headers and the text.

Two servers can give another order for `random`, so the block of the front page
that uses it is left out.
"""

import argparse
import concurrent.futures
import difflib
import html
import http.client
import os
import re
import sys
import urllib.parse

PHP = os.environ.get("BOLT_PHP", "http://127.0.0.1:8041")
RUST = os.environ.get("BOLT_RUST", "http://127.0.0.1:8042")

# Paths that no link leads to: errors, redirects, other forms of an address.
EXTRA = [
    "/",
    "/nl/",
    "/nl",
    "/xx/",
    "/nothing",
    "/blocks",
    "/entry/23",
    "/entry/1",
    "/entry/9999",
    "/entries/",
    "/fr/entries",
    "/en/entries",
    "/nl/pages",
    "/en/entry/1",
    "/page/10",
    "/homepage",
    "/homepage/1",
    "/search",
    "/search?q=lorem",
    "/search?q=lorem&page=2",
    "/search?search=et+qui",
    "/search?searchTerm=%3Cb%3Ea",
    "/search?q=nothingatall",
    "/en/search?q=est",
    "/entries?page=2",
    "/entries?page=0",
    "/entries?page=999",
    "/entries?page=x",
    "/entries?order=title",
    "/entries?order=-title",
    "/entries?order=id",
    "/entries?title--like=qui",
    "/entries?title=",
    "/entries?unknown=1",
    "/entries?categories=news",
    "/entries?status=draft",
    "/entries?author=1",
    "/entries?anything=est",
    "/categories/news",
    "/categories/news?page=2",
    "/categories/nothing",
    "/category/news",
    "/tags/none",
    "/nothing/at/all",
    "/en/nothing/1",
    "/nl/entries",
    "/people",
    "/products",
    "/products?price--like=1",
]
# Addresses that this comparison does not cover.
SKIPPED = re.compile(r"^/(bolt|thumbs|theme|files|assets|bundles)(/|$)")
HEADERS = [
    "cache-control",
    "content-type",
    "expires",
    "location",
    "permissions-policy",
    "referrer-policy",
    "set-cookie",
    "vary",
    "link",
    "x-content-type-options",
    "x-frame-options",
    "x-powered-by",
    "x-xss-protection",
]
RANDOM = re.compile(r"(?s)<!-- (Team overview|3 column block) -->.*?</section>")


def ask(server, path):
    address = urllib.parse.urlsplit(server)
    connection = http.client.HTTPConnection(address.hostname, address.port, timeout=60)
    connection.request("GET", path, headers={"Host": "bolt.test"})
    answer = connection.getresponse()
    body = answer.read().decode("utf-8", "replace")
    headers = {name: [] for name in HEADERS}
    for name, value in answer.getheaders():
        if name.lower() in headers:
            headers[name.lower()].append(value)
    connection.close()
    # The session and the time differ in each answer.
    headers["set-cookie"] = [
        re.sub(r"expires=[^;]*", "expires=*", re.sub(r"PHPSESSID=\w+", "PHPSESSID=*", one))
        for one in headers["set-cookie"]
    ]
    headers["expires"] = ["*" for _ in headers["expires"]]
    return answer.status, headers, RANDOM.sub("", body)


def links(body):
    for link in re.findall(r'href="([^"]*)"', body):
        link = urllib.parse.urlsplit(html.unescape(link))
        if link.netloc not in ("", "bolt.test") or not link.path.startswith("/"):
            continue
        if not SKIPPED.match(link.path):
            yield link.path + ("?" + link.query if link.query else "")


def compare(path):
    try:
        php, rust = ask(PHP, path), ask(RUST, path)
    except OSError as error:
        return path, php_links(""), [f"no answer: {error}"]
    found = []
    if php[0] != rust[0]:
        found.append(f"status: PHP {php[0]}, port {rust[0]}")
    for name in HEADERS:
        if php[1][name] != rust[1][name]:
            found.append(f"{name}: PHP {php[1][name]}, port {rust[1][name]}")
    if php[2] != rust[2]:
        lines = difflib.unified_diff(
            php[2].splitlines(), rust[2].splitlines(), "PHP", "port", lineterm="", n=0
        )
        found.extend(line[:300] for line in lines)
    return path, php_links(php[2]), found


def php_links(body):
    return set(links(body))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--limit", type=int, default=400, help="the number of pages")
    parser.add_argument("--show", type=int, default=12, help="lines for each page")
    parser.add_argument("paths", nargs="*", help="compare only these")
    options = parser.parse_args()
    waiting = list(options.paths or EXTRA)
    seen, different = set(waiting), 0
    done = 0
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        while waiting and done < options.limit:
            batch, waiting = waiting[: options.limit - done], waiting[options.limit - done :]
            for path, more, found in pool.map(compare, batch):
                done += 1
                if found:
                    different += 1
                    print(f"DIFFERENT {path}")
                    print("\n".join("    " + line for line in found[: options.show]))
                if not options.paths:
                    waiting += sorted(more - seen)
                    seen |= more
    print(f"{done} pages compared, {different} different, {len(waiting)} not visited")
    return 1 if different else 0


if __name__ == "__main__":
    sys.exit(main())
