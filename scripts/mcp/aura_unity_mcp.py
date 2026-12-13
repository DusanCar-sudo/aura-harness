#!/usr/bin/env python3
"""Aura Unity Editor MCP server & launcher (`unity mcp`).

When invoked as `unity mcp` (or directly as `aura-unity-mcp`), speaks stdio
JSON-RPC 2.0 MCP: inspects Unity projects on disk, scaffolds C# scripts, and
bridges live commands to an open Unity Editor bridge (`127.0.0.1:6400` or `8090`)
when running. If invoked with other CLI flags, delegates to an installed Unity
Editor binary if present.
"""
import glob
import json
import os
import re
import socket
import sys

HOME = os.path.expanduser("~")
if not os.path.exists(HOME):
    HOME = "/home/dusan"


def _find_unity_editors():
    patterns = [
        os.path.join(HOME, "Unity", "Hub", "Editor", "*", "Editor", "Unity"),
        "/opt/unity/Editor/Unity",
        os.path.join(HOME, "Applications", "UnityHub.AppImage"),
    ]
    found = []
    for pat in patterns:
        found.extend(glob.glob(pat))
    return sorted(set(found))


def _probe_live_bridge():
    for port in (6400, 6401, 6500):
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=0.35):
                return {"connected": True, "host": "127.0.0.1", "port": port}
        except OSError:
            continue
    return {"connected": False, "checked_ports": [6400, 6401, 6500]}


def _find_projects(search_root=None):
    roots = [os.path.abspath(os.path.expanduser(search_root))] if search_root else [
        HOME,
        os.path.join(HOME, "Projects"),
        "/mnt/bigdata",
        "/mnt/bigdata/projects",
    ]
    projects = []
    seen = set()
    for base in roots:
        if not os.path.isdir(base):
            continue
        for entry in sorted(os.listdir(base)):
            if entry.startswith(".") or entry in ("GoogleDrive", "OneDrive", "node_modules", "target"):
                continue
            cand = os.path.join(base, entry)
            if cand in seen or not os.path.isdir(cand):
                continue
            ver_file = os.path.join(cand, "ProjectSettings", "ProjectVersion.txt")
            if os.path.isfile(ver_file):
                seen.add(cand)
                ver = open(ver_file, "r", encoding="utf-8", errors="ignore").readline().strip()
                projects.append({"path": cand, "version": ver})
    return projects


def _list_assets(project_path, kind="all"):
    p = os.path.abspath(os.path.expanduser(project_path))
    assets_dir = os.path.join(p, "Assets")
    if not os.path.isdir(assets_dir):
        raise RuntimeError(f"No Assets/ folder found under {p}")
    ext_map = {
        "scenes": (".unity",),
        "prefabs": (".prefab",),
        "scripts": (".cs",),
        "materials": (".mat", ".shader"),
        "all": (".unity", ".prefab", ".cs", ".mat", ".shader", ".asset"),
    }
    exts = ext_map.get(kind, ext_map["all"])
    items = []
    for cur, dirs, files in os.walk(assets_dir):
        for f in sorted(files):
            if f.endswith(exts):
                items.append(os.path.relpath(os.path.join(cur, f), p))
                if len(items) >= 200:
                    break
        if len(items) >= 200:
            break
    manifest = os.path.join(p, "Packages", "manifest.json")
    deps = {}
    if os.path.isfile(manifest):
        try:
            deps = (json.load(open(manifest, "r", encoding="utf-8")) or {}).get("dependencies") or {}
        except Exception:
            pass
    return {"project": p, "kind": kind, "assets": items, "packages": deps}


def _create_script(project_path, class_name, base_class="MonoBehaviour", namespace="", subfolder="Scripts"):
    if not re.match(r"^[A-Za-z_][A-Za-z0-9_]*$", class_name):
        raise ValueError("class_name must be a valid C# identifier")
    p = os.path.abspath(os.path.expanduser(project_path))
    target_dir = os.path.join(p, "Assets", subfolder)
    os.makedirs(target_dir, exist_ok=True)
    out_file = os.path.join(target_dir, f"{class_name}.cs")
    body = f"using UnityEngine;\n\npublic class {class_name} : {base_class}\n{{\n    void Start()\n    {{\n    }}\n\n    void Update()\n    {{\n    }}\n}}\n"
    if namespace.strip():
        indented = "\n".join("    " + l if l else "" for l in body.splitlines()[2:])
        body = f"using UnityEngine;\n\nnamespace {namespace.strip()}\n{{\n{indented}\n}}\n"
    with open(out_file, "w", encoding="utf-8") as f:
        f.write(body)
    return {"status": "created", "path": out_file, "class_name": class_name}


def _editor_command(method_name, params=None):
    bridge = _probe_live_bridge()
    if not bridge["connected"]:
        return {
            "connected": False,
            "message": "Unity Editor GUI bridge is not currently listening on localhost:6400/8090. Open your project in Unity with the MCP bridge active, or use unity_find_projects / unity_list_assets / unity_create_script directly on disk.",
        }
    payload = (json.dumps({"method": method_name, "params": params or {}}) + "\n").encode("utf-8")
    with socket.create_connection((bridge["host"], bridge["port"]), timeout=5.0) as sock:
        sock.sendall(payload)
        data = sock.recv(65536).decode("utf-8", errors="replace")
    return {"connected": True, "port": bridge["port"], "response": data}


TOOLS = [
    {
        "name": "unity_editor_status",
        "description": "Check live Unity Editor MCP socket status, installed Unity Editor binaries, and Unity templates.",
        "inputSchema": {"type": "object", "properties": {}},
    },
    {
        "name": "unity_find_projects",
        "description": "Find Unity projects (ProjectSettings/ProjectVersion.txt) on disk.",
        "inputSchema": {
            "type": "object",
            "properties": {"root": {"type": "string", "description": "Optional directory to scan."}},
        },
    },
    {
        "name": "unity_list_assets",
        "description": "List scenes, prefabs, C# scripts, materials, and UPM packages in a Unity project.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "project_path": {"type": "string", "description": "Path to Unity project root."},
                "kind": {"type": "string", "description": "'all', 'scenes', 'prefabs', 'scripts', or 'materials'."},
            },
            "required": ["project_path"],
        },
    },
    {
        "name": "unity_create_script",
        "description": "Create a C# MonoBehaviour or ScriptableObject script inside Assets/Scripts.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "project_path": {"type": "string", "description": "Path to Unity project root."},
                "class_name": {"type": "string", "description": "C# class name (matches filename)."},
                "base_class": {"type": "string", "description": "Base class (default MonoBehaviour)."},
                "namespace": {"type": "string", "description": "Optional C# namespace."},
                "subfolder": {"type": "string", "description": "Subfolder under Assets/ (default Scripts)."},
            },
            "required": ["project_path", "class_name"],
        },
    },
    {
        "name": "unity_editor_command",
        "description": "Send a live RPC command to a running Unity Editor MCP bridge on localhost:6400/8090.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "command": {"type": "string", "description": "Editor command name (e.g. get_hierarchy, play, pause)."},
                "params": {"type": "object", "properties": {}, "description": "Optional command parameters."},
            },
            "required": ["command"],
        },
    },
]


def serve_mcp():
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
                    "serverInfo": {"name": "aura-unity-editor-mcp", "version": "1.0.0"},
                }
            elif method == "ping":
                result = {}
            elif method == "tools/list":
                result = {"tools": TOOLS}
            elif method == "tools/call":
                params = msg.get("params") or {}
                name = params.get("name", "")
                args = params.get("arguments") or {}
                if name == "unity_editor_status":
                    out = {
                        "live_bridge": _probe_live_bridge(),
                        "installed_editors": _find_unity_editors(),
                        "templates_dir": os.path.isdir(os.path.join(HOME, "Unity user templates")),
                    }
                elif name == "unity_find_projects":
                    out = {"projects": _find_projects(args.get("root"))}
                elif name == "unity_list_assets":
                    out = _list_assets(args["project_path"], args.get("kind") or "all")
                elif name == "unity_create_script":
                    out = _create_script(
                        args["project_path"],
                        args["class_name"],
                        args.get("base_class") or "MonoBehaviour",
                        args.get("namespace") or "",
                        args.get("subfolder") or "Scripts",
                    )
                elif name == "unity_editor_command":
                    out = _editor_command(args["command"], args.get("params") or {})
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
                "result": {"content": [{"type": "text", "text": f"[unity mcp error] {e}"}], "isError": True},
            }
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()


def main():
    if len(sys.argv) <= 1 or sys.argv[1] in ("mcp", "serve", "--mcp"):
        serve_mcp()
        return
    editors = [e for e in _find_unity_editors() if not e.endswith("AppImage")]
    if editors:
        os.execv(editors[-1], [editors[-1]] + sys.argv[1:])
    sys.stderr.write("Unity Editor binary not found on PATH; run `unity mcp` for MCP stdio mode.\n")
    sys.exit(1)


if __name__ == "__main__":
    main()
