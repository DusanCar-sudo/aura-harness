#!/usr/bin/env python3
"""Aura Google Calendar MCP server (stdio JSON-RPC 2.0).

Uses ~/.aura/google_calendar_token.json (auto-refreshing OAuth2 access tokens)
and falls back cleanly to ~/.aura/google_token.json and ~/.aura/calendar.json.
"""
import datetime
import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request

HOME = os.path.expanduser("~")
if not os.path.exists(os.path.join(HOME, ".aura")):
    HOME = "/home/dusan"
TOKEN_PATHS = [
    os.path.join(HOME, ".aura", "google_calendar_token.json"),
    os.path.join(HOME, ".aura", "google_token.json"),
]
LOCAL_CAL = os.path.join(HOME, ".aura", "calendar.json")
API_BASE = "https://www.googleapis.com/calendar/v3"


def _load_token_file():
    for p in TOKEN_PATHS:
        if os.path.exists(p):
            with open(p, "r", encoding="utf-8") as f:
                return p, json.load(f)
    raise RuntimeError("No Google Calendar token file found in ~/.aura/")


def _refresh_token(path, data):
    uri = data.get("token_uri") or "https://oauth2.googleapis.com/token"
    form = urllib.parse.urlencode({
        "client_id": data["client_id"],
        "client_secret": data["client_secret"],
        "refresh_token": data["refresh_token"],
        "grant_type": "refresh_token",
    }).encode("utf-8")
    req = urllib.request.Request(uri, data=form, headers={"Content-Type": "application/x-www-form-urlencoded"})
    with urllib.request.urlopen(req, timeout=15) as resp:
        fresh = json.loads(resp.read().decode("utf-8"))
    data["token"] = fresh["access_token"]
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=2)
    os.chmod(tmp, 0o600)
    os.replace(tmp, path)
    return data["token"]


def _gcal_request(method, path, query=None, body=None):
    tok_path, tok_data = _load_token_file()
    token = tok_data.get("token") or _refresh_token(tok_path, tok_data)
    url = API_BASE + path
    if query:
        url += "?" + urllib.parse.urlencode(query)

    for attempt in range(2):
        payload = json.dumps(body).encode("utf-8") if body is not None else None
        headers = {"Authorization": f"Bearer {token}", "Accept": "application/json"}
        if payload is not None:
            headers["Content-Type"] = "application/json"
        req = urllib.request.Request(url, data=payload, headers=headers, method=method)
        try:
            with urllib.request.urlopen(req, timeout=20) as resp:
                raw = resp.read().decode("utf-8")
                return json.loads(raw) if raw.strip() else {"status": "ok"}
        except urllib.error.HTTPError as e:
            if e.code == 401 and attempt == 0 and tok_data.get("refresh_token"):
                token = _refresh_token(tok_path, tok_data)
                continue
            detail = e.read().decode("utf-8", errors="replace")[:400]
            raise RuntimeError(f"Google Calendar HTTP {e.code}: {detail}")


TOOLS = [
    {
        "name": "calendar_list_calendars",
        "description": "List available Google Calendars on the signed-in account.",
        "inputSchema": {"type": "object", "properties": {}},
    },
    {
        "name": "calendar_list_events",
        "description": "List upcoming or filtered events from Google Calendar.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "calendar_id": {"type": "string", "description": "Calendar ID (default 'primary')."},
                "time_min": {"type": "string", "description": "RFC3339 start timestamp (default now)."},
                "time_max": {"type": "string", "description": "Optional RFC3339 end timestamp."},
                "query": {"type": "string", "description": "Optional text search query."},
                "max_results": {"type": "integer", "description": "Max events to return (default 20)."},
            },
        },
    },
    {
        "name": "calendar_get_event",
        "description": "Get details for a single Google Calendar event by ID.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "event_id": {"type": "string", "description": "Event ID."},
                "calendar_id": {"type": "string", "description": "Calendar ID (default 'primary')."},
            },
            "required": ["event_id"],
        },
    },
    {
        "name": "calendar_create_event",
        "description": "Create a new event on Google Calendar.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "summary": {"type": "string", "description": "Event title."},
                "start_iso": {"type": "string", "description": "Start ISO-8601 datetime (e.g. 2026-11-28T15:00:00+07:00)."},
                "end_iso": {"type": "string", "description": "End ISO-8601 datetime."},
                "description": {"type": "string", "description": "Optional agenda/notes."},
                "location": {"type": "string", "description": "Optional location or meeting link."},
                "timezone": {"type": "string", "description": "Timezone (default Asia/Ho_Chi_Minh)."},
                "calendar_id": {"type": "string", "description": "Calendar ID (default 'primary')."},
            },
            "required": ["summary", "start_iso", "end_iso"],
        },
    },
    {
        "name": "calendar_delete_event",
        "description": "Delete a Google Calendar event by ID.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "event_id": {"type": "string", "description": "Event ID to delete."},
                "calendar_id": {"type": "string", "description": "Calendar ID (default 'primary')."},
            },
            "required": ["event_id"],
        },
    },
]


def _handle_call(name, args):
    cal_id = urllib.parse.quote(args.get("calendar_id") or "primary", safe="")
    if name == "calendar_list_calendars":
        data = _gcal_request("GET", "/users/me/calendarList")
        cals = [
            {
                "id": item.get("id"),
                "summary": item.get("summary"),
                "primary": bool(item.get("primary")),
                "timeZone": item.get("timeZone"),
            }
            for item in data.get("items", [])
        ]
        return json.dumps({"calendars": cals}, indent=2, ensure_ascii=False)

    if name == "calendar_list_events":
        now_iso = datetime.datetime.now(datetime.timezone.utc).isoformat().replace("+00:00", "Z")
        q = {
            "timeMin": args.get("time_min") or now_iso,
            "singleEvents": "true",
            "orderBy": "startTime",
            "maxResults": str(max(1, min(int(args.get("max_results") or 20), 100))),
        }
        if args.get("time_max"):
            q["timeMax"] = args["time_max"]
        if args.get("query"):
            q["q"] = args["query"]
        data = _gcal_request("GET", f"/calendars/{cal_id}/events", query=q)
        events = []
        for ev in data.get("items", []):
            events.append({
                "id": ev.get("id"),
                "summary": ev.get("summary", "(no title)"),
                "start": (ev.get("start") or {}).get("dateTime") or (ev.get("start") or {}).get("date"),
                "end": (ev.get("end") or {}).get("dateTime") or (ev.get("end") or {}).get("date"),
                "location": ev.get("location", ""),
                "status": ev.get("status", ""),
                "htmlLink": ev.get("htmlLink", ""),
            })
        local_notes = []
        if os.path.exists(LOCAL_CAL):
            try:
                local_notes = json.load(open(LOCAL_CAL, "r", encoding="utf-8"))
            except Exception:
                pass
        return json.dumps({"events": events, "local_aura_entries": local_notes}, indent=2, ensure_ascii=False)

    if name == "calendar_get_event":
        ev_id = urllib.parse.quote(args["event_id"], safe="")
        data = _gcal_request("GET", f"/calendars/{cal_id}/events/{ev_id}")
        return json.dumps(data, indent=2, ensure_ascii=False)

    if name == "calendar_create_event":
        tz = args.get("timezone") or "Asia/Ho_Chi_Minh"
        body = {
            "summary": args["summary"],
            "start": {"dateTime": args["start_iso"], "timeZone": tz},
            "end": {"dateTime": args["end_iso"], "timeZone": tz},
        }
        if args.get("description"):
            body["description"] = args["description"]
        if args.get("location"):
            body["location"] = args["location"]
        created = _gcal_request("POST", f"/calendars/{cal_id}/events", body=body)
        return json.dumps({
            "status": "created",
            "id": created.get("id"),
            "summary": created.get("summary"),
            "htmlLink": created.get("htmlLink"),
        }, indent=2, ensure_ascii=False)

    if name == "calendar_delete_event":
        ev_id = urllib.parse.quote(args["event_id"], safe="")
        _gcal_request("DELETE", f"/calendars/{cal_id}/events/{ev_id}")
        return json.dumps({"status": "deleted", "event_id": args["event_id"]}, indent=2)

    raise ValueError(f"Unknown tool: {name}")


def main():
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
                    "serverInfo": {"name": "aura-gcal-mcp", "version": "1.0.0"},
                }
            elif method == "ping":
                result = {}
            elif method == "tools/list":
                result = {"tools": TOOLS}
            elif method == "tools/call":
                params = msg.get("params") or {}
                text = _handle_call(params.get("name", ""), params.get("arguments") or {})
                result = {"content": [{"type": "text", "text": text}], "isError": False}
            else:
                result = {}
            resp = {"jsonrpc": "2.0", "id": req_id, "result": result}
        except Exception as e:
            if method == "tools/call":
                resp = {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {"content": [{"type": "text", "text": f"[calendar error] {e}"}], "isError": True},
                }
            else:
                resp = {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32000, "message": str(e)}}
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
