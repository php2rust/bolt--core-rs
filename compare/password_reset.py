#!/usr/bin/env python3
"""Compares the pages with which a user gets another password, and the mails.

    python3 compare/password_reset.py [--show N] [--only TEXT]

The servers are those of `compare/editor.py`. The program is also the mail
server of both: start Bolt with `MAILER_DSN=smtp://HOST:2525` and the port with
`MAILER_DSN=smtp://HOST:2526`, where HOST is the address of this computer. No
mail goes further.
"""

import datetime
import email
import email.policy
import os
import queue
import re
import socketserver
import sys
import threading

import stores
from servers import DATABASES, Servers, get, run
from signed_in import HEADERS, PASSWORD, PHP, Browser, sign_in

HOST = os.environ.get("BOLT_MAIL_HOST", "0.0.0.0")
PORTS = [2525, 2526]
LINK = re.compile(r"(?<=/bolt/reset-password/reset/)\w{40}")
KNOWN = {}


class Session(socketserver.StreamRequestHandler):
    """One connection of a mail program."""

    def answer(self, line):
        self.wfile.write(line.encode() + b"\r\n")

    def handle(self):
        self.answer("220 test")
        said = []
        while line := self.rfile.readline().decode().rstrip("\r\n"):
            said.append(line)
            word = line.split()[0].upper()
            if word == "DATA":
                self.answer("354 go")
                lines = []
                while (part := self.rfile.readline()) not in (b".\r\n", b""):
                    lines.append(part.decode())
                self.server.mails.put((said, "".join(lines)))
            if word == "QUIT":
                self.answer("221 bye")
                return
            self.answer("250 ok")


class MailServer(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(self, port):
        super().__init__((HOST, port), Session)
        self.mails = queue.Queue()
        threading.Thread(target=self.serve_forever, daemon=True).start()


class Visitors(Servers):
    """New browsers for each case."""

    def __init__(self):
        super().__init__(())
        self.mails = {name: MailServer(port) for name, port in zip(self.names, PORTS)}

    def users(self, user):
        for server in self.mails.values():
            while not server.mails.empty():
                server.mails.get()
        return [Browser(name) for name in self.names]

    def mail(self, server):
        return self.mails[server].mails


def shown(text, status=0):
    return status, {name: [] for name in HEADERS}, text


def ask(address, **more):
    def step(browser):
        browser.ask("GET", "/bolt/reset-password")
        name = "reset_password_request_form"
        fields = {f"{name}[email]": address, f"{name}[_token]": browser.token(f"{name}[_token]")}
        fields |= {f"{name}[{key}]": value for key, value in more.items()}
        return browser.ask("POST", "/bolt/reset-password", fields)

    return f"ask for {address!r}", step


def plain(said, mail):
    """The text of a mail without what is different in each one."""
    boundary = re.search(r"boundary=\"?([\w'()+,./:=?-]+)", mail)
    if boundary:
        mail = mail.replace(boundary.group(1), "BOUNDARY")
    mail = re.sub(r"(?m)^Message-ID: .*", "Message-ID: *", mail)
    mail = re.sub(r"(?m)^Date: .*", "Date: *", mail)
    unfolded = mail.replace("=\r\n", "")
    for link in LINK.findall(unfolded):
        # The end of a line can be in the link.
        spread = r"(?:=\r\n)?".join(link)
        mail = re.sub(spread, lambda found: re.sub(r"\w", "x", found.group()), mail)
    return "\n".join(said) + "\n" + mail


def read_mail(browser):
    browser.link = "x"
    try:
        said, mail = servers.mail(browser.server).get(timeout=5)
    except queue.Empty:
        return shown("no mail")
    message = email.message_from_string(mail, policy=email.policy.default)
    body = message.get_body(("html",))
    browser.link = LINK.search(body.get_content()).group() if body else ""
    return shown(plain(said, mail))


def no_mail(browser):
    return shown(f"{servers.mail(browser.server).qsize()} mails")


def follow(browser):
    return browser.ask("GET", f"/bolt/reset-password/reset/{browser.link}")


def open_form(browser):
    status, headers, text = browser.ask("GET", "/bolt/reset-password/reset")
    return status, headers, text


def choose(first, second, **more):
    def step(browser):
        name = "change_password_form"
        fields = {
            f"{name}[plainPassword][first]": first,
            f"{name}[plainPassword][second]": second,
            f"{name}[_token]": browser.token(f"{name}[_token]"),
        }
        fields |= {f"{name}[{key}]": value for key, value in more.items()}
        return browser.ask("POST", "/bolt/reset-password/reset", fields)

    return f"choose {first[:9]!r}", step


def ago(column, minutes):
    """Moves a time of the request to some minutes before now."""
    time = datetime.datetime.now(datetime.UTC) - datetime.timedelta(minutes=minutes)
    return change(column, time.strftime("%Y-%m-%d %H:%M:%S"), f"{column} was {minutes} minutes ago")


def change(column, value, name):
    """Changes the request in the database of the server."""

    def step(browser):
        path = DATABASES[browser.server != PHP]
        stores.query(path, f"UPDATE bolt_reset_password_request SET {column} = ?", (value,))
        return shown("")

    return name, step


PAGE = get("/bolt/reset-password")
MAIL = "the mail", read_mail
NO_MAIL = "no mail", no_mail
FOLLOW = "follow the link", follow
FORM = "open the form", open_form
LOGIN = get("/bolt/login")
ADDRESS = "jane_admin@example.org"
START = [ask(ADDRESS), MAIL, FOLLOW, FORM]


def cases():
    pages = {
        "page": [PAGE],
        "page after no mail": [get("/bolt/reset-password/check-email"), PAGE],
        "no token": [get("/bolt/reset-password/reset")],
        "a token of nobody": [get("/bolt/reset-password/reset/" + "a" * 40), FORM, PAGE, PAGE],
        "a short token": [get("/bolt/reset-password/reset/abc"), FORM, PAGE],
        "a token with a slash": [get("/bolt/reset-password/reset/abc/def")],
        "no address": [ask("")],
        "a wrong address": [ask("nobody"), NO_MAIL],
        "an unknown address": [ask("nobody@example.org"), PAGE, NO_MAIL],
        "a wrong form token": [ask(ADDRESS, _token="x"), NO_MAIL],
        "an extra field": [ask(ADDRESS, more="x"), NO_MAIL],
        "in Dutch": [get("/bolt/reset-password?_locale=nl")],
        "a known address": [ask(ADDRESS), MAIL, PAGE],
        "an address in other case": [ask(ADDRESS.upper()), NO_MAIL],
        "a disabled user": [ask("steve@example.org"), PAGE],
        "two times": [ask(ADDRESS), MAIL, ask(ADDRESS), PAGE, NO_MAIL],
        "two times, one hour later": [
            ask(ADDRESS),
            MAIL,
            ago("requested_at", 61),
            ask(ADDRESS),
            MAIL,
            FOLLOW,
            FORM,
        ],
        "a week later": [
            ask(ADDRESS),
            MAIL,
            ago("expires_at", 8 * 24 * 60),
            FOLLOW,
            FORM,
            PAGE,
        ],
        "an old link": [
            ask(ADDRESS),
            MAIL,
            ago("expires_at", 1),
            FOLLOW,
            FORM,
            PAGE,
        ],
        "a changed request": [
            ask(ADDRESS),
            MAIL,
            change("user_id", 1, "the request of another user"),
            FOLLOW,
            FORM,
            PAGE,
        ],
        "another password": [
            *START,
            choose("another%2", "another%2"),
            LOGIN,
            LOGIN,
            sign_in("jane_chief", PASSWORD),
            sign_in("jane_chief", "another%2"),
            get("/bolt/"),
        ],
        "the link again": [*START, choose("another%2", "another%2"), FOLLOW, FORM, PAGE],
        "two passwords": [*START, choose("another%2", "another%3"), FORM],
        "no password": [*START, choose("", "")],
        "a short password": [*START, choose("abc", "abc")],
        "a long password": [*START, choose("a" * 4097, "a" * 4097)],
        "a password with a wrong form token": [*START, choose("another%2", "another%2", _token="x")],
    }
    for name, steps in pages.items():
        yield name, None, steps


if __name__ == "__main__":
    servers = Visitors()
    sys.exit(run(cases(), KNOWN, servers=lambda _: servers))
