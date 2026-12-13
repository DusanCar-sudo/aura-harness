---
name: aurora-3d-level-regression
description: "Test a 3D game level for spawn respawn, movement, collision, locked progression and checkpoint regressions."
---

# 3D Level Regression

1. Select a seed, level and spawn point. Record the expected progression, checkpoints and fail states.
2. Build a reproducible route through player actions. Cover the success path and one boundary case such as a locked door, respawn or invalid checkpoint.
3. Record the actual game state at each assertion. Capture a screenshot and event log when the first assertion fails.
4. Replay the same route after any fix. Preserve the failing sequence and expected state as a regression case.
