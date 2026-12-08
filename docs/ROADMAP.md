# Antigravity Auto Resume roadmap: v0.1.0 → v0.2.0

This is the current development direction for Antigravity Auto Resume from v0.1.0.

This is a **planned roadmap, not a promise**. Details may change as Google Antigravity 2.0 evolves or as target measurements settle each interface.

---

## v0.1.0 — Initial Antigravity 2.0 Windows port 🚧

Starts Antigravity Auto Resume at version 0.1.0 from the Codex Auto Resume v0.6.26 Python base:

- isolated Windows product identity, install location, registry keys, mutexes, protocol scheme, and package names so it never collides with Codex Auto Resume;
- safe public repository configuration with automated writing workflows disabled and no Codex release feeds active;
- read-only Antigravity 2.0 desktop conversation and transcript readers for settled layout items (`A-M1`, `A-M8`), with fail-closed stubs refusing to send for unmeasured items (`A-M2` through `A-M10`).

---

## v0.2.0 — Post-measurement live recovery and agy CLI support

Planned once target measurements (`A-M2` through `A-M10`) are recorded and verified:

- quota-stop classification, reset-time extraction, AI-credit no-spend proof, and safe single-conversation send channel for the desktop app;
- verified delivery confirmation in `transcript_full.jsonl`;
- optional advanced-edition support for `agy` CLI conversations once measured on Windows.
