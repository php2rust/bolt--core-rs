#!/usr/bin/env python3
"""Compares the files that a user sends, and the lists for the scripts of the
editor, of the port with those of Bolt.

    python3 compare/uploads.py [--show N] [--only TEXT]

The site is that of `files.py`. The site also reads files from addresses, but
not from its own network. For these cases BOLT_PUBLIC_ADDRESS must be an address
of this computer that looks like a public one, for example after
`ip address add 198.41.0.77/32 dev lo`; without it the program skips them.
"""

import http.server
import io
import os
import re
import sys
import threading
import urllib.parse

from PIL import Image

from files import Sites
from servers import CHANGING, get, run

ADDRESS = os.environ.get("BOLT_PUBLIC_ADDRESS")
PORT = 2529
INCOMPLETE = ["", "&name=select", "&order=id"]
KNOWN = {
    **{f"options that are not complete {query}": "Bolt fails with an error of PHP" for query in INCOMPLETE},
    "address: Some%20Box.png?size=3": "Bolt makes the folder also for a file that it refuses",
    "address: empty.txt": "Bolt makes the folder also for a file that it refuses",
    "address: box": "Bolt makes the folder also for a file that it refuses",
    "embed: nobody": "the error is that of another program",
    "address: nobody": "the error is that of another program",
    "drawing": "another program cleans the file",
    "no file": "Bolt fails with an error of PHP",
    "two files": "Bolt stores both files and then fails with an error of PHP",
    "article: no file": "Bolt fails with an error of PHP",
    "article: outside": "Bolt stores the file outside of the location",
    "article: themes as an editor": "Bolt does not look at the permission",
    "address: a file that is too large": "the port stops to read, so that the size is not the same",
}
CHANGING += [
    (re.compile(r'(?<=The ")[^"]*/[^"/]*(?=" file does not exist)'), "FILE"),
    (re.compile(r"(?<=_csrf_token=)[\w.%-]+"), "TOKEN"),
]
BOUNDARY = "a-boundary-of-the-comparison"
SCRIPT = b"""<?xml version="1.0"?>
<svg xmlns="http://www.w3.org/2000/svg" width="10" height="20"><script>alert(1)</script>
<rect width="5" height="5" fill="red" onclick="alert(2)"/></svg>
"""


def picture(kind="PNG", size=(30, 20)):
    held = io.BytesIO()
    Image.new("RGB", size, (200, 30, 40)).save(held, kind)
    return held.getvalue()


def multipart(fields, files):
    """The body of a form with files: name of the field, name and contents."""
    lines = []
    for name, value in fields.items():
        lines += [f"--{BOUNDARY}", f'Content-Disposition: form-data; name="{name}"', "", value]
    body = "".join(line + "\r\n" for line in lines).encode()
    for name, filename, contents in files:
        head = f'Content-Disposition: form-data; name="{name}"; filename="{filename}"'
        body += f"--{BOUNDARY}\r\n{head}\r\nContent-Type: application/octet-stream\r\n\r\n".encode()
        body += contents + b"\r\n"
    return body + f"--{BOUNDARY}--\r\n".encode()


def token(browser, name):
    """The token for the uploads of the editor (`upload`) or of an extension."""
    browser.ask("GET", "/bolt/edit/74")
    page = browser.body.replace("&quot;", '"').replace("\\", "")
    pattern = {
        "upload": r""":csrf-token='"([^"]+)"'""",
        "record": r'name="_csrf_token" value="([^"]+)"',
        "article": r"article_images\?_csrf_token=([\w.-]+)",
        "redactor": r"redactor_images\?_csrf_token=([\w.-]+)",
    }[name]
    found = re.search(pattern, page)
    if found is None:
        raise RuntimeError(f"There is no token `{name}` in the page: {browser.body[:200]}")
    return found.group(1)


def send(path, *files, name="upload", query="location=files", valid=True, field="file", fields=None):
    def step(browser):
        csrf = token(browser, name) if valid else "wrong"
        body = multipart({"_csrf_token": csrf, **(fields or {})}, [(field, *file) for file in files])
        kind = {"Content-Type": f"multipart/form-data; boundary={BOUNDARY}"}
        return browser.ask("POST", f"/bolt/async/{path}?{query}", body, kind)

    return f"POST {path}?{query}", step


def fetch(url, query="location=files&path=fetched", valid=True):
    def step(browser):
        fields = {"url": url, "_csrf_token": token(browser, "upload") if valid else "wrong"}
        return browser.ask("POST", f"/bolt/async/upload-url?{query}", fields)

    return f"POST upload-url {url}", step


def embed(url, valid=True):
    def step(browser):
        fields = {"url": url, "_csrf_token": token(browser, "record") if valid else "wrong"}
        return browser.ask("POST", "/bolt/async/embed", fields)

    return f"POST embed {url}", step


def ask(path, name):
    """A list with the token of the extension."""
    def step(browser):
        sign = "&" if "?" in path else "?"
        return browser.ask("GET", f"/bolt/async/{path}{sign}_csrf_token={token(browser, name)}")

    return f"GET {path}", step


def uploads():
    png = picture()
    yield "image", "admin", [send("upload", ("Red Box.PNG", png)), get("/bolt/filemanager/files")]
    yield "image in a folder", "admin", [send("upload", ("box.png", png), query="location=files&path=new/deep")]
    yield "image twice", "admin", [send("upload", ("box.png", png)), send("upload", ("box.png", picture("PNG", (3, 4))))]
    for kind, extension in [("JPEG", "jpg"), ("JPEG", "jpeg"), ("GIF", "gif"), ("WEBP", "webp"), ("AVIF", "avif")]:
        yield f"image {extension}", "admin", [send("upload", (f"box.{extension}", picture(kind)))]
    yield "image with another name", "admin", [send("upload", ("box.jpg", png))]
    yield "text", "admin", [send("upload", ("Some Text (1).txt", b"text\n"))]
    yield "text as an image", "admin", [send("upload", ("text.png", b"text\n"))]
    yield "many dots", "admin", [send("upload", ("a.b.c--d_e.tar.txt", b"text\n"))]
    yield "letters", "admin", [send("upload", ("Ünï cödé & Straße.txt", b"text\n"))]
    yield "no name", "admin", [send("upload", (".txt", b"text\n"))]
    yield "a path as the name", "admin", [send("upload", ("../../up.txt", b"text\n"))]
    yield "no extension", "admin", [send("upload", ("text", b"text\n"))]
    yield "a program", "admin", [send("upload", ("shell.php", b"<?php\n"))]
    yield "a program as a text", "admin", [send("upload", ("shell.php.txt", b"<?php\n"))]
    yield "settings of Apache", "admin", [send("upload", (".htaccess", b"text\n"))]
    yield "empty", "admin", [send("upload", ("empty.txt", b""))]
    yield "empty program", "admin", [send("upload", ("empty.php", b""))]
    yield "too large", "admin", [send("upload", ("large.txt", b"x" * (8 * 1024 * 1024 + 1)))]
    yield "large", "admin", [send("upload", ("large.txt", b"x" * (7 * 1024 * 1024)))]
    yield "drawing", "admin", [send("upload", ("drawing.svg", SCRIPT))]
    yield "no drawing", "admin", [send("upload", ("drawing.svg", b"<svg><rect</svg>"))]
    yield "empty drawing", "admin", [send("upload", ("drawing.svg", b""))]
    yield "no file", "admin", [send("upload")]
    yield "two files", "admin", [send("upload", ("one.txt", b"1"), ("two.txt", b"2"), field="file[]")]
    yield "another field", "admin", [send("upload", ("one.txt", b"1"), field="other")]
    yield "wrong token", "admin", [send("upload", ("one.txt", b"1"), valid=False)]
    yield "outside", "admin", [send("upload", ("one.txt", b"1"), query="location=files&path=../theme")]
    yield "outside and back", "admin", [send("upload", ("one.txt", b"1"), query="location=files&path=../files/a")]
    yield "a theme", "admin", [send("upload", ("one.txt", b"1"), query="location=themes&path=skeleton")]
    yield "settings", "admin", [send("upload", ("one.txt", b"1"), query="location=config")]
    yield "no location", "admin", [send("upload", ("one.txt", b"1"), query="")]
    yield "unknown location", "admin", [send("upload", ("one.txt", b"1"), query="location=other")]
    yield "editor", "john_editor", [send("upload", ("one.png", png))]
    yield "editor in a theme", "john_editor", [send("upload", ("one.png", png), query="location=themes")]


def addresses():
    for url in [
        "", "no address", "ftp://example.com/a.png", "file:///etc/passwd", "http://127.0.0.1/a.png", "http://localhost:8000/a.png",
        "http://10.1.2.3/a.png", "http://192.168.1.1/a.png", "http://169.254.169.254/latest", "http://[::1]/a.png",
        "http://[::ffff:127.0.0.1]/a.png", "http://0.0.0.0/a.png", "http://2130706433/a.png", "http://nothing.invalid/a.png",
        "http://user:secret@127.0.0.1/a.png", "//example.com/a.png", "http:///a.png",
    ]:
        yield f"refused address {url}", "admin", [fetch(url)]
    yield "address: wrong token", "admin", [fetch("http://127.0.0.1/", valid=False)]
    if not ADDRESS:
        return
    own = f"http://{ADDRESS}:{PORT}"
    for path in ["box.png", "Some%20Box.png?size=3", "text.txt", "none.png", "moved.png", "inside.png", "empty.txt", "box"]:
        yield f"address: {path}", "admin", [fetch(f"{own}/{path}")]
    yield "address: a file that is too large", "admin", [fetch(f"{own}/large.txt")]
    yield "address: outside", "admin", [fetch(f"{own}/box.png", query="location=files&path=../..")]
    yield "address: nobody", "admin", [fetch(f"http://{ADDRESS}:1/box.png")]


def editors():
    png = picture()
    for path in ["article_images", "article_files", "redactor_images", "redactor_files"]:
        name = path.partition("_")[0]
        for query in ["", "?location=files", "?location=themes", "?type=images"]:
            yield f"list {path}{query}", "admin", [ask(path + query, name)]
        yield f"list {path} with a wrong token", "admin", [get(f"/bolt/async/{path}?_csrf_token=wrong")]
        yield f"list {path} as an editor", "john_editor", [ask(path, name)]
    for name, path in [("article", "bolt_article_image_upload"), ("article", "bolt_article_file_upload"), ("redactor", "redactor_upload")]:
        for file in [("Red Box.png", png), ("text.txt", b"text\n"), ("shell.php", b"<?php\n"), ("empty.txt", b"")]:
            yield f"{path} {file[0]}", "admin", [send(path, file, name=name)]
            yield f"{path} {file[0]} in a list", "admin", [send(path, file, name=name, field="file[]")]
        yield f"{path} in a folder", "admin", [send(path, ("a.png", png), name=name, query="location=files&path=a/b")]
        yield f"{path} with a wrong token", "admin", [send(path, ("a.png", png), name=name, valid=False)]
    yield "article: no file", "admin", [send("bolt_article_image_upload", name="article")]
    yield "article: outside", "admin", [send("bolt_article_image_upload", ("a.png", png), name="article", query="location=files&path=../theme")]
    yield "article: themes as an editor", "john_editor", [send("bolt_article_image_upload", ("a.png", png), name="article", query="location=themes")]


def choices():
    for values in ["entries/{title}", "pages/{id} {title}", "pages/{heading}", "(pages,entries)/{title}", "nothing/{title}", ""]:
        for others in [{"order": ""}, {"order": "title", "limit": "3"}, {"order": "-id", "limit": "4"}, {"order": "-title", "limit": "1000"}]:
            query = urllib.parse.urlencode({"values": values, "name": "select", **others})
            yield f"options {query}", "admin", [get(f"/bolt/async/select-options?{query}")]
    for query in INCOMPLETE:
        yield f"options that are not complete {query}", "admin", [get(f"/bolt/async/select-options?values=entries/%7Btitle%7D{query}")]
    yield "options as an editor", "john_editor", [get("/bolt/async/select-options?values=entries/%7Btitle%7D&limit=2&order=id&name=select")]


def embeds():
    yield "embed: wrong token", "admin", [embed("http://127.0.0.1/", valid=False)]
    for url in ["", "no address", "ftp://example.com/", "http://127.0.0.1/", "http://[::1]/", "http://nothing.invalid/"]:
        yield f"embed: refused address {url}", "admin", [embed(url)]
    if not ADDRESS:
        return
    own = f"http://{ADDRESS}:{PORT}"
    for page in ["video", "plain", "steps", "inside", "loop", "none", "large", "private", "tube", "tube-title", "moved.html"]:
        yield f"embed: {page}", "admin", [embed(f"{own}/{page}")]
    yield "embed: user", "admin", [embed(f"http://a:b@{ADDRESS}:{PORT}/video")]
    yield "embed: nobody", "admin", [embed(f"http://{ADDRESS}:1/")]
    yield "embed: editor", "john_editor", [embed(f"{own}/video")]


def link(address):
    return f'<html><head><link rel="alternate" type="application/json+oembed" href="{address}"></head></html>'.encode()


PAGES = {
    "/video": link("/data.json"),
    "/data.json": b'{"title": "A \\u00e9", "provider_name": "Other", "html": "<iframe src=\\"a\\"></iframe>"}',
    "/plain": b"<html><body>Text</body></html>",
    "/steps": b'<meta http-equiv="refresh" content="0;url=/video">',
    "/loop": b'<meta http-equiv="refresh" content="0;url=/loop">',
    "/private": link("http://127.0.0.1:2529/data.json"),
    "/large": b"<p>text</p>" * 100_000 + link("/data.json"),
    "/tube": link("/tube.json"),
    "/tube.json": b'{"title": "A title", "provider_name": "YouTube", "html": "<iframe src=\\"a\\"></iframe>"}',
    "/tube-title": link("/tube-title.json"),
    "/tube-title.json": b'{"title": "A title", "provider_name": "YouTube", "html": "<iframe title=\\"b\\"></iframe>"}',
}
MOVED = {"/moved.png": "/box.png", "/moved.html": "/video", "/inside.png": "http://127.0.0.1:2529/box.png", "/inside": "http://127.0.0.1:2529/video"}


class Site(http.server.BaseHTTPRequestHandler):
    """Another site, with files."""

    def do_GET(self):
        path = urllib.parse.unquote(self.path.partition("?")[0])
        if path in MOVED:
            self.send_response(302)
            self.send_header("Location", MOVED[path])
            self.end_headers()
            return
        body = {
            "/box.png": picture(), "/Some Box.png": picture(), "/box": picture(), "/text.txt": b"text\n",
            "/empty.txt": b"", "/large.txt": b"x" * (9 * 1024 * 1024),
            **PAGES,
        }.get(path)
        self.send_response(404 if body is None else 200)
        self.send_header("Content-Length", str(len(body or b"")))
        self.end_headers()
        try:
            self.wfile.write(body or b"")
        except ConnectionError:
            pass

    def log_message(self, *_):
        pass


def main():
    server = http.server.ThreadingHTTPServer(("0.0.0.0", PORT), Site)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    cases = [*uploads(), *addresses(), *editors(), *choices(), *embeds()]
    return run(cases, KNOWN, servers=Sites)


if __name__ == "__main__":
    sys.exit(main())
