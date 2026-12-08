# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""The advanced edition's own code: the standard edition is everything else.

Core takes this package only from beside itself, in the same `src` directory as
`antigravity_auto_resume` (antigravity_auto_resume/edition.py), and reaches it only through `plug.py`, the
one module it imports from here. Every capability plugs in there, off until a person turns it
on in the Dashboard after reading what it does. There is none yet: v0.6.11-alpha builds the
edition and nothing the edition can do, so its plug answers every decision as the standard
edition's does.

    plug         the hooks core calls, each handed to the runtime
    runtime      the registry's capabilities, asked in the state each one is in
    registry     what a capability is: its points, statement revision, departures, ceilings
    statement    the five fields a person reads, in every language (locales/)
    standards    the ids a capability may depart from
    arming       who turns a capability on and off, and the tripwires
    policy       what an administrator's policy keys allow, read only
    ledger       the one claim, counted across both editions' records and paid for (P11)
    surfaces     the badge, the Dashboard's bridge commands and a model's MCP tools (P10)
    measure      the harness a person runs by hand: what a capability needs a live machine to prove
    evidence     one content-free record per measurement, in docs/evidence/live/
    report/      the compatibility report: this PC's records, read-only, counted as the reporter counts them
    codex/       the App Server methods that live only here, and the one-turn session for them
    state/       config/advanced/advanced.sqlite, the edition's one file of state
    credentials  where a secret would go: Windows Credential Manager, and nowhere else
    vocabulary   every word the rest of it stores, journals or answers with

In the repository this lives under `advanced/`, outside every tree the standard build copies
(build/make_release.py, APP_TREES), so the standard archive has no way to hold it; only the
advanced build adds it, at payload/app/src. Every shipped file under `advanced/` carries the
line at the top of this one, so an audit of the standard archive can look for it.

Nothing is imported here. Importing the package runs this file, and core does that before it
knows whether it will take the plug.
"""
