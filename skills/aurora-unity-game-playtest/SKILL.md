---
name: aurora-unity-game-playtest
description: "Build and playtest a Unity 3D game with the project Editor version, Edit Mode and Play Mode tests, and an optional standalone player check."
---

# Unity Game Playtest

1. Read ProjectSettings/ProjectVersion.txt to match the project with its Unity Editor. Use the project runner and existing test assemblies where available.
2. Run Edit Mode tests for deterministic logic, then Play Mode tests for scene loading, input and progression. Capture engine log and test result XML under the run directory.
3. Launch the standalone build for a short controlled player journey. Record scene, seed, input and a screenshot for visual failures.
4. Reproduce failures against the same build and settings, patch the smallest cause, and rerun the same tests before changing any baseline.
