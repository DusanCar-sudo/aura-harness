#!/usr/bin/env python3
"""Aura Brave-compatible Web Search MCP server (stdio JSON-RPC 2.0).

Exposes `brave_web_search` and `brave_local_search`. Uses `BRAVE_API_KEY` when
configured, and seamlessly falls back to `~/.aura/tavily_key`, `EXA_API_KEY` in
`~/.aura/keys.json`, or DuckDuckGo HTML search so startup never fails on missing
Brave credentials.
"""
import html
import json
import os
import re
import sys
import urllib.parse
import urllib.request

HOME = os.path.expanduser("~")
if not os.path.exists(os.path.join(HOME, ".aura")):
    HOME = "/home/dusan"
KEYS_JSON = os.path.join(HOME, ".aura", "keys.json")
TAVILY_FILE = os.path.join(HOME, ".aura", "tavily_key")


def _load_keys():
    out = {}
    if os.path.exists(KEYS_JSON):
        try:
            out.update(json.load(open(KEYS_JSON, "r", encoding="utf-8")))
        except Exception:
            pass
    if os.path.exists(TAVILY_FILE):
        try:
            k = open(TAVILY_FILE, "r", encoding="utf-8").read().strip()
            if k:
                out.setdefault("TAVILY_API_KEY", k)
        except Exception:
            pass
    for k in ("BRAVE_API_KEY", "TAVILY_API_KEY", "EXA_API_KEY"):
        if os.environ.get(k):
            out[k] = os.environ[k]
    return out


def _search_brave(query, count, api_key):
    url = "https://api.search.brave.com/res/v1/web/search?" + urllib.parse.urlencode({"q": query, "count": count})
    req = urllib.request.Request(url, headers={"Accept": "application/json", "X-Subscription-Token": api_key})
    with urllib.request.urlopen(req, timeout=15) as resp:
        data = json.loads(resp.read().decode("utf-8"))
    results = []
    for r in (data.get("web") or {}).get("results", [])[:count]:
        results.append({"title": r.get("title", ""), "url": r.get("url", ""), "snippet": r.get("description", "")})
    return "brave", results


def _search_tavily(query, count, api_key):
    payload = json.dumps({"api_key": api_key, "query": query, "max_results": count}).encode("utf-8")
    req = urllib.request.Request(
        "https://api.tavily.com/search",
        data=payload,
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=18) as resp:
        data = json.loads(resp.read().decode("utf-8"))
    results = []
    for r in data.get("results", [])[:count]:
        results.append({"title": r.get("title", ""), "url": r.get("url", ""), "snippet": (r.get("content") or "")[:360]})
    return "tavily", results


def _search_exa(query, count, api_key):
    payload = json.dumps({"query": query, "numResults": count, "contents": {"text": {"maxCharacters": 360}}}).encode("utf-8")
    req = urllib.request.Request(
        "https://api.exa.ai/search",
        data=payload,
        headers={"Content-Type": "application/json", "x-api-key": api_key, "User-Agent": "aura-harness/1.0"},
    )
    with urllib.request.urlopen(req, timeout=18) as resp:
        data = json.loads(resp.read().decode("utf-8"))
    results = []
    for r in data.get("results", [])[:count]:
        results.append({"title": r.get("title", ""), "url": r.get("url", ""), "snippet": (r.get("text") or "")[:360]})
    return "exa", results


def _search_ddg(query, count):
    form = urllib.parse.urlencode({"q": query}).encode("utf-8")
    req = urllib.request.Request(
        "https://html.duckduckgo.com/html/",
        data=form,
        headers={"User-Agent": "Mozilla/5.0 (X11; Linux x86_64) AuraHarness/1.0", "Content-Type": "application/x-www-form-urlencoded"},
    )
    with urllib.request.urlopen(req, timeout=15) as resp:
        page = resp.read().decode("utf-8", errors="replace")
    links = re.findall(r'<a[^>]*class="result__a"[^>]*href="([^"]+)"[^>]*>(.*?)</a>', page, flags=re.S)
    snips = re.findall(r'<a[^>]*class="result__snippet"[^>]*>(.*?)</a>', page, flags=re.S)
    results = []
    for idx, (href, title_html) in enumerate(links[:count]):
        title = html.unescape(re.sub(r"<[^>]+>", "", title_html)).strip()
        snip = html.unescape(re.sub(r"<[^>]+>", "", snips[idx])).strip() if idx < len(snips) else ""
        results.append({"title": title, "url": href, "snippet": snip})
    return "duckduckgo", results


def _run_search(query, count=8):
    keys = _load_keys()
    count = max(1, min(int(count or 8), 20))
    errors = []
    for key_name, fn in (
        ("BRAVE_API_KEY", _search_brave),
        ("TAVILY_API_KEY", _search_tavily),
        ("EXA_API_KEY", _search_exa),
    ):
        k = (keys.get(key_name) or "").strip()
        if k:
            try:
                engine, rows = fn(query, count, k)
                if rows:
                    return {"engine": engine, "query": query, "results": rows}
            except Exception as e:
                errors.append(f"{key_name}: {e}")
    engine, rows = _search_ddg(query, count)
    return {"engine": engine, "query": query, "results": rows, "fallback_notes": errors}


TOOLS = [
    {
        "name": "brave_web_search",
        "description": "Perform a live web search and return ranked titles, URLs, and snippets.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "Search query."},
                "count": {"type": "integer", "description": "Number of results (1-20, default 8)."},
            },
            "required": ["query"],
        },
    },
    {
        "name": "brave_local_search",
        "description": "Search for local businesses, places, and regional information.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "Local place or business search query (e.g. 'coffee in Da Nang')."},
                "count": {"type": "integer", "description": "Number of results (default 5)."},
            },
            "required": ["query"],
        },
    },
]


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
                    "serverInfo": {"name": "aura-brave-search-mcp", "version": "1.0.0"},
                }
            elif method == "ping":
                result = {}
            elif method == "tools/list":
                result = {"tools": TOOLS}
            elif method == "tools/call":
                params = msg.get("params") or {}
                args = params.get("arguments") or {}
                q = args.get("query", "")
                c = args.get("count") or (5 if params.get("name") == "brave_local_search" else 8)
                res = _run_search(q, c)
                result = {"content": [{"type": "text", "text": json.dumps(res, indent=2, ensure_ascii=False)}], "isError": False}
            else:
                result = {}
            resp = {"jsonrpc": "2.0", "id": req_id, "result": result}
        except Exception as e:
            resp = {
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {"content": [{"type": "text", "text": f"[search error] {e}"}], "isError": True},
            }
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
