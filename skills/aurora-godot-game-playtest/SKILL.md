---
name: aurora-godot-game-playtest
description: "Build and playtest a Godot 4 3D game with scene import, repeatable input, checkpoint assertions, and captured evidence."
---

# Godot Game Playtest

1. Find project.godot and identify the main scene and InputMap actions. Use the project root, even when it is nested in the workspace.
2. Import the project headlessly with Godot and record the engine version and import outcome. Clear compiler and resource errors before running.
3. Add or reuse a small smoke test that drives gameplay through InputMap actions. Cover a successful route and a failed prerequisite. Assert game state, such as a checkpoint or signal.
4. Run the test with a timeout and capture its exit code and logs. When visual behavior matters, run a controlled desktop instance and capture the before and after frames.
5. Fix one reproducible failure at a time and replay the same input sequence. Log the scene, seed, steps and result.
