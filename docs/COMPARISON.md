# Why this project stays small

There are other projects that continue Google Antigravity work after a quota stop, and some of them
do more than this one. This file says what they say about themselves, how this project differs, and
which of their choices it refuses on purpose. It is here because a reader deciding between them
deserves an accurate map.

The projects below were read on 2026-12-11, from their READMEs and design notes only: nothing was
downloaded or run. Each line says what that project says about itself, not what was observed of it.

<!-- TODO(port): re-read every project in the table below before the first final release, and update the
date above (plans/TARGET.md "Existing public projects by others" holds them as leads, not facts). -->

The product comes in two editions, built from one repository. The first release publishes the
**standard** edition alone, and every *this project* below means it. The **advanced** edition adds
capabilities the standard one refuses, each off until a person turns it on; which of them exist for
Antigravity is not settled yet: the advanced edition is planned for v0.1.1 ([roadmap](ROADMAP.md)), and v0.6.26's
advanced capabilities were all Codex's, so "Rejected" below has no advanced column until it has capabilities of its own.

## Others in the same space

None of them changed what this project builds. Two of them answer the same need in a way this
project has ruled out, which is worth being explicit about rather than quiet about.

| Project | What it is | How it differs from this one |
| --- | --- | --- |
| [`Vadson159/Antigravity_Auto-Resume`](https://github.com/Vadson159/Antigravity_Auto-Resume) | A Node plugin for the Antigravity 2.0 app: a resident sidecar that schedules continuations and sends them with the app's `agentapi send-message`, for background tabs and conversations in other projects too | The closest to this one, and the same send route: a sidecar the app runs, packaged as an Antigravity plugin. It reads the remaining quota from inside its sidecar through the app's language server, and parses the reset time from error text; it also offers an optional in-chat check box through the app's DevTools port. This project uses that token for nothing but the one send, reads the reset time only from the app's own quota-stop record, and never opens a DevTools port |
| [`ZhangShuo-Master/Agent-auto-resume-windows`](https://github.com/ZhangShuo-Master/Agent-auto-resume-windows) | A Python resumer for the Antigravity 2.0 app and `agy` on Windows | Reaches desktop conversations through the language server's undocumented interface, with the security token it reads from a file in the app's data folder, and continues `agy`'s own conversations through `agy`. This project never reads that token or that file, never calls a private interface and never runs `agy` to reach a conversation |
| [`saaranshM/unsnooze`](https://github.com/saaranshM/unsnooze) | A cross-platform resumer for many agents across tmux, Zellij and VS Code, `agy` among them | Covers the `agy` CLI, not desktop conversations. It resumes by typing into a live terminal pane, or by starting `agy` on the conversation. This project does not simulate input anywhere and continues a desktop conversation through the app's own command |
| [`hudiohizari/antigravity-switcher`](https://github.com/hudiohizari/antigravity-switcher) | Account rotation across the Antigravity app, IDE and CLI, re-sending prompts after a restart | Its purpose is to get around a quota by switching accounts, and it stores accounts and tokens. This project does neither (see *Rejected*) |
| [`Caui5/Quota-Prism`](https://github.com/Caui5/Quota-Prism) | Quota tracking and continuation for `agy`, through the CLI's quota interface | The CLI rather than the desktop app; its README says the full cycle has not been tested end to end |
| [`ziffan/auto-continue-cli-agent`](https://github.com/ziffan/auto-continue-cli-agent) | A CLI supervisor that continues `agy` sessions (archived) | The CLI rather than the desktop app, and no longer maintained |

Different architecture is not worse architecture. Reading the quota through the app's own
interface, rotating accounts or typing into a terminal pane each buys real capability this project
does not have; each is the wrong trade *here* because this project's promise is narrower. If what
you want is maximum recovery, `agy` conversations in a terminal, or a platform other than Windows,
one of the others will suit you better.

Where one of them uses the same route as this one - a sidecar of an Antigravity plugin calling the
app's `agentapi send-message` - the route was measured on its own on a throwaway conversation before
this project used it, and what it does was decided from that measurement rather than from another
project's description.

## The two goals

| | the others, as they describe themselves | this project |
| --- | --- | --- |
| How it sends | a plugin sidecar's `agentapi send-message`, the language server's private interface, typed input into a terminal pane, or `agy` | one message, through this product's own plugin relay, which Antigravity starts and stops |
| Where the reset time comes from | the language server's quota summary, `agy`'s quota output, or the error's text | the app's own quota-reached record, read from its local data; the "0% left" display is not a stop. A temporary stop also waits for a live, read-only `agy usage --json` reading of its pool |
| What it reads or changes of the app's | for some, the app's security token, its private interface, a DevTools port or stored accounts | Antigravity's local records, read-only, and its own plugin folder |
| What it acts on | quota stops, and in some, a wider set | only the stops it can name - the quota stop, and a rate limit, server error or timeout the app has finished retrying - in the exact conversation by its UUID, whether or not it is open in the app's view, only when it is fully idle |

Neither column is a criticism. Doing more is a reasonable choice for a tool whose goal is to
recover as much as possible. It is the wrong choice for this one, whose promise is narrower and,
because of that, easier to trust: **it acts only on stops it can name.**

## Feature by feature

### Kept — what every resumer in this space needs

| Idea | How it exists here |
| --- | --- |
| A **named stop**, not a "did it fail" boolean | The app's own quota-reached error record, read from Antigravity's local data, with the reset time it carries |
| **Two quota pools, kept apart** | Antigravity counts Gemini models and Claude/GPT models in separate pools. Each conversation's pool is recorded, and a conversation stopped by one pool is never continued because the other pool is free |
| A **retry budget** so a chain cannot run forever | `max_recovery_attempts`, user-configurable, default 4 |
| A **no-progress limit**, separate from the retry budget | `max_no_progress`, default 3; carried across interruptions in the same conversation |
| **Per-conversation recovery state**, so one stuck conversation cannot block another | A per-conversation switch and per-interruption records in SQLite |
| **Progress correlation** — a later unrelated success must not mark a retry as recovered | Delivery is proven only by this record's own marker, `[antigravity-auto-resume:<16 hex>]`, in a new user turn of that exact conversation |
| **A live countdown per pending recovery** | The Dashboard's Pending page and the notification-area tooltip count down to each record's next check |
| **A persistent pause switch** | One global pause, which the watcher honours before every send |
| **A per-task switch** | **Auto-resume**, in the notification-area popup and on the Dashboard's Pending page, for each task that is already waiting, bound to that task's interruption and conversation ids |
| **A self-contained Windows installer**, no runtime prerequisite | The release carries its own Python; no administrator rights |

### Rejected — a deliberate choice, not an omission

The standard edition keeps every one of these. Its rules are listed by id in
[STANDARDS.md](STANDARDS.md), and [EDITIONS.md](EDITIONS.md) says what each edition is.

| Feature | Why the standard edition refuses it |
| --- | --- |
| **Retrying failures it cannot name** | The single line that defines this project. A stop it cannot name is a stop it does not act on |
| **Retrying sign-in failures** | A sign-in failure needs a person. Retrying it can only burn attempts or lock an account |
| **Reading the app's token or calling its private interfaces** - the language server's own RPC, the quota summary behind it | Reading a credential is outside what this product may do, and an undocumented interface can change under it without notice. The relay hands the app's own environment to the one command it runs and uses it for nothing else |
| **Spending AI credits** | The product sends a quota stop's continuation only after the reset written in the stop, and a temporary stop's only when a live reading shows quota left, so the turn it starts uses quota. Credit and spend-cap errors are never continued. With AI credit overages on, Antigravity does not stop at a quota at all, so there is nothing to resume |
| **Switching a conversation's model or pool** to get around a stop | The conversation continues on the model it already uses, or not at all |
| **Rotating accounts**, or switching automatically when a quota hits | Its purpose is to evade a quota |
| **Priming a quota window**, or keep-alive messages | A message whose only purpose is to start, align or keep a quota window shapes the service's limits instead of doing the person's work |
| **Starting Antigravity, or running `agy` to send or start a turn** to reach a conversation while the app is closed | The relay exists only while the app runs, and the product never starts the app. A conversation whose reset has passed waits for the app |
| **Sending into a conversation that is running a turn** | A turn in progress is the person's or the agent's; a message dropped into it changes work nobody asked to change |
| **Dispatching several due tasks at once** | Sequential dispatch under one lock is what makes the no-duplicate-send argument short enough to check |
| **Re-sending a continuation whose delivery is uncertain** | A send that may have arrived is never sent again; it is recorded as uncertain |
| **Patching Antigravity, UI automation or code injection** - clicking a button, a DevTools port, a patched app | The product reads the app's local records and sends through its own plugin, and nothing else |
| **Answering approval or permission prompts automatically** | Granting one unattended takes away the person's own safety decision |

### Deferred — reasonable, not now

| Feature | Condition |
| --- | --- |
| **A control inside Antigravity's own quota notice** | Only through a supported place for a plugin's control, if Antigravity offers one, which has not been measured; injecting into the app is rejected above. Until then the control is a Windows notification, the popup and the Dashboard ([PLUGIN.md](PLUGIN.md)) |
| **Conversations of the `agy` command line** | Not decided. Only the desktop app's relay route has been measured, and the product never reads `agy`'s own conversation store |

## The line that decides

> Keep the recovery engine small, local, conservative, and fail-closed; expand recovery only for
> clearly classified stops, and improve installation and control without turning the project into a
> second management application.

When a proposed feature would make the runtime do more rather than make the tool easier to install,
understand or trust, it belongs in another project, not this one. The Dashboard, the popup, the
notices and the languages change how the product is *configured and explained*, and not one of them
can recover anything; the classifier, the checks and the one watcher allowed to ask the relay to send
are the same whichever of them you use.

This is the standard edition's line, and it keeps it. The advanced edition exists so that a person
who wants more can have it without the standard edition's code holding any of it: its capabilities
are left out of the standard archive, and `build/edition_audit.py` proves from the archives' own
bytes, in every release build, that none of them is there.
