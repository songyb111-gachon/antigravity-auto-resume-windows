# Antigravity Auto Resume roadmap: v0.1.0 → v0.1.5

This is the current development direction for Antigravity Auto Resume from v0.1.0.

This is a **planned roadmap, not a promise**. Details may change as Google Antigravity 2.0 evolves or as measurements of it show better or safer ways.

The overall direction is:

**the standard edition for the Antigravity desktop app → the advanced edition → the move to Rust**

The default recovery behavior stays as conservative as it is in v0.1.0 through every release here: what a later release adds is there for a person to turn on, never on by itself.

---

## v0.1.0 — The standard edition ✅

The first release. Two pre-releases came before it, v0.1.0-alpha and v0.1.0-beta.

v0.1.0 is the standard edition, with every function of Codex Auto Resume v0.6.26's standard edition that Antigravity allows. A few functions of the original have nothing to work on in Antigravity (for example taking back a message already handed over); [the feature matrix](FEATURE_MATRIX.md) and [the guide](GUIDE.md) say where a behavior differs.

- It reads a quota stop of a desktop conversation from Antigravity's own local records, read-only, with the reset time the stop carries. The Gemini quota and the Claude/GPT quota are kept apart.
- It sends one continuation into that exact conversation, by its UUID, only after that reset time, through this product's own Antigravity plugin and its send relay. Delivery is proven by the product's marker, and a send that cannot be confirmed is never repeated. AI credits are never spent on its own initiative.
- The plugin also carries twenty tools, a settings panel and a skill, so the product can be seen and changed from inside Antigravity.
- The Dashboard, notification-area icon, notices, power action, start at sign-in, setup program, uninstall and twenty-two languages work as in Codex Auto Resume, under this product's own names, so it runs beside an installed Codex Auto Resume and never touches it.

---

## v0.1.1 — Fixes for the standard edition ✅

Three faults of v0.1.0, found while the advanced edition was being built, and nothing new: a conversation that stopped on its very first message was never continued, the limits for one task did not count its continuations together, and words written for one task stayed on the disk after it ended without a send.

---

## v0.1.2 — The advanced edition ✅

The advanced edition for Antigravity: the standard edition plus capabilities that depart on purpose from one of its standards, each off until a person turns it on. Most of Codex Auto Resume's advanced capabilities were Codex-only, so each was judged again for Antigravity first, and only the ones with a route measured there are offered. A release now carries both editions.

- **Recovering:** continue with another model when a limit is reached, and recover `agy` CLI conversations - both this app's own - notice a limit that lifts early, send now, and short retries when Antigravity is at capacity.
- **Your own messages:** queue messages for later, and send one when a limit resets.
- **Usage:** the usage meter, usage and token analytics, and stop near a limit.
- **This PC:** start with Antigravity, restart a watcher that stopped unexpectedly, wake the PC for a reset, sleep or shut down after chosen tasks, another Python version, and a weekly check for updates.
- **From elsewhere:** notices to a phone or inbox, the status server, the Telegram commands, your other PCs, and the compatibility report.

The others wait for a measurement of Antigravity; [EDITIONS.md](EDITIONS.md) says for each one what has to be measured. They follow in later releases, only where the measurement passes. The standard edition gets fixes in this release: to its recoveries, its installer, the panel in Antigravity and every translation.

---

## v0.1.3 — Recovery after an edited message ✅

One fault of every version so far, and nothing new: once an earlier message of a conversation had been edited or retried, none of its later stops was taken up. Found and fixed by a user of the app.

---

## v0.1.4 — The right quota for every stop ✅

Two faults and nothing new: a stop on a conversation's first message, or just after another model was picked, was not counted on the quota of the model that stopped; and an Orchestrator was offered as the other model to go on with. Found and fixed by a user of the app.

---

## v0.1.5 — The move to Rust

The core moves to Rust, as Codex Auto Resume's own Rust line does. It starts only after that line has been ported and optimized in its own project; this project then follows that work.

---

## Later

- Other operating systems than Windows, separately, after the Windows app.
