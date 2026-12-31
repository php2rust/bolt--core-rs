#!/usr/bin/env python3
"""Compares the file manager and the media library of the port with those of
Bolt.

    python3 compare/files.py [--show N] [--only TEXT]

The site is that of `editor.py`. `servers.py` says what the program compares.
BOLT_PHP_FOLDER and BOLT_RUST_FOLDER are the project folders of the two
servers, two copies of the same files. The program also compares these files
after each case, and it puts them back. PHP must run in the folder `public`, as
it does behind a web server.
"""

import hashlib
import os
import pathlib
import re
import shutil
import sys
import tempfile

from servers import CHANGING, TIMED, Servers, difference, get, run
from signed_in import USERS

FOLDERS = [pathlib.Path(os.environ[f"BOLT_{name}_FOLDER"]) for name in ("PHP", "RUST")]
# The folders that a user can change.
PARTS = ["public/files", "public/theme", "config"]
# Cases where the port does not do what Bolt does.
KNOWN = {
    "delete a file: no path": "Bolt deletes all files of the location",
    "delete a folder: the location": "Bolt deletes all files of the location",
}
CHANGING.append((re.compile(r"\d{4}-\d\d-\d\d \d\d:\d\d:\d\d"), "TIME"))
CHANGING.append((re.compile("|".join(str(folder) + "(?=/)" for folder in FOLDERS)), "FOLDER"))
FILE = "/stock/photo-1.jpg"


def files(folder):
    """The files and folders below a project folder, with their contents."""
    found = {}
    for part in PARTS:
        for path in (folder / part).rglob("*"):
            name = str(path.relative_to(folder))
            found[name] = "folder" if path.is_dir() else hashlib.md5(path.read_bytes()).hexdigest()
    return found


class Sites(Servers):
    """The two servers, with the state of their files at the start."""

    def __init__(self, tokens=()):
        self.kept = tempfile.TemporaryDirectory()
        self.changed = False
        for part in PARTS:
            shutil.copytree(FOLDERS[0] / part, pathlib.Path(self.kept.name) / part)
        self.before = files(FOLDERS[0])
        super().__init__(tokens)

    def reset(self):
        super().reset()
        for folder in FOLDERS:
            if files(folder) == self.before:
                continue
            for part in PARTS:
                shutil.rmtree(folder / part, ignore_errors=True)
                shutil.copytree(pathlib.Path(self.kept.name) / part, folder / part)

    def compare(self, user, steps):
        found, changed = super().compare(user, steps)
        after = [
            sorted(TIMED.sub("TIME_", str(change)) for change in self.before.items() ^ files(folder).items())
            for folder in FOLDERS
        ]
        return found + difference("files", *after), changed + len(after[0])


def token(browser, name, page="/bolt/filemanager/files"):
    """The token of a link or a form of a page."""
    browser.ask("GET", page)
    patterns = {
        "file": r"/bolt/file-delete/[^\"]*_csrf_token=([\w.-]+)",
        "copy": r"/bolt/file-duplicate/[^\"]*_csrf_token=([\w.-]+)",
        "folder": r"/bolt/filemanager-actions/delete/[^\"]*_csrf_token=([\w.-]+)",
        "create": r"(?s)id=\"create-folder\".*?name=\"_csrf_token\" value=\"([^\"]+)",
        "edit": r"(?s)name=\"location\".*?name=\"_csrf_token\" value=\"([^\"]+)",
        "media": r"(?s)id=\"editcontent\".*?name=\"_csrf_token\" value=\"([^\"]+)",
    }
    found = re.search(patterns[name], browser.body)
    return found.group(1) if found else "none"


def follow(path, name, wrong=False):
    """A link of the file manager with its token."""

    def step(browser):
        own = "wrong" if wrong else token(browser, name)
        return browser.ask("GET", f"/bolt/{path}&_csrf_token={own}")

    return f"GET {path}", step


def create(name, path="/", location="files", wrong=False):
    def step(browser):
        own = "wrong" if wrong else token(browser, "create")
        fields = {"path": path, "location": location, "folderName": name, "_csrf_token": own}
        return browser.ask("POST", "/bolt/filemanager-actions/create", fields)

    return f"create {name}", step


def write(location, file, contents, wrong=False):
    """Sends the form with the text of a file."""

    def step(browser):
        page = f"/bolt/file-edit/{location}?file=/stock/photo-1.jpg"
        own = "wrong" if wrong else token(browser, "edit", page)
        fields = {"location": location, "file": file, "editfile": contents, "_csrf_token": own}
        return browser.ask("POST", f"/bolt/file-edit/{location}", fields)

    return f"write {file}", step


def describe(number, fields):
    """Sends the form of a file in the media library, the last one for 0."""

    def step(browser):
        page = f"/bolt/media/edit/{number or 1}"
        own = token(browser, "media", page)
        return browser.ask("POST", f"/bolt/media/edit/{number or 1}", {**fields, "_csrf_token": own})

    return f"POST media {number}", step


def pages():
    manager = "/bolt/filemanager"
    for path in [
        f"{manager}/files", f"{manager}/files?path=/", f"{manager}/files?path=stock",
        f"{manager}/files?path=/stock/", f"{manager}/files?path=/stock/&view=cards",
        f"{manager}/files?view=cards", f"{manager}/files?view=other",
        f"{manager}/files?filemanager_view=cards", f"{manager}/files?page=2",
        f"{manager}/files?page=0", f"{manager}/files?page=x", f"{manager}/files?path=/nothing",
        f"{manager}/files?path=/../../config", f"{manager}/files?path=/stock/../",
        f"{manager}/files?path=%3Cb%3Estock%3C/b%3E", f"{manager}/files?path=/kittens.jpg",
        f"{manager}/config", f"{manager}/config?path=/bolt", f"{manager}/config?path=/packages",
        f"{manager}/themes", f"{manager}/themes?path=/base-2021",
        f"{manager}/themes?path=/base-2021/partials", f"{manager}/themes?path=/skeleton&view=cards",
        f"{manager}/other", f"{manager}/",
        "/bolt/file-edit/config?file=/bolt/menu.yaml", "/bolt/file-edit/config?file=bolt/config.yaml",
        "/bolt/file-edit/config?file=/nothing.yaml", "/bolt/file-edit/config",
        "/bolt/file-edit/config?file=/../.env", "/bolt/file-edit/config?file=/bolt",
        "/bolt/file-edit/themes?file=/base-2021/index.twig",
        "/bolt/file-edit/themes?file=base-2021/theme.yaml",
        "/bolt/file-edit/files?file=/stock/photo-1.jpg", "/bolt/file-edit/other?file=/a",
        "/bolt/media/edit/1", "/bolt/media/edit/99", "/bolt/media/edit/x",
    ]:
        yield path.removeprefix("/bolt/"), "admin", [get(path)]
    for path in [
        "", "?location=files", "?location=files/stock", "?location=files/stock/", "?type=images",
        "?location=files&type=images", "?location=config", "?location=themes",
        "?location=themes/base-2021", "?location=nothing", "?location=files/nothing",
        "?location=files/../../config", "?location=../config", "?location=", "?location[]=files",
        "?location=files&type=other",
    ]:
        yield f"list_files {path}", "admin", [get(f"/bolt/async/list_files{path}")]


def permissions():
    for name in USERS:
        yield f"{name} sees files", name, [
            get(f"/bolt/{path}")
            for path in [
                "filemanager/files", "filemanager/config", "filemanager/themes",
                "file-edit/files?file=/stock/photo-1.jpg", "file-edit/config?file=/bolt/menu.yaml",
                "media/edit/1", "media/new?file=/kittens.jpg", "async/list_files",
                "async/list_files?location=config", "async/list_files?location=themes",
            ]
        ]
        yield f"{name} changes files", name, [
            follow(f"file-delete/?location=files&path={FILE}", "file"),
            follow(f"file-duplicate/?location=files&path={FILE}", "copy"),
            follow("filemanager-actions/delete/?location=files&path=/stock", "folder"),
            create("new"),
            create("new", location="config"),
            write("files", "/a.txt", "text"),
            write("config", "/bolt/a.txt", "text"),
        ]


def changes():
    see = get("/bolt/filemanager/files")
    for name, path, location in [
        ("file in a folder", FILE, "files"), ("file", "/kittens.jpg", "files"),
        ("without a slash", "kittens.jpg", "files"), ("missing", "/nothing.jpg", "files"),
        ("outside", "/../index.php", "files"), ("a folder", "/stock", "files"),
        ("config", "/bolt/menu.yaml", "config"), ("theme", "/base-2021/index.twig", "themes"),
        ("other location", FILE, "other"), ("no location", FILE, ""), ("no path", "", "files"),
    ]:
        query = f"?location={location}&path={path}"
        yield f"delete a file: {name}", "admin", [follow(f"file-delete/{query}", "file"), see]
        if name != "no path":
            yield f"duplicate a file: {name}", "admin", [
                follow(f"file-duplicate/{query}", "copy"), see,
                follow(f"file-duplicate/{query}", "copy"),
                get("/bolt/filemanager/files?path=/stock"),
            ]
    for name, path, location in [
        ("stock", "/stock", "files"), ("missing", "/nothing", "files"),
        ("outside", "/../theme", "files"), ("in config", "/routes", "config"),
        ("in themes", "/base-2021/partials/", "themes"), ("no path", "", "files"),
        ("other location", "/stock", "other"), ("the location", "/", "files"),
        ("a file", "/kittens.jpg", "files"),
    ]:
        query = f"filemanager-actions/delete/?location={location}&path={path}"
        yield f"delete a folder: {name}", "admin", [follow(query, "folder"), see]
    for name, path, location in [
        ("new", "/", "files"), ("new", "/stock/", "files"), ("a/b/c", "/", "files"),
        ("stock", "/", "files"), ("", "/", "files"), ("../../other", "/", "files"),
        ("..", "/stock/", "files"), ("<b>x</b> é ü", "/", "files"), ("new", "/bolt/", "config"),
        ("new", "/", "themes"), ("new", "/", "other"), (" x ", "/", "files"),
    ]:
        yield f"create a folder: {name!r} in {location}{path}", "admin", [
            create(name, path, location), see,
        ]
    yield "wrong tokens", "admin", [
        follow(f"file-delete/?location=files&path={FILE}", "file", wrong=True),
        follow(f"file-duplicate/?location=files&path={FILE}", "copy", wrong=True),
        follow("filemanager-actions/delete/?location=files&path=/stock", "folder", wrong=True),
        create("new", wrong=True),
        write("files", "/a.txt", "text", wrong=True),
    ]


def texts():
    for name, location, file, contents in [
        ("theme", "themes", "/base-2021/index.twig", "{{ 'x' }}\r\n<b>é</b>\n"),
        ("new file", "files", "/new.txt", "text"), ("no text", "files", "/new.txt", ""),
        ("YAML", "config", "/bolt/menu.yaml", "main:\n  - label: Home\n    link: /\n"),
        ("YAML with tags", "config", "/bolt/a.yaml", "a: !x [1, 2]\nb: !php/const X\n"),
        ("wrong YAML", "config", "/bolt/menu.yaml", "main:\n  - label: [Home\n    link: /\n"),
        ("wrong YAML 2", "config", "/bolt/menu.yml", "a: b\n\tc: d"),
        ("wrong YAML 3", "config", "/bolt/menu.yml", "a: 'b\nc: <b>d</b>"),
        ("PHP", "themes", "/base-2021/a.php", "<?php echo 1;"),
        ("no extension", "themes", "/base-2021/README", "x"),
        ("capitals", "files", "/new.TXT", "x"), ("outside", "files", "/../new.txt", "x"),
        ("outside below", "files", "/../files2/new.txt", "x"),
        ("a folder that is missing", "files", "/nothing/new.txt", "x"),
        ("a folder", "files", "/stock", "x"), ("no name", "files", "", "x"),
        ("other location", "other", "/new.txt", "x"),
    ]:
        yield f"write: {name}", "admin", [
            write(location, file, contents), get(f"/bolt/file-edit/{location}?file={file}"),
        ]


def media():
    yield "new media", "admin", [
        get("/bolt/media/new?location=files&file=/kittens.jpg"), get("/bolt/media/edit/1"),
        get("/bolt/filemanager/files"), get("/bolt/filemanager/files?view=cards"),
        get("/bolt/media/new?location=files&file=/kittens.jpg"),
        get("/bolt/media/new?file=/stock/photo-5.png"), get("/bolt/media/edit/2"),
        get("/bolt/filemanager/files?path=/stock"),
    ]
    for query in [
        "", "?file=", "?file=kittens.jpg", "?file=stock/photo-2.jpg", "?file=/nothing.jpg",
        "?file=/stock", "?file=/../index.php", "?location=themes&file=/base-2021/screenshot.jpg",
        "?location=themes&file=/base-2021/index.twig", "?location=config&file=/bolt/menu.yaml",
        "?location=other&file=/kittens.jpg", "?file=/../../public/files/kittens.jpg",
    ]:
        yield f"media/new{query}", "admin", [
            get(f"/bolt/media/new{query}"), get("/bolt/media/edit/1"),
        ]
    fields = {
        "title": "A <b>title</b>", "description": "Text é", "copyright": "me",
        "originalFilename": "a.jpg", "cropX": "12", "cropY": "x", "cropZoom": "1.75",
    }
    new = get("/bolt/media/new?file=/kittens.jpg")
    for name, sent in [
        ("all fields", fields), ("no fields", {}), ("empty fields", dict.fromkeys(fields, "")),
        ("numbers", {**fields, "cropX": "1.9", "cropY": "-3", "cropZoom": "2"}),
    ]:
        yield f"media: {name}", "admin", [new, describe(1, sent), get("/bolt/media/edit/1")]
    yield "media that is missing", "admin", [new, describe(9, fields)]


def cases():
    yield from pages()
    yield from permissions()
    yield from changes()
    yield from texts()
    yield from media()


if __name__ == "__main__":
    sys.exit(run(cases(), KNOWN, servers=Sites))
