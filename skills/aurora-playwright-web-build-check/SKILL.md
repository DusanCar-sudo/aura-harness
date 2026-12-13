---
name: aurora-playwright-web-build-check
description: "Check a game web build with Playwright in Chromium, inspect startup, canvas, JavaScript errors and keyboard input."
---

# Playwright Web Build Check

1. Serve the local web build and navigate with Playwright using an isolated browser context.
2. Verify the expected canvas, loading completion and absence of relevant console and network errors.
3. Drive a documented input sequence into the focused canvas. Assert a visible or instrumented state change, such as the HUD, score or checkpoint.
4. Save a screenshot, browser logs and the exact URL plus action sequence. Repeat the same smoke test after fixes.
