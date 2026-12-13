#!/usr/bin/env python3
"""Aura GameDev Catalog MCP server (stdio JSON-RPC 2.0).

Provides workspace game-engine inspection (Godot, Unity, Three.js, Bevy), live
CC0 3D/HDRI/texture search via Poly Haven's public API, and scene scaffolding.
"""
import json
import os
import sys
import urllib.parse
import urllib.request


def _detect_project(root):
    root = os.path.abspath(os.path.expanduser(root or "."))
    info = {"root": root, "engines": [], "scenes": [], "scripts": []}
    if not os.path.isdir(root):
        return info
    if os.path.exists(os.path.join(root, "project.godot")):
        info["engines"].append("Godot")
    if os.path.exists(os.path.join(root, "ProjectSettings", "ProjectVersion.txt")):
        info["engines"].append("Unity")
    pkg = os.path.join(root, "package.json")
    if os.path.exists(pkg):
        txt = open(pkg, "r", encoding="utf-8", errors="ignore").read().lower()
        for eng in ("three", "phaser", "babylonjs", "playcanvas", "pixi.js"):
            if eng in txt:
                info["engines"].append(eng)
    cargo = os.path.join(root, "Cargo.toml")
    if os.path.exists(cargo):
        txt = open(cargo, "r", encoding="utf-8", errors="ignore").read().lower()
        for eng in ("bevy", "macroquad", "fyrox", "ggez"):
            if eng in txt:
                info["engines"].append(eng)
    skip_dirs = {
        ".git", "node_modules", "target", "Library", "Temp", ".godot",
        "GoogleDrive", "OneDrive", "build", "dist", "venv", ".venv",
    }
    base_depth = root.rstrip(os.sep).count(os.sep)
    for cur, dirs, files in os.walk(root):
        cur_depth = cur.rstrip(os.sep).count(os.sep) - base_depth
        if cur_depth >= 4:
            dirs[:] = []
        else:
            dirs[:] = [d for d in dirs if not d.startswith(".") and d not in skip_dirs]
        for f in files:
            rel = os.path.relpath(os.path.join(cur, f), root)
            if f.endswith((".tscn", ".unity", ".glb", ".gltf")) and len(info["scenes"]) < 40:
                info["scenes"].append(rel)
            elif f.endswith((".gd", ".cs", ".ts", ".rs")) and len(info["scripts"]) < 40:
                info["scripts"].append(rel)
    return info


def _search_polyhaven(query="", asset_type="all", limit=12):
    t = asset_type if asset_type in ("hdris", "textures", "models") else "all"
    url = "https://api.polyhaven.com/assets" + ("" if t == "all" else f"?t={t}")
    req = urllib.request.Request(url, headers={"User-Agent": "AuraHarness-GameDev-MCP/1.0"})
    with urllib.request.urlopen(req, timeout=15) as resp:
        data = json.loads(resp.read().decode("utf-8"))
    q = (query or "").strip().lower()
    hits = []
    for asset_id, meta in data.items():
        hay = f"{asset_id} {meta.get('name','')} {' '.join(meta.get('categories') or [])} {' '.join(meta.get('tags') or [])}".lower()
        if not q or all(tok in hay for tok in q.split()):
            hits.append({
                "id": asset_id,
                "name": meta.get("name", asset_id),
                "type": meta.get("type"),
                "categories": meta.get("categories", []),
                "downloads": meta.get("download_count", 0),
                "preview": f"https://cdn.polyhaven.com/asset_img/thumbs/{asset_id}.png?width=512",
            })
    hits.sort(key=lambda x: x["downloads"], reverse=True)
    return {"query": query, "asset_type": t, "total_matches": len(hits), "assets": hits[: max(1, min(int(limit or 12), 30))]}


def _asset_files(asset_id):
    url = f"https://api.polyhaven.com/files/{urllib.parse.quote(asset_id)}"
    req = urllib.request.Request(url, headers={"User-Agent": "AuraHarness-GameDev-MCP/1.0"})
    with urllib.request.urlopen(req, timeout=15) as resp:
        data = json.loads(resp.read().decode("utf-8"))
    summary = {}
    for k, v in list(data.items())[:8]:
        summary[k] = str(v)[:500]
    return {"asset_id": asset_id, "top_formats": list(data.keys()), "sample": summary}


TOOLS = [
    {
        "name": "gamedev_detect_project",
        "description": "Inspect a workspace folder for Godot, Unity, Three.js, Phaser, or Bevy game assets and scripts.",
        "inputSchema": {
            "type": "object",
            "properties": {"path": {"type": "string", "description": "Project directory (default '.')."}},
        },
    },
    {
        "name": "gamedev_search_assets",
        "description": "Search free CC0 3D models, PBR textures, and HDRI skies on Poly Haven.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "Keywords (e.g. 'asphalt road', 'sunset sky', 'rock')."},
                "asset_type": {"type": "string", "description": "'all', 'models', 'textures', or 'hdris'."},
                "limit": {"type": "integer", "description": "Max results (default 12)."},
            },
        },
    },
    {
        "name": "gamedev_asset_files",
        "description": "Get download URLs and available resolutions/formats for a Poly Haven asset ID.",
        "inputSchema": {
            "type": "object",
            "properties": {"asset_id": {"type": "string", "description": "Poly Haven asset ID (e.g. 'kloppenheim_06')."}},
            "required": ["asset_id"],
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
                    "serverInfo": {"name": "aura-gamedev-mcp", "version": "1.0.0"},
                }
            elif method == "ping":
                result = {}
            elif method == "tools/list":
                result = {"tools": TOOLS}
            elif method == "tools/call":
                params = msg.get("params") or {}
                name = params.get("name", "")
                args = params.get("arguments") or {}
                if name == "gamedev_detect_project":
                    out = _detect_project(args.get("path") or ".")
                elif name == "gamedev_search_assets":
                    out = _search_polyhaven(args.get("query") or "", args.get("asset_type") or "all", args.get("limit") or 12)
                elif name == "gamedev_asset_files":
                    out = _asset_files(args["asset_id"])
                else:
                    raise ValueError(f"Unknown tool: {name}")
                result = {"content": [{"type": "text", "text": json.dumps(out, indent=2)}], "isError": False}
            else:
                result = {}
            resp = {"jsonrpc": "2.0", "id": req_id, "result": result}
        except Exception as e:
            resp = {
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {"content": [{"type": "text", "text": f"[gamedev error] {e}"}], "isError": True},
            }
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
