#!/usr/bin/env python3
"""Aura Gmail MCP server (stdio JSON-RPC 2.0).

Reads account credentials from ~/.aura/email.json (IMAP SSL + SMTP STARTTLS/SSL)
and exposes tools to list accounts, list/search/read messages, save drafts, and
send mail when explicitly requested.
"""
import email
import email.header
import email.message
import email.utils
import html.parser
import imaplib
import json
import os
import re
import smtplib
import ssl
import sys
import time

HOME = os.path.expanduser("~")
if not os.path.exists(os.path.join(HOME, ".aura")):
    HOME = "/home/dusan"
EMAIL_CFG = os.path.join(HOME, ".aura", "email.json")


class _HTMLStripper(html.parser.HTMLParser):
    def __init__(self):
        super().__init__()
        self.parts = []

    def handle_data(self, d):
        self.parts.append(d)

    def get_text(self):
        return re.sub(r"\n{3,}", "\n\n", "".join(self.parts)).strip()


def _load_cfg():
    if not os.path.exists(EMAIL_CFG):
        raise RuntimeError(f"Missing {EMAIL_CFG}")
    with open(EMAIL_CFG, "r", encoding="utf-8") as f:
        return json.load(f)


def _resolve_account(cfg, name=None):
    accounts = cfg.get("accounts") or {}
    key = (name or "").strip() or cfg.get("default_account") or "milodule3"
    if key in accounts:
        acc = dict(accounts[key])
        acc["_name"] = key
        return acc
    for k, v in accounts.items():
        if v.get("user") == key or v.get("from") == key:
            acc = dict(v)
            acc["_name"] = k
            return acc
    if accounts:
        first_k = next(iter(accounts))
        acc = dict(accounts[first_k])
        acc["_name"] = first_k
        return acc
    raise RuntimeError(f"Account '{key}' not found in {EMAIL_CFG}")


def _secret(acc):
    raw = acc.get("app_password") or acc.get("password") or ""
    return raw.replace(" ", "") if "gmail" in (acc.get("imap_host") or "").lower() else raw


def _decode_hdr(val):
    if not val:
        return ""
    out = []
    for part, enc in email.header.decode_header(val):
        if isinstance(part, bytes):
            out.append(part.decode(enc or "utf-8", errors="replace"))
        else:
            out.append(part)
    return "".join(out)


def _extract_body(msg):
    plain = []
    html_parts = []
    attachments = []
    if msg.is_multipart():
        for part in msg.walk():
            disp = str(part.get("Content-Disposition") or "")
            fname = part.get_filename()
            if fname or "attachment" in disp.lower():
                if fname:
                    attachments.append(_decode_hdr(fname))
                continue
            ctype = part.get_content_type()
            payload = part.get_payload(decode=True)
            if payload is None:
                continue
            charset = part.get_content_charset() or "utf-8"
            text = payload.decode(charset, errors="replace")
            if ctype == "text/plain":
                plain.append(text)
            elif ctype == "text/html":
                html_parts.append(text)
    else:
        payload = msg.get_payload(decode=True)
        if payload is not None:
            text = payload.decode(msg.get_content_charset() or "utf-8", errors="replace")
            if msg.get_content_type() == "text/html":
                html_parts.append(text)
            else:
                plain.append(text)
    body = "\n\n".join(plain).strip()
    if not body and html_parts:
        s = _HTMLStripper()
        s.feed("\n".join(html_parts))
        body = s.get_text()
    return body[:16000], attachments


def _imap_connect(acc):
    host = acc.get("imap_host") or "imap.gmail.com"
    port = int(acc.get("imap_port") or 993)
    conn = imaplib.IMAP4_SSL(host, port, timeout=20)
    conn.login(acc["user"], _secret(acc))
    return conn


def _list_or_search(account=None, folder="INBOX", query="ALL", limit=15):
    cfg = _load_cfg()
    acc = _resolve_account(cfg, account)
    limit = max(1, min(int(limit or 15), 50))
    conn = _imap_connect(acc)
    try:
        typ, _ = conn.select(f'"{folder}"' if " " in folder else folder, readonly=True)
        if typ != "OK":
            raise RuntimeError(f"Could not select folder {folder}")
        q = (query or "ALL").strip()
        if q.upper() not in ("ALL", "UNSEEN", "SEEN", "FLAGGED") and not any(
            q.upper().startswith(k) for k in ("FROM ", "TO ", "SUBJECT ", "TEXT ", "SINCE ", "BEFORE ", "OR ", "(")
        ):
            safe = q.replace('"', "")
            typ, data = conn.uid("search", None, f'(OR SUBJECT "{safe}" FROM "{safe}")')
        else:
            typ, data = conn.uid("search", None, q)
        uids = (data[0] or b"").split()
        tail = list(reversed(uids[-limit:]))
        rows = []
        for uid in tail:
            t, fdata = conn.uid("fetch", uid, "(BODY.PEEK[HEADER.FIELDS (FROM TO SUBJECT DATE)] FLAGS)")
            if t != "OK" or not fdata or not isinstance(fdata[0], tuple):
                continue
            hdr = email.message_from_bytes(fdata[0][1])
            rows.append({
                "uid": uid.decode("ascii", errors="replace"),
                "from": _decode_hdr(hdr.get("From")),
                "to": _decode_hdr(hdr.get("To")),
                "subject": _decode_hdr(hdr.get("Subject")) or "(no subject)",
                "date": _decode_hdr(hdr.get("Date")),
            })
        return {"account": acc["_name"], "folder": folder, "total_matches": len(uids), "messages": rows}
    finally:
        try:
            conn.logout()
        except Exception:
            pass


def _read_message(uid, account=None, folder="INBOX"):
    cfg = _load_cfg()
    acc = _resolve_account(cfg, account)
    conn = _imap_connect(acc)
    try:
        conn.select(f'"{folder}"' if " " in folder else folder, readonly=True)
        typ, fdata = conn.uid("fetch", str(uid).encode("ascii"), "(BODY.PEEK[])")
        if typ != "OK" or not fdata or not isinstance(fdata[0], tuple):
            raise RuntimeError(f"Message UID {uid} not found in {folder}")
        msg = email.message_from_bytes(fdata[0][1])
        body, attachments = _extract_body(msg)
        return {
            "account": acc["_name"],
            "uid": str(uid),
            "from": _decode_hdr(msg.get("From")),
            "to": _decode_hdr(msg.get("To")),
            "cc": _decode_hdr(msg.get("Cc")),
            "subject": _decode_hdr(msg.get("Subject")),
            "date": _decode_hdr(msg.get("Date")),
            "attachments": attachments,
            "body": body,
        }
    finally:
        try:
            conn.logout()
        except Exception:
            pass


def _create_draft(to, subject, body, account=None, cc=""):
    cfg = _load_cfg()
    acc = _resolve_account(cfg, account)
    msg = email.message.EmailMessage()
    msg["From"] = acc.get("from") or acc["user"]
    msg["To"] = to
    if cc:
        msg["Cc"] = cc
    msg["Subject"] = subject
    msg["Date"] = email.utils.formatdate(localtime=True)
    msg.set_content(body)
    conn = _imap_connect(acc)
    try:
        for draft_box in ('"[Gmail]/Drafts"', "Drafts", "INBOX.Drafts"):
            typ, _ = conn.append(draft_box, "\\Draft", imaplib.Time2Internaldate(time.time()), msg.as_bytes())
            if typ == "OK":
                return {"status": "draft_saved", "account": acc["_name"], "folder": draft_box, "to": to, "subject": subject}
        raise RuntimeError("Could not append draft to Drafts folder")
    finally:
        try:
            conn.logout()
        except Exception:
            pass


def _send_message(to, subject, body, account=None, cc=""):
    cfg = _load_cfg()
    acc = _resolve_account(cfg, account)
    msg = email.message.EmailMessage()
    sender = acc.get("from") or acc["user"]
    msg["From"] = sender
    msg["To"] = to
    if cc:
        msg["Cc"] = cc
    msg["Subject"] = subject
    msg["Date"] = email.utils.formatdate(localtime=True)
    msg.set_content(body)

    host = acc.get("smtp_host") or "smtp.gmail.com"
    port = int(acc.get("smtp_port") or 587)
    ctx = ssl.create_default_context()
    if port == 465:
        with smtplib.SMTP_SSL(host, port, context=ctx, timeout=20) as s:
            s.login(acc["user"], _secret(acc))
            s.send_message(msg)
    else:
        with smtplib.SMTP(host, port, timeout=20) as s:
            s.starttls(context=ctx)
            s.login(acc["user"], _secret(acc))
            s.send_message(msg)
    return {"status": "sent", "account": acc["_name"], "from": sender, "to": to, "subject": subject}


TOOLS = [
    {
        "name": "gmail_list_accounts",
        "description": "List configured Gmail / IMAP email accounts in ~/.aura/email.json.",
        "inputSchema": {"type": "object", "properties": {}},
    },
    {
        "name": "gmail_list_messages",
        "description": "List recent emails from an inbox or folder.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "account": {"type": "string", "description": "Account key (e.g. milodule3, leanproiq). Optional."},
                "folder": {"type": "string", "description": "IMAP folder (default INBOX)."},
                "unread_only": {"type": "boolean", "description": "Only return unread messages."},
                "limit": {"type": "integer", "description": "Max messages to return (1-50, default 15)."},
            },
        },
    },
    {
        "name": "gmail_search_messages",
        "description": "Search emails by keyword or IMAP search criteria.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "Keyword or IMAP query (e.g. 'invoice' or 'FROM \"bob\"')."},
                "account": {"type": "string", "description": "Account key. Optional."},
                "folder": {"type": "string", "description": "IMAP folder (default INBOX)."},
                "limit": {"type": "integer", "description": "Max messages (default 15)."},
            },
            "required": ["query"],
        },
    },
    {
        "name": "gmail_read_message",
        "description": "Read the full body and headers of an email by UID.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "uid": {"type": "string", "description": "Message UID from list/search."},
                "account": {"type": "string", "description": "Account key. Optional."},
                "folder": {"type": "string", "description": "IMAP folder (default INBOX)."},
            },
            "required": ["uid"],
        },
    },
    {
        "name": "gmail_create_draft",
        "description": "Create a Gmail/IMAP draft without sending it.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "to": {"type": "string", "description": "Recipient email address."},
                "subject": {"type": "string", "description": "Email subject."},
                "body": {"type": "string", "description": "Plain-text body."},
                "cc": {"type": "string", "description": "Optional CC recipients."},
                "account": {"type": "string", "description": "Account key. Optional."},
            },
            "required": ["to", "subject", "body"],
        },
    },
    {
        "name": "gmail_send_message",
        "description": "Send an email via SMTP (ask user confirmation before sending external mail).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "to": {"type": "string", "description": "Recipient email address."},
                "subject": {"type": "string", "description": "Email subject."},
                "body": {"type": "string", "description": "Plain-text body."},
                "cc": {"type": "string", "description": "Optional CC recipients."},
                "account": {"type": "string", "description": "Account key. Optional."},
            },
            "required": ["to", "subject", "body"],
        },
    },
]


def _handle_call(name, args):
    if name == "gmail_list_accounts":
        cfg = _load_cfg()
        default_acc = cfg.get("default_account") or "milodule3"
        out = []
        for k, v in (cfg.get("accounts") or {}).items():
            out.append({
                "account": k,
                "from": v.get("from") or v.get("user"),
                "user": v.get("user"),
                "label": v.get("label", ""),
                "default": k == default_acc,
            })
        return json.dumps({"accounts": out}, indent=2)
    if name == "gmail_list_messages":
        q = "UNSEEN" if args.get("unread_only") else "ALL"
        res = _list_or_search(args.get("account"), args.get("folder") or "INBOX", q, args.get("limit") or 15)
        return json.dumps(res, indent=2, ensure_ascii=False)
    if name == "gmail_search_messages":
        res = _list_or_search(args.get("account"), args.get("folder") or "INBOX", args["query"], args.get("limit") or 15)
        return json.dumps(res, indent=2, ensure_ascii=False)
    if name == "gmail_read_message":
        res = _read_message(args["uid"], args.get("account"), args.get("folder") or "INBOX")
        return json.dumps(res, indent=2, ensure_ascii=False)
    if name == "gmail_create_draft":
        res = _create_draft(args["to"], args["subject"], args["body"], args.get("account"), args.get("cc") or "")
        return json.dumps(res, indent=2, ensure_ascii=False)
    if name == "gmail_send_message":
        res = _send_message(args["to"], args["subject"], args["body"], args.get("account"), args.get("cc") or "")
        return json.dumps(res, indent=2, ensure_ascii=False)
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
                    "serverInfo": {"name": "aura-gmail-mcp", "version": "1.0.0"},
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
                    "result": {"content": [{"type": "text", "text": f"[gmail error] {e}"}], "isError": True},
                }
            else:
                resp = {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32000, "message": str(e)}}
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
