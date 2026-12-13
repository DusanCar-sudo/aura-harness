#!/usr/bin/env bash
# Repeatable offscreen Visual QA harness for Aura Harness.
# Runs an isolated nested headless sway (1440x900) and isolated AURA_HARNESS_HOME
# so it never touches your live display, never steals focus, and never modifies
# ~/.config/aura-harness/config.toml.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${AURA_HARNESS_BIN:-$REPO_ROOT/target/release/aura-harness}"
OUT_DIR="${AURA_HARNESS_QA_OUT:-$REPO_ROOT/.artifacts/qa}"

if [[ "${1:-}" == "--build" ]]; then
    cargo build --release --manifest-path "$REPO_ROOT/Cargo.toml"
fi

if [[ ! -x "$BIN" ]]; then
    echo "ERROR: release binary not found at $BIN (pass --build to compile)" >&2
    exit 1
fi

mkdir -p "$OUT_DIR"
TMP_ROOT="$(mktemp -d /tmp/aura-harness-qa.XXXXXX)"
QA_HOME="$TMP_ROOT/home"
QA_RUNTIME="$TMP_ROOT/runtime"
QA_MEM="$TMP_ROOT/mnemai"
QA_SKILLS="$TMP_ROOT/skills"
QA_AURA="$TMP_ROOT/aura"
QA_IMAGES="$TMP_ROOT/images"
mkdir -p "$QA_HOME/sessions" "$QA_RUNTIME" "$QA_MEM" "$QA_SKILLS" "$QA_AURA/sessions/_home_dusan" "$QA_IMAGES"
chmod 700 "$QA_RUNTIME"

SWAY_PID=""
APP_PID=""
cleanup() {
    if [[ -n "$APP_PID" ]] && kill -0 "$APP_PID" 2>/dev/null; then
        kill "$APP_PID" 2>/dev/null || true
        wait "$APP_PID" 2>/dev/null || true
    fi
    if [[ -n "$SWAY_PID" ]] && kill -0 "$SWAY_PID" 2>/dev/null; then
        kill "$SWAY_PID" 2>/dev/null || true
        wait "$SWAY_PID" 2>/dev/null || true
    fi
    rm -rf "$TMP_ROOT"
}
trap cleanup EXIT

# Seed minimal isolated config + realistic recency-bucketed sessions for QA.
cat > "$QA_HOME/config.toml" <<EOF
model_id = "deepseek-flash"
project_root = "$REPO_ROOT"
right_panel_tab = "files"
sidebar_open = true
auto_approve = true
active_target = "local-full"
permission_preset = "full-access"

[[targets]]
id = "local-full"
name = "Local Host"
description = "Direct native host execution with full access (default)."
permission = "full-access"
[targets.target]
kind = "local"

[[targets]]
id = "local-sandbox"
name = "Local Sandbox"
description = "Opt-in workspace jail (bwrap/docker/podman); blocks path escapes outside project root."
permission = "confirm-mutating"
[targets.target]
kind = "local-sandbox"
network = true
writable_cwd = true
[targets.target.backend]
runtime = "auto"

[[targets]]
id = "ssh-tailscale-vm"
name = "Build VM (Tailscale)"
description = "Remote Linux Rust builder over Tailscale SSH."
permission = "full-access"
[targets.target]
kind = "remote-ssh"
host = "100.103.41.116"
user = "dusan"
port = 22
remote_cwd = "/mnt/bigdata/aura-harness"
identity_file = ""

[[targets]]
id = "serve-lan"
name = "aura-serve :7337"
description = "Always-on Aura daemon over Tailscale/LAN."
permission = "full-access"
[targets.target]
kind = "remote-aura-serve"
url = "https://100.103.41.116:7337"
token_env = ""
token = ""
EOF

cat > "$QA_HOME/plugins.toml" <<'EOF'
# Isolated Visual QA plugins file (empty for fast deterministic boot)
EOF

python3 - "$QA_HOME/sessions" <<'PY'
import json, os, sys
from datetime import datetime, timedelta, timezone

out_dir = sys.argv[1]
now = datetime.now(timezone.utc)
samples = [
    ("qa-today-1", "Aura Circle Studio shell polish", 0),
    ("qa-today-2", "Parallel background session runner", 0),
    ("qa-yest-1", "Hermes Desktop competitive benchmark", 1),
    ("qa-week-1", "Kilo Code 4-account key pool failover", 4),
    ("qa-early-1", "Mnemai shared memory MCP integration", 18),
]
for sid, title, days_ago in samples:
    ts = (now - timedelta(days=days_ago)).isoformat().replace("+00:00", "Z")
    line = json.dumps({"kind": "header", "id": sid, "title": title, "created": ts})
    with open(os.path.join(out_dir, f"{sid}.jsonl"), "w") as f:
        f.write(line + "\n")
PY

cat > "$TMP_ROOT/AURA.md" <<'EOF'
# Standing Rules (QA Isolated)
- Prefer native Rust single binaries and clean studio craft.
- Always run tests and visual verification before claiming done.
- Keep local full access by default; sandboxes stay opt-in.
EOF

cat > "$QA_MEM/aura-harness-track2.md" <<'EOF'
---
name: "aura-harness-track2"
description: "Parallel background turns, unlimited plain-file memory, reusable skills, and Blank Slate mode"
metadata:
  node_type: memory
  type: project
  source: observed
  verified: true
  modified: 2026-12-07T21:00:00Z
---

Aura Harness runs multiple chat sessions concurrently in background turns (`bg_turns`) while surfacing unlimited plain-file AGENTMEM/Mnemai notes with zero character limits.
EOF

cat > "$QA_MEM/user-workflow-prefs.md" <<'EOF'
---
name: "user-workflow-prefs"
description: "Concise execution, live visual QA screenshots, Aura Circle obsidian-ivory default"
metadata:
  node_type: memory
  type: user
  source: instructed
  verified: true
  modified: 2026-12-07T20:30:00Z
---

Use the Aura Circle orbital medallion and 10-world Studio palette across Aura tools.
EOF

mkdir -p "$QA_SKILLS/visual-qa-loop" "$QA_SKILLS/release-ship-check"
cat > "$QA_SKILLS/visual-qa-loop/SKILL.md" <<'EOF'
---
name: visual-qa-loop
description: "Capture isolated offscreen headless sway PNGs and visually inspect before completing UI work"
---

# Visual QA Loop
1. Run `cargo test --workspace`.
2. Execute `scripts/visual-qa.sh --build`.
3. Inspect every captured PNG before declaring done.
EOF

cat > "$QA_SKILLS/release-ship-check/SKILL.md" <<'EOF'
---
name: release-ship-check
description: "Verify tests, release build, hicolor icon sync, and ~/.local/bin install"
---

# Release Ship Check
1. Confirm zero test failures.
2. Build `--release` and install binary to `~/.local/bin/aura-harness`.
EOF

cat > "$QA_AURA/sessions/_home_dusan/cli-demo-01.json" <<'EOF'
{
  "id": "cli-demo-01",
  "title": "CLI: Deploy Aura Circle studio site to Vercel",
  "createdAt": "2026-12-07T18:10:00Z",
  "updatedAt": "2026-12-07T18:22:00Z",
  "version": 1,
  "history": [
    {"role": "user", "content": "Check Vercel deployment status"},
    {"role": "assistant", "content": "Production build is live and verified."}
  ]
}
EOF

# Seed isolated QA channel configs (placeholder values only, never real credentials)
cat > "$QA_AURA/telegram.json" <<'EOF'
{"bot_token":"qa-placeholder-token","default_chat_id":"10042069","model":"deepseek/deepseek-v4-pro"}
EOF
cat > "$QA_AURA/mattermost.json" <<'EOF'
{"url":"http://127.0.0.1:8065","bots":{"aura":{"token":"qa-mm-token"}},"channels":{"agents":"ch-agents","town-square":"ch-town","off-topic":"ch-off"}}
EOF
cat > "$QA_AURA/wa-bridge.json" <<'EOF'
{"port":3101,"pid":4242,"started":"2026-12-07T10:00:00Z"}
EOF
cat > "$QA_AURA/wa-contacts.json" <<'EOF'
{"Dusan":"+84000000000","TeamOps":"+84000000001"}
EOF
cat > "$QA_AURA/email.json" <<'EOF'
{"smtp_host":"smtp.gmail.com","smtp_port":587,"from":"demo@example.com","accounts":{"personal":{},"office":{}}}
EOF
cat > "$TMP_ROOT/webhooks.json" <<'EOF'
[{"id":"discord-ops","name":"Discord Ops","url":"https://discord.com/api/webhooks/000/qa-placeholder","format":"discord"}]
EOF

# Seed two crisp sample images in isolated QA_IMAGES for Image Studio lightbox & gallery QA
cp "$REPO_ROOT/assets/mark.png" "$QA_IMAGES/20261207-220100-aura-circle-emblem.png"
cat > "$QA_IMAGES/20261207-220100-aura-circle-emblem.json" <<EOF
{
  "id": "20261207-220100-aura-circle-emblem",
  "path": "$QA_IMAGES/20261207-220100-aura-circle-emblem.png",
  "prompt": "Minimalist obsidian orbital emblem with four luminous quadrants, studio lighting",
  "negative_prompt": "blurry, watermark",
  "backend": "Local SDXS-512 (:8190)",
  "width": 512,
  "height": 512,
  "duration_ms": 5840,
  "created_at": "2026-12-07T15:01:00Z",
  "source_path": null
}
EOF
cp "$REPO_ROOT/assets/icon.png" "$QA_IMAGES/20261207-215800-orbital-variant.png"
cat > "$QA_IMAGES/20261207-215800-orbital-variant.json" <<EOF
{
  "id": "20261207-215800-orbital-variant",
  "path": "$QA_IMAGES/20261207-215800-orbital-variant.png",
  "prompt": "Editorial dark glass orbital badge variant with warm ivory center",
  "negative_prompt": "",
  "backend": "Gemini Image",
  "width": 1024,
  "height": 1024,
  "duration_ms": 3120,
  "created_at": "2026-12-07T14:58:00Z",
  "source_path": "$QA_IMAGES/20261207-220100-aura-circle-emblem.png"
}
EOF
cat > "$TMP_ROOT/automations.json" <<'EOF'
[
  {
    "id": "qa-cron-1",
    "name": "Morning Repo & Disk Digest",
    "description": "Checks git status, test health, and disk free space.",
    "enabled": true,
    "schedule": {"kind": "daily", "hour": 8, "minute": 30},
    "action": {"kind": "shell", "command": "git status --short && df -h /mnt/bigdata", "cwd": ""},
    "notify_channel": "mattermost:agents",
    "last_run_at": "2026-12-07T01:30:00Z",
    "last_ok": true,
    "run_count": 12,
    "history": [
      {
        "timestamp": "2026-12-07T01:30:00Z",
        "ok": true,
        "duration_ms": 142,
        "output": "On branch master\n/dev/nvme0n1p8  420G  188G  210G  48% /mnt/bigdata",
        "notified_channel": "Posted to Mattermost #agents"
      }
    ]
  },
  {
    "id": "qa-cron-2",
    "name": "Hourly Release Monitor",
    "description": "Summarizes open PRs and CI signals every 60 minutes.",
    "enabled": true,
    "schedule": {"kind": "cron-expr", "expr": "0 * * * 1-5"},
    "action": {"kind": "prompt", "prompt": "Review recent commits and flag any failing checks.", "model_id": "deepseek-flash", "blank_slate": false},
    "notify_channel": "telegram",
    "last_run_at": null,
    "last_ok": null,
    "run_count": 0,
    "history": []
  },
  {
    "id": "qa-cron-3",
    "name": "Nightly Memory Sweep",
    "description": "Audit AGENTMEM notes for stale paths.",
    "enabled": false,
    "schedule": {"kind": "weekly", "weekday": 0, "hour": 22, "minute": 0},
    "action": {"kind": "shell", "command": "ls -lh /mnt/agentmem/shared | wc -l", "cwd": ""},
    "notify_channel": "",
    "last_run_at": null,
    "last_ok": null,
    "run_count": 0,
    "history": []
  }
]
EOF

SWAY_CFG="$TMP_ROOT/sway.cfg"
cat > "$SWAY_CFG" <<'EOF'
xwayland enable
output HEADLESS-1 resolution 1440x900
default_border none
default_floating_border none
for_window [app_id="aura-harness"] floating enable, resize set 1380 840, move position center
for_window [title="AURA harness"] floating enable, resize set 1380 840, move position center
EOF

XDG_RUNTIME_DIR="$QA_RUNTIME" \
WLR_BACKENDS=headless \
WLR_LIBINPUT_NO_DEVICES=1 \
WLR_RENDERER_ALLOW_SOFTWARE=1 \
sway --config "$SWAY_CFG" >"$TMP_ROOT/sway.log" 2>&1 &
SWAY_PID=$!

# Wait for headless sway IPC + Wayland display sockets (bash globs avoid pipefail SIGPIPE).
SWAY_SOCK=""
WL_DISP=""
for _ in $(seq 1 60); do
    for s in "$QA_RUNTIME"/sway-ipc.*.sock; do
        if [[ -S "$s" ]]; then
            SWAY_SOCK="$s"
            break
        fi
    done
    for w in "$QA_RUNTIME"/wayland-*; do
        if [[ -S "$w" ]]; then
            WL_DISP="$(basename "$w")"
            break
        fi
    done
    if [[ -n "$SWAY_SOCK" && -n "$WL_DISP" ]]; then
        break
    fi
    sleep 0.1
done

if [[ -z "$SWAY_SOCK" || -z "$WL_DISP" ]]; then
    echo "ERROR: headless sway failed to initialize:" >&2
    cat "$TMP_ROOT/sway.log" >&2
    exit 1
fi

capture_scene() {
    local name="$1"
    local theme="$2"
    local open_mode="$3"
    local settings_tab="${4:-}"
    local extra_env="${5:-}"
    local out_png="$OUT_DIR/${name}.png"

    local pid_file="$TMP_ROOT/${name}.pid"
    rm -f "$pid_file"
    local launch_script="$TMP_ROOT/${name}.launch.sh"
    cat > "$launch_script" <<EOF
#!/usr/bin/env bash
export AURA_HARNESS_HOME="$QA_HOME"
export AURA_HOME="$QA_AURA"
export MNEMAI_STORE="$QA_MEM"
export AURA_MD_PATH="$TMP_ROOT/AURA.md"
export AURA_SKILLS_DIR="$QA_SKILLS"
export AURA_AUTOMATIONS_PATH="$TMP_ROOT/automations.json"
export AURA_WEBHOOKS_PATH="$TMP_ROOT/webhooks.json"
export AURA_IMAGES_DIR="$QA_IMAGES"
export AURA_HARNESS_THEME="$theme"
export AURA_HARNESS_OPEN_CHAT="$( [[ "$open_mode" == "chat" ]] && echo 1 || echo 0 )"
export AURA_HARNESS_OPEN_SETTINGS="$( [[ "$open_mode" == "settings" ]] && echo 1 || echo 0 )"
export AURA_HARNESS_SETTINGS_TAB="$settings_tab"
${extra_env}
echo \$\$ > "$pid_file"
exec "$BIN" >"$TMP_ROOT/${name}.log" 2>&1
EOF
    chmod +x "$launch_script"
    XDG_RUNTIME_DIR="$QA_RUNTIME" SWAYSOCK="$SWAY_SOCK" swaymsg -q exec -- "$launch_script"

    # Wait until launcher writes its PID.
    for _ in $(seq 1 40); do
        if [[ -s "$pid_file" ]]; then
            APP_PID="$(cat "$pid_file")"
            break
        fi
        sleep 0.05
    done

    # Wait until aura-harness maps in headless sway's tree.
    local rect=""
    for _ in $(seq 1 80); do
        if [[ -n "$APP_PID" ]] && ! kill -0 "$APP_PID" 2>/dev/null; then
            echo "ERROR: aura-harness exited early during $name:" >&2
            cat "$TMP_ROOT/${name}.log" >&2
            exit 1
        fi
        local tree_json
        tree_json="$(XDG_RUNTIME_DIR="$QA_RUNTIME" SWAYSOCK="$SWAY_SOCK" swaymsg -t get_tree 2>/dev/null || true)"
        rect="$(python3 -c '
import json, sys
try:
    tree = json.load(sys.stdin)
except Exception:
    sys.exit(0)
def find(n):
    matched = (
        n.get("app_id") == "aura-harness"
        or n.get("name") == "AURA harness"
        or (n.get("window_properties") or {}).get("title") == "AURA harness"
    )
    if matched and n.get("rect", {}).get("width", 0) > 100:
        r = n["rect"]
        print("{x},{y} {width}x{height}".format(**r))
        return True
    for k in ("nodes", "floating_nodes"):
        for c in n.get(k, []):
            if find(c):
                return True
    return False
find(tree)
' <<<"$tree_json")"
        if [[ -n "$rect" ]]; then
            break
        fi
        sleep 0.1
    done

    if [[ -z "$rect" ]]; then
        echo "ERROR: timed out waiting for aura-harness window on $name" >&2
        cat "$TMP_ROOT/${name}.log" >&2
        exit 1
    fi

    # Allow two render frames to settle fonts + textures cleanly.
    sleep 0.6
    XDG_RUNTIME_DIR="$QA_RUNTIME" WAYLAND_DISPLAY="$WL_DISP" grim -g "$rect" "$out_png"
    echo "Captured $out_png ($rect)"

    kill "$APP_PID" 2>/dev/null || true
    wait "$APP_PID" 2>/dev/null || true
    APP_PID=""
}

capture_scene "01-aura-circle-welcome" "aura-circle" "chat"
capture_scene "02-aura-nature-welcome" "nature" "chat"
capture_scene "03-atelier-paper-welcome" "atelier-paper" "chat"
capture_scene "04-settings-theme-grid" "aura-circle" "settings" "appearance"
capture_scene "05-memory-studio" "aura-circle" "chat" "" "export AURA_HARNESS_OPEN_VIEW=memory"
capture_scene "06-skills-studio" "aura-circle" "chat" "" "export AURA_HARNESS_OPEN_VIEW=skills"
capture_scene "07-blank-slate" "aura-circle" "chat" "" "export AURA_HARNESS_BLANK_SLATE=1"
capture_scene "08-target-switcher" "aura-circle" "chat" "" "export AURA_HARNESS_OPEN_TARGETS=ssh-tailscale-vm"
capture_scene "09-cron-studio" "aura-circle" "chat" "" "export AURA_HARNESS_OPEN_VIEW=cron"
capture_scene "10-channels-hub" "aura-circle" "chat" "" "export AURA_HARNESS_OPEN_VIEW=channels"
capture_scene "11-image-studio" "aura-circle" "chat" "" "export AURA_HARNESS_OPEN_VIEW=images"

echo "Visual QA complete: $OUT_DIR"
ls -lh "$OUT_DIR"/*.png
