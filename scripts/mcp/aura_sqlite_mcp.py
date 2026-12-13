#!/usr/bin/env python3
"""Aura SQLite MCP server (stdio JSON-RPC 2.0).

Uses Python's built-in `sqlite3` module (fast ~30ms startup, immune to upstream
`mcp-server-sqlite` SDK breakages on Python 3.14+). Supports `--db-path <file>`
defaulting to `~/.aura/aura.db`, plus optional per-call `db_path` overrides.
"""
import argparse
import json
import os
import sqlite3
import sys

HOME = os.path.expanduser("~")
if not os.path.exists(HOME):
    HOME = "/home/dusan"
DEFAULT_DB = os.path.join(HOME, ".aura", "aura.db")


def _resolve_db(cli_db, arg_db=None):
    target = os.path.expanduser((arg_db or cli_db or DEFAULT_DB).strip())
    parent = os.path.dirname(os.path.abspath(target))
    if parent:
        os.makedirs(parent, exist_ok=True)
    return target


def _connect(db_path):
    conn = sqlite3.connect(db_path, timeout=15.0)
    conn.row_factory = sqlite3.Row
    return conn


def _ensure_insights_table(conn):
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS mcp_insights (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            insight TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        )
        """
    )
    conn.commit()


TOOLS = [
    {
        "name": "list_tables",
        "description": "List all tables and views in the SQLite database.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "db_path": {"type": "string", "description": "Optional path to a specific .db/.sqlite file."},
            },
        },
    },
    {
        "name": "describe_table",
        "description": "Return column names, types, nullability, defaults, and primary-key flags for a table.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "table_name": {"type": "string", "description": "Name of the table to inspect."},
                "db_path": {"type": "string", "description": "Optional path to a specific .db/.sqlite file."},
            },
            "required": ["table_name"],
        },
    },
    {
        "name": "read_query",
        "description": "Execute a SELECT / PRAGMA / WITH read query on the SQLite database and return rows as JSON.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "SELECT SQL query to execute."},
                "db_path": {"type": "string", "description": "Optional path to a specific .db/.sqlite file."},
            },
            "required": ["query"],
        },
    },
    {
        "name": "write_query",
        "description": "Execute an INSERT, UPDATE, or DELETE statement on the SQLite database.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "INSERT, UPDATE, or DELETE SQL statement."},
                "db_path": {"type": "string", "description": "Optional path to a specific .db/.sqlite file."},
            },
            "required": ["query"],
        },
    },
    {
        "name": "create_table",
        "description": "Execute a CREATE TABLE (or CREATE INDEX) DDL statement on the SQLite database.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "CREATE TABLE SQL statement."},
                "db_path": {"type": "string", "description": "Optional path to a specific .db/.sqlite file."},
            },
            "required": ["query"],
        },
    },
    {
        "name": "append_insight",
        "description": "Save a business or data-analysis insight note into the database's mcp_insights table.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "insight": {"type": "string", "description": "Insight text to persist."},
                "db_path": {"type": "string", "description": "Optional path to a specific .db/.sqlite file."},
            },
            "required": ["insight"],
        },
    },
]


def _handle_call(cli_db, name, args):
    db_path = _resolve_db(cli_db, args.get("db_path"))
    conn = _connect(db_path)
    try:
        if name == "list_tables":
            cur = conn.execute(
                "SELECT name, type FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' ORDER BY name"
            )
            rows = [dict(r) for r in cur.fetchall()]
            return json.dumps({"db_path": db_path, "tables": rows}, indent=2)

        if name == "describe_table":
            tname = args["table_name"].replace('"', '""')
            cur = conn.execute(f'PRAGMA table_info("{tname}")')
            cols = [dict(r) for r in cur.fetchall()]
            return json.dumps({"db_path": db_path, "table": args["table_name"], "columns": cols}, indent=2)

        if name == "read_query":
            q = args["query"].strip()
            head = q.split(None, 1)[0].upper() if q else ""
            if head not in ("SELECT", "WITH", "PRAGMA", "EXPLAIN"):
                raise ValueError("read_query only accepts SELECT, WITH, PRAGMA, or EXPLAIN statements")
            cur = conn.execute(q)
            rows = [dict(r) for r in cur.fetchmany(500)]
            return json.dumps({"db_path": db_path, "row_count": len(rows), "rows": rows}, indent=2, default=str)

        if name == "write_query":
            q = args["query"].strip()
            cur = conn.execute(q)
            conn.commit()
            return json.dumps({"db_path": db_path, "affected_rows": cur.rowcount, "lastrowid": cur.lastrowid}, indent=2)

        if name == "create_table":
            q = args["query"].strip()
            head = q.split(None, 1)[0].upper() if q else ""
            if head not in ("CREATE", "ALTER", "DROP"):
                raise ValueError("create_table expects a CREATE / ALTER / DROP DDL statement")
            conn.execute(q)
            conn.commit()
            return json.dumps({"db_path": db_path, "status": "ok"}, indent=2)

        if name == "append_insight":
            _ensure_insights_table(conn)
            cur = conn.execute("INSERT INTO mcp_insights (insight) VALUES (?)", (args["insight"],))
            conn.commit()
            return json.dumps({"db_path": db_path, "status": "saved", "id": cur.lastrowid}, indent=2)

        raise ValueError(f"Unknown tool: {name}")
    finally:
        conn.close()


def main():
    parser = argparse.ArgumentParser(add_help=False)
    parser.add_argument("--db-path", default=DEFAULT_DB)
    ns, _ = parser.parse_known_args()

    for raw in sys.stdin:
        line = raw.strip()
        if not line:
            continue
        try:
            msg = json.loads(line)
        except Exception:
            continue
        req_id = msg.get("id")
        method = msg.get("method", "")
        if req_id is None:
            continue
        try:
            if method == "initialize":
                result = {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "aura-sqlite-mcp", "version": "1.0.0"},
                }
            elif method == "ping":
                result = {}
            elif method == "tools/list":
                result = {"tools": TOOLS}
            elif method == "tools/call":
                params = msg.get("params") or {}
                out = _handle_call(ns.db_path, params.get("name", ""), params.get("arguments") or {})
                result = {"content": [{"type": "text", "text": out}], "isError": False}
            else:
                result = {}
            resp = {"jsonrpc": "2.0", "id": req_id, "result": result}
        except Exception as e:
            resp = {
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {"content": [{"type": "text", "text": f"[sqlite error] {e}"}], "isError": True},
            }
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
