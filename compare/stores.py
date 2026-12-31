"""Reads the databases of both sites: a file of SQLite, or an address such as
`mysql://root:root@127.0.0.1:3306/php`. The packages `pymysql` and `psycopg` are
necessary for the other databases."""

import contextlib
import datetime
import decimal
import json
import os
import sqlite3
import urllib.parse

ADDRESSES = [os.environ.get(f"BOLT_{name}_DB", "") for name in ("PHP", "RUST")]


def connect(address):
    if "://" not in address:
        return sqlite3.connect(address, timeout=20)
    parts = urllib.parse.urlsplit(address)
    where = {"host": parts.hostname, "port": parts.port, "user": parts.username, "password": parts.password}
    if parts.scheme == "mysql":
        import pymysql

        return pymysql.connect(**where, database=parts.path[1:] or None, charset="utf8mb4", autocommit=True)
    import psycopg

    return psycopg.connect(**where, dbname=parts.path[1:], autocommit=True)


def run(connection, address, sql, values=()):
    cursor = connection.cursor()
    if "://" in address:
        sql = sql.replace("?", "%s")
    cursor.execute(sql, values) if values else cursor.execute(sql)
    return [tuple(map(plain, row)) for row in cursor.fetchall()] if cursor.description else []


def query(address, sql, values=()):
    """The rows of a query, whose values are `?` in all databases."""
    with contextlib.closing(connect(address)) as connection:
        found = run(connection, address, sql, values)
        connection.commit()
        return found


def plain(cell):
    """The cell as SQLite has it."""
    if isinstance(cell, datetime.datetime):
        return cell.isoformat(" ")
    if isinstance(cell, (dict, list)):
        return json.dumps(cell, ensure_ascii=False)
    return str(cell) if isinstance(cell, decimal.Decimal) else cell


def names(address):
    schema = "public" if address.startswith("postgres") else address.rsplit("/", 1)[-1]
    sql = f"SELECT table_name FROM information_schema.tables WHERE table_schema = '{schema}' ORDER BY 1"
    return [row[0] for row in query(address, sql)]


def tables(address):
    """The rows of all tables, and their columns and indexes."""
    found = {name: query(address, f"SELECT * FROM {name} ORDER BY 1, 2") for name in names(address)}
    if address.startswith("postgres"):
        found["columns"] = query(address, "SELECT table_name, column_name, data_type, character_maximum_length, is_nullable, column_default, is_identity FROM information_schema.columns WHERE table_schema = 'public' ORDER BY 1, ordinal_position")
        found["indexes"] = query(address, "SELECT indexname, indexdef FROM pg_indexes WHERE schemaname = 'public' ORDER BY 1")
        found["keys"] = query(address, "SELECT conname, pg_get_constraintdef(oid) FROM pg_constraint WHERE connamespace = 'public'::regnamespace AND contype <> 'n' ORDER BY 1")
    else:
        for name in names(address):
            created = query(address, f"SHOW CREATE TABLE {name}")[0][1]
            found[f"table {name}"] = [(row,) for row in created.splitlines() if not row.startswith(")")]
    return found


def save(address):
    """A copy of the rows."""
    if "://" not in address:
        copy = sqlite3.connect(":memory:")
        with sqlite3.connect(address) as database:
            database.backup(copy)
        return copy
    return {name: query(address, f"SELECT * FROM {name}") for name in names(address)}


def restore(address, saved):
    """Puts back the rows of `save()`; the next numbers follow the rows."""
    if "://" not in address:
        with sqlite3.connect(address, timeout=20) as database:
            saved.backup(database)
        return
    postgres = address.startswith("postgres")
    with contextlib.closing(connect(address)) as connection:
        off = "SET session_replication_role = replica" if postgres else "SET FOREIGN_KEY_CHECKS = 0"
        run(connection, address, off)
        for name, rows in saved.items():
            if run(connection, address, f"SELECT * FROM {name}") == rows:
                continue
            run(connection, address, f"DELETE FROM {name}")
            if rows:
                cells = ", ".join(["%s"] * len(rows[0]))
                connection.cursor().executemany(f"INSERT INTO {name} VALUES ({cells})", rows)
        for name, column in run(connection, address, (
            "SELECT table_name, column_name FROM information_schema.columns WHERE "
            + ("table_schema = 'public' AND is_identity = 'YES'" if postgres
               else "table_schema = DATABASE() AND extra = 'auto_increment'")
        )):
            following = run(connection, address, f"SELECT coalesce(max({column}), 0) + 1 FROM {name}")[0][0]
            if postgres:
                sql = f"SELECT setval(pg_get_serial_sequence('{name}', '{column}'), {following}, false)"
            else:
                sql = f"ALTER TABLE {name} AUTO_INCREMENT = {following}"
            run(connection, address, sql)


def clear(address):
    if address.startswith("postgres"):
        query(address, "DROP SCHEMA public CASCADE")
        query(address, "CREATE SCHEMA public")
        return
    name = address.rsplit("/", 1)[-1]
    server = address.rsplit("/", 1)[0] + "/"
    query(server, f"DROP DATABASE IF EXISTS {name}")
    query(server, f"CREATE DATABASE {name}")
