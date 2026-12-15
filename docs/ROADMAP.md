# Antigravity Auto Resume roadmap: v0.1.0 → v0.2.0

This is the current development direction for Antigravity Auto Resume from v0.1.0.

This is a **planned roadmap, not a promise**. Details may change as Google Antigravity 2.0 evolves or as measurements of it settle each interface.

---

## v0.1.0-beta → v0.1.0 — The first release: the standard edition for the Antigravity desktop app 🚧

The first release. It is published first as two pre-releases, v0.1.0-alpha and v0.1.0-beta, before a live check on a real PC; the final follows once a live check finds nothing wrong and the standard edition does everything Codex Auto Resume v0.6.26's standard edition does, the tools and the settings panel inside Antigravity included. Based on Codex Auto Resume v0.6.26, it carries the standard edition only:

- a quota stop of a Google Antigravity 2.0 desktop conversation (the 5-hour or the weekly limit) is read from Antigravity's own local records, read-only, with the reset time the stop carries; the Gemini and the Claude/GPT quotas are kept apart, and a conversation is never continued because the other quota is free;
- one continuation is sent into that exact conversation, by its UUID, only after that reset time, only while the desktop app runs and never during a running turn, through this product's own Antigravity plugin and its send relay;
- delivery is proven by the product's marker in a new user turn of that conversation, and a send that cannot be confirmed is never repeated; AI credits are never spent on the product's own initiative;
- its own Windows identity - install folder, registry keys, mutexes, URL protocol and names - so it runs beside an installed Codex Auto Resume and never touches it; the Dashboard, tray, notices, power action, start at sign-in, setup program, uninstall and languages as Codex Auto Resume has them.

---

## v0.2.0 — The advanced edition and `agy` command-line conversations

Planned once the advanced edition's capabilities are judged again for Antigravity (most of Codex Auto Resume's are Codex-only):

- the advanced edition, with the capabilities that carry over to Antigravity, each off until it is turned on;
- `agy` command-line conversations, in the advanced edition only, once their behaviour on Windows is measured;
- recovery of other stops Antigravity records, once each is measured and can be named.

---

## Later

- Other operating systems than Windows, separately, after the Windows app.
