# Antigravity Auto Resume roadmap: v0.1.0 → v0.1.2

This is the current development direction for Antigravity Auto Resume from v0.1.0.

This is a **planned roadmap, not a promise**. Details may change as Google Antigravity 2.0 evolves or as measurements of it show better or safer ways.

The overall direction is:

**the standard edition for the Antigravity desktop app → the advanced edition → the move to Rust**

The default recovery behavior stays as conservative as it is in v0.1.0 through every release here: what a later release adds is there for a person to turn on, never on by itself.

---

## v0.1.0-beta → v0.1.0 — The standard edition 🚧

The first release. It is published first as two pre-releases, v0.1.0-alpha and v0.1.0-beta, and the final follows once a live check on a real PC finds nothing wrong.

v0.1.0 is the standard edition, with every function of Codex Auto Resume v0.6.26's standard edition that Antigravity allows. A few functions of the original have nothing to work on in Antigravity (for example taking back a message already handed over); [the feature matrix](FEATURE_MATRIX.md) and [the guide](GUIDE.md) say where a behavior differs.

- It reads a quota stop of a desktop conversation from Antigravity's own local records, read-only, with the reset time the stop carries. The Gemini quota and the Claude/GPT quota are kept apart.
- It sends one continuation into that exact conversation, by its UUID, only after that reset time, through this product's own Antigravity plugin and its send relay. Delivery is proven by the product's marker, and a send that cannot be confirmed is never repeated. AI credits are never spent on its own initiative.
- The plugin also carries twenty tools, a settings panel and a skill, so the product can be seen and changed from inside Antigravity.
- The Dashboard, notification-area icon, notices, power action, start at sign-in, setup program, uninstall and twenty-two languages work as in Codex Auto Resume, under this product's own names, so it runs beside an installed Codex Auto Resume and never touches it.

---

## v0.1.1 — The advanced edition

The advanced edition for Antigravity: the standard edition plus capabilities that depart on purpose from one of its standards, each off until a person turns it on. Most of Codex Auto Resume's advanced capabilities are Codex-only, so each is judged again for Antigravity first, and only the ones that carry over are ported.

---

## v0.1.2 — The move to Rust

The core moves to Rust, as Codex Auto Resume's own Rust line does. It starts only after that line has been ported and optimized in its own project; this project then follows that work.

---

## Later

- Other operating systems than Windows, separately, after the Windows app.
