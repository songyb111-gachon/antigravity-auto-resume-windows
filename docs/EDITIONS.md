# The two editions

Antigravity Auto Resume is built as two editions, from one repository, with one version: the
**standard** edition and the **advanced** edition. **The releases so far carry the standard edition
only**; the advanced edition is planned for v0.1.2 ([roadmap](ROADMAP.md)), once each of its capabilities has been
judged again for Google Antigravity. This page says what each edition is, what each of the advanced edition's capabilities
would do and where it stands, how to choose and switch between them, and what comes next. The rules
both editions are held to are listed by id in [STANDARDS.md](STANDARDS.md); where this page names
one, it says in a few words what it is.

## The standard edition

The standard edition is the product as it is, plus only what keeps every standard in families 0
and A to J ([0.1](STANDARDS.md#0-the-edition-boundary)). What a release adds to it keeps them too:
each addition is off, or does what the release before it did, until you change it, and nothing it
already did is loosened (0.2). Among what it keeps:

- it sends a continuation through one channel only, the send relay of this product's own Antigravity
  plugin, to one conversation named by its exact id, and ends it with a marker by which it proves the
  continuation arrived: the marker has to appear in a new message of that very conversation, read from
  the conversation's own record on this PC (A2, A3, A4);
- it never sends again when the first continuation may already have been delivered (A6);
- it sends only while the Antigravity desktop app is running, only into a conversation that is
  fully idle, a quota stop only after the reset time written in the stop itself has passed, and a
  temporary stop (a rate limit, a server error, a timeout) only after Antigravity has stopped
  retrying it and a live quota reading shows quota left (A11);
- it never starts Antigravity, and never runs `agy` to send or start a turn: the one `agy` command it
  runs is `agy usage --json`, hidden, to read the quota; the relay is started and stopped by
  Antigravity, not by this product (C4, F8, F14);
- it never spends AI credits on its own, never continues a conversation because the *other* quota
  pool is free, and never switches a conversation's model;
- it never retries a failure it cannot name, nor one a person must handle: AI credits or a spending
  cap, account verification or the Terms of Service, an expired sign-in (0.5);
- it recovers conversations of the Antigravity desktop app only; `agy` CLI conversations belong to
  the advanced edition.

It holds none of the advanced edition's code. Its archive and its setup program are built from
trees that do not include `advanced/`, and `build/edition_audit.py` proves from their own bytes, in
every release build, that nothing of the advanced edition is in them ([K1](STANDARDS.md#k-the-advanced-editions-own-rules)).
Everything the [guide](GUIDE.md) describes is the standard edition, and it is the edition the first
release carries.

## The advanced edition

**Not released yet.** The releases so far carry the standard edition only. The advanced edition
is planned for v0.1.2, once each of its capabilities has been judged again for Antigravity: most of the capabilities
below were built around another agent tool's own interfaces, and none is offered until it has a route
in Antigravity that was measured on this kind of PC ([Its capabilities](#its-capabilities-and-where-each-stands)
says where each stands). What follows is how the edition works, and keeps working, when it is
released: these rules are the edition's own standards (family K), and they do not change with the
target.

The advanced edition is the standard edition plus capabilities that each depart, on purpose, from
at least one of those standards, and say which (K4). A capability that kept every standard would
belong in the standard edition instead. Until you turn one on or have one watched, the advanced
edition does what the standard edition does; its plugin's name carries the word *Advanced*.

**Everything is off until you turn it on, one at a time, in the Dashboard.** Every capability
starts off, and installing the edition, or switching to it, turns every one off - except installing it
again over what its own uninstall kept, which, like an update, keeps every choice (K2). The Dashboard has
one more page in this edition, **Advanced features**, the last tab after Settings. Choose a
capability there and read its statement: what it does, what the standard edition does instead,
which standards it departs from, what can go wrong and how to stop it, and any warnings it carries
now. **Turn on** asks once more, with the statement and every warning in front of you; saying yes
confirms them, for the version of Antigravity shown. Its dialog also carries a *Keep it on* check box,
ticked unless you untick it (below). **Watch first** instead has it asked wherever it
would act, and note what it would have done, while it does nothing. What it would have done is
counted on its page, under its other cards, for the last 30 days: each answer in words, once for
each recovery it would have acted on, how many times and when last; a diagnostics export you ask
for includes the same. A capability that acts on what you set up for it - a message at a reset, a
conversation kept going, a queued message - can be set up while it is watched as well: what it would
have sent, and when, is counted there, nothing is sent or read for it, and turning it on keeps what you
set up. If anything changed while you
were reading, the page reads it again and asks again with what holds now (K3); where it cannot read
it again, or your administrator's policy now refuses it, it says that nothing was turned on, and why.
The page reads the list again after everything you do there, and whenever the watcher says a
capability was turned on or off, here or anywhere else.

**What one needs, it turns on with it.** A capability can need another: Wrap up near a limit and Stop
near a limit both need the usage meter. Turning one on when what it needs is off asks once, with every
statement involved in front of you - its own, then each one it needs - and that one yes turns them all on;
if your administrator's policy refuses any of them, or any statement changed, nothing is turned on. Its
page says what it needs. Turning a needed one off turns off first what needs it, and the page names those
first. A capability whose need is no longer on - turned off, watched, refused by the policy, or failed here
- turns itself off, and says why (K3).

**Everywhere else, only off.** Nothing else - the notification-area icon, a card, the panel or the
plugin's MCP tools - can turn a capability on. The plugin's MCP server can list the capabilities and
turn one, or all of them, off, and no tool turns one on, whatever a client sends (K3). **Turn every
advanced feature off** on the page turns them all off at once.

**Pause stops everything.** While recovery is paused, no capability sends to Antigravity or starts
it, and none is asked anything except the status server and the Telegram control, which send nothing
to Antigravity and keep answering so a pause can be seen or lifted; a
conversation you switched off and a recovery you cancelled are never handed to one; and a pause
that arrives just before a send still stops it at the last moment. Every check a send passes, the
record that it was claimed and the last look before it stay the standard edition's (K5).

**Ceilings.** Each capability may send only so many times a day, in all and in any one
conversation, counted when the send is claimed. Over them stands one ceiling for all capabilities
together, 24 sends an hour - a send counts once, however many capabilities answered for it - which you can
lower on the page, as far as one an hour, and never raise past 24. The page shows a capability's own
ceilings beside its statement. Every send also counts against the standard edition's own limits for
the conversation: five in any 24 hours, at least 15 minutes apart (A20) - except where a capability's
statement says it departs from A20, and then only as far as it says.

**Two capabilities, one send.** Two capabilities may answer for the same send in ways that cannot go
together. Then the one asked later stands aside for that send - never the one already taken - and the
journal says so, on a line that names the capability it stood aside for and why, instead of recording
the send as acted. Each goes on serving its own cases.

**Warnings, not refusals.** A measurement a capability rests on that failed, or was never made for
your version of Antigravity, or an Antigravity version not known yet, is shown in its statement as a
warning. It does not stop you turning the capability on; turning it on confirms you read it (K6).

**Checked by a person first.** A check that a new version of Antigravity still offers what a
capability's route needs, run automatically when Antigravity is updated, is not built for Antigravity
yet. Until it is, a capability's statement names the Antigravity version its route was measured on,
and any other version carries the warning above.
The compatibility data that exists today (`data/antigravity_compat.json`) is about the Desktop's version alone and holds
no measurement records, so it gives such a check nothing to compare with.

**Tripwires.** A capability turns itself off when its statement gets a new revision; when a warning
you did not confirm says that what it stands on went wrong; when one of its parts fails; when a send
it made becomes one whose delivery cannot be proven; and, while it is on, when Antigravity is updated.
The page says so under the capability's state, and why. You can turn it on again, with its statement as
it then reads (K7). A continuation sent once more and then found twice turns off what sent it again:
Once more when unsure itself, or the *Also send again when unsure* of a capability kept on.

**Keep it on.** Turning a capability on keeps it on unless you choose otherwise: the dialog **Turn on** opens
has a *Keep it on* check box under its words, ticked unless you untick it, and what it turns on with the capability
follows the same choice. Unticked, the capability is turned on alone and turns itself off as above. Where its
own compatibility check failed on this PC, the check box is unticked and cannot be moved, and the capability is turned
on without it. On the capability's card, *Keep it on...* keeps on one that is on but not kept, or turns one on
and keeps it on, in the one confirmation turning it on asks - its warning, then its statement and what it needs - and is refused as
turning it on is, and also where its own compatibility check failed on this PC. Kept on is on: the list
and the page say *Keep it on* for it, and setting it to watch takes Keep it on away. Kept on, it does not
turn itself off for any of the tripwires above, nor for a new version of Antigravity:
the page notes the most serious of them under its state until you turn it on again; a part of it that
fails skips only that one recovery; and a send it made whose delivery cannot be proven is held, as the
standard edition holds one. An Antigravity version that cannot be read still holds
it back, its ceilings stay, and turning it off - on its page, anywhere else that offers it, or with every
advanced feature at once - always works and lets it turn itself off again. With it you can also choose *Also send again
when unsure*, after a warning of its own: such a send is then sent once more under the rules of Once
more when unsure below, so the capability departs from what that one departs from too, and only where
your administrator's policy allows Once more when unsure as well; a continuation sent again and found
twice turns that choice off, and the capability stays on. Every capability that sends offers Keep it on,
and only a person chooses it: with the check box when turning one on, or on that capability's card. One
already on without it stays so through an update until you choose it. The policy reads a kept-on
capability down as any other, by the capability's own id: no policy value reaches Keep it on alone (K8).

**Your administrator's policy.** Three values under `Software\Policies\AntigravityAutoResume`, in
`HKEY_LOCAL_MACHINE` or `HKEY_CURRENT_USER`, read and never written: `ForbidAdvanced` (nothing may be
on or watched), `AllowedCapabilities` (only the ids listed may be) and `ForceShadow` (watched, never
on). Both places count, together they are the stricter, and a value that cannot be read counts as
the strictest. The page says when one of them applies. Like the standard edition's policy keys,
they are what a cooperating installation obeys, not a lock (K6).

What the advanced edition keeps is its own: which capability is on, what each has spent and what it
did, the choices you made for a capability, the rules you wrote, which capability took up which
interruption, the samples of failures it could not classify, what it counted of the usage windows -
and, until each is sent, cancelled or ended, the words of a message you wrote for a reset - are kept in
`config/advanced/advanced.sqlite`, in fixed words, ids and numbers - never a word of an error or a
conversation, and of yours only the words of a message waiting to be sent - and nothing of it is written
into the standard edition's state. Its only network code is the courier, which runs only while a
capability that needs it is on: *Send notices to your phone or inbox*, *Show the service's status*,
*Read this PC's status from a browser or a script* or *Control recovery from Telegram* (below).
*Check for updates once a week* runs the installed `bootstrap.ps1 -CheckOnly` once a week (below). The archive carries the code and skills of the capabilities the edition offers.

Two capabilities store secrets: *Send notices to your phone or inbox* keeps the addresses, tokens and passwords
you type for it, and *Read this PC's status from a browser or a script* the token it makes, in Windows' Credential
Manager, under names of their own, and never in its database, a settings file or a log. Nothing of
Antigravity's sign-in is ever read, copied or kept, and no token Antigravity holds.

## Its capabilities, and where each stands

The advanced edition is built from the fifty-two capabilities below; one of them, *Run on another
Python version*, only an installed copy has. The releases so far offer none of them. Each section says in a
few words what the capability does, then where it stands for Antigravity:

- **Offered** - built for Antigravity; it comes with the advanced edition's first release, v0.1.2, off until you
  turn it on;
- **Being built** - its route was measured, and it is on the way;
- **Being judged again** - it does not rest on how the agent tool behaves (the watcher, this PC,
  notices, your own messages), so it may come back much as it was, once it is judged again;
- **Waits for a measurement** - it rests on something Antigravity has to be seen to do first, and
  nothing of it is built until that is measured (a failed measurement narrows its route, and is said
  here);
- **Not carried over** - it is not needed, because the standard edition already does it.

Capabilities that are on at the same time work together: each does what it says with the others on, and where one
changes what another does, the card of the one that is on says so.

### Start with Antigravity

**What it does.** Starts the watcher when the agent tool starts this product's plugin, if recovery is
not paused, no watcher is running and no installation is in progress, so that the watcher runs without
start at sign-in. It starts this installation's own launcher and nothing else, and sends nothing itself.
**Where it stands.** Offered. Antigravity starts the plugin's server a few seconds after it opens,
and the server starts the watcher as a program of its own, so it keeps running after Antigravity
closes. A watcher you stopped yourself stays stopped until Antigravity is started again.

### Restart the watcher if it stops unexpectedly

**What it does.** The watcher's launcher stays running beside the watcher. When the watcher stops
unexpectedly - not stopped by you, by an update or the uninstaller, by the memory guard, or because
another watcher already runs for this installation - the launcher starts it again five seconds later, at
most three times an hour, and after that leaves it stopped and says so in one notification.
**Where it stands.** Offered.

### Wake this PC for a reset

**What it does.** When a usage limit or a message of your own waits for a reset, it sets a wake timer for
that time, less the minutes you choose, so a PC asleep wakes and the watcher looks at once. It does so
only where Windows' **Allow wake timers** already allows it; the product reads that setting and never
changes it.
**Where it stands.** Offered. It wakes for the earliest reset anything waits for, and only for that:
no early look and no short retry sets a timer. Whether a PC woken this way lets Antigravity, and its
relay, send at once is not measured yet; some PCs that sleep the modern way do not wake for such a
timer at all.

### Marker-free continuation

**What it does.** Sends each continuation without the marker the standard edition ends it with, proving
its arrival another way.
**Where it stands.** Waits for a measurement. In Antigravity the one proof of delivery measured so far is
the marker in a new message of that exact conversation; a send that proves its arrival without it has not
been found.

### Continue inside the turn

**What it does.** Continues a failed turn from inside the agent tool, through a hook the tool runs after
a turn, instead of with a new message.
**Where it stands.** Waits for a measurement: whether Antigravity runs a plugin's hook after a failed turn,
and carries out its answer, is not measured.

### Goal continuation

**What it does.** For a usage limit only: sets a goal the limit paused active again, so that the agent
tool carries it on, instead of sending a continuation. It never creates a goal and never reads or changes
what the goal says.
**Where it stands.** Waits for a measurement: an Antigravity equivalent is not known.

### Short retries when the service is at capacity

**What it does.** When the service says it is at capacity, tries again sooner and more often than the
standard edition does, for as long as you choose, on a budget of its own (it departs from A20).
**Where it stands.** Offered. It acts on the two failure reasons by which Antigravity says it is at
capacity, and on no other error; the waits the server names are kept. The reasons are read from the
conversation's own record; a real failure at capacity has not been watched being recovered.

### Compact a full conversation, then continue

**What it does.** When a turn fails because the conversation is longer than its model's context window,
the conversation is compacted and then continued once.
**Where it stands.** Waits for a measurement: how Antigravity records such a failure, and how a
conversation is compacted in it, is not measured.

### Use the default model when one is at capacity

**What it does.** When a turn keeps failing because its model is at capacity, runs the next turn on the
default model instead, then puts the conversation's own model back.
**Where it stands.** Waits for a measurement: whether one message into a conversation can name
another model, and what the conversation does with it afterwards. The standard edition never
switches a conversation's model.

### Rules for error codes

**What it does.** Lets you write up to ten rules, each naming one of the agent tool's own error codes
and the kind of temporary failure to treat it as. A rule applies only to a failure the program could
not classify, and a code whose name speaks of a policy, budget, quota, permission or sign-in can never
be a rule.
**Where it stands.** Waits for a measurement: the error codes Antigravity records beside a failed turn
are not measured, apart from the quota stop's.

### Retry failures it cannot name

**What it does.** When a turn fails with an error the program cannot classify, continues the
conversation anyway, on a budget of its own, and keeps a sample of the failure - never a word of it
(it departs from 0.5).
**Where it stands.** Waits for a measurement, as the rules above do.

### Retry when the agent gave up

**What it does.** When the agent tool ended a turn after its own retries failed, during an outage,
continues the conversation once the service has had time to recover, at most twice a task.
**Where it stands.** Waits for a measurement: how Antigravity records a turn it gave up on is not
measured.

### Retry a sign-in failure after proof

**What it does.** When a turn fails because the agent tool was not signed in, waits and continues the
conversation once, and only when a usage read shows the sign-in works again. It never reads or changes
the sign-in or any token. A permission refusal is never retried.
**Where it stands.** Waits for a measurement: how Antigravity records a sign-in failure, and a usage read
that proves the sign-in works, are not measured.

### Notice a usage limit that lifts early

**What it does.** While a conversation waits for a usage limit to reset, reads usage every few minutes,
and when two reads at least five minutes apart both say it is available, continues the waiting
conversations before the reset time the stop gave. It only reads: it never sends anything to start a
usage window or keep one open.
**Where it stands.** Offered. It reads through `agy usage --json`, each quota pool on its own, and
needs both the five-hour and the weekly window to say yes; a conversation never goes on because the
other pool is free. The recoveries of the same pool that were not looked at early go on with it.

### Continue with another model when a limit is reached

**What it does.** Antigravity counts two quotas apart: Gemini's, and the one Claude and GPT share. When a
conversation stops because one is used up and the other still has enough left, continues that conversation at
once, one time, with the model you picked for the other quota (it departs from A12, A32, A33 and C9). You pick a
model for each way round, with its effort, from the ones Antigravity offers, and how much must be left in the
other quota's two windows (10% by default). Once the first quota is back, its next continuation of that
conversation goes back to the first model, or stays if you chose that; a model you picked in Antigravity since
then is left alone. With both quotas used up it waits for the one that resets first.
**Where it stands.** Offered. Measured on Antigravity 2.42.0 on 2026-12-25: the conversation kept its history both
ways, and Antigravity's own model picker follows the switch, so what you type there goes to that model too.
Antigravity does not refuse a model it does not know, it answers with another one: so a model is sent only while
`agy models` lists it, and if another one answers all the same, the capability turns itself off. A stop of the
Claude and GPT quota has not been seen yet.

### Once more when unsure

**What it does.** When it cannot be proven that a continuation arrived, sends it once more, with the same
marker, between 15 minutes and 6 hours after the first, and only if nothing shows the first arrived; a
continuation is sent again at most once (it departs from A6, which the standard edition keeps: an
uncertain send there is never sent again).
**Where it stands.** Waits for a measurement: what in Antigravity's records proves that a send which was
never confirmed did not land is not measured.

### Send now

**What it does.** Lists the recoveries waiting now, each with *Send now...*. For the one you choose, the
watcher sends its continuation at its next look instead of when its schedule says - never before a usage
reset, and never past a limit your administrator set.
**Where it stands.** Offered. It never sends before the reset time the stop gave, so that the turn
draws on the refreshed quota and never on AI credits.

### Open Antigravity on a notice

**What it does.** Makes a click on a notice about one conversation show that conversation in the agent
tool's app, instead of opening a page of the Dashboard.
**Where it stands.** Waits for a measurement: a link that opens one exact Antigravity conversation is not
measured.

### Send notices to your phone or inbox

**What it does.** When the watcher shows one of the notices you pick - a usage limit detected, a recovery
done or failed, a conversation that needs you, the watcher stopped or restarted, an update offered - it
also sends a short message to the services you set up: an ntfy topic, a webhook, a Telegram bot or an
e-mail address over SMTP. The message says what happened, the task's place in Pending, the failure's
category word and the time - never a conversation's title or words.
**Where it stands.** Offered.

### Show the service's status

**What it does.** While a recovery waits for a usage limit or a connection failure, reads the service's
public status page every so often and, while it reports degraded service or an outage, says so in one line
on the Overview. The line never decides anything.
**Where it stands.** Not offered: Google publishes no status page that covers Antigravity (looked for on
2026-12-20). It follows if one appears.

### See your other PCs

**What it does.** This PC writes its status every 5 minutes, as one small file, into a folder you keep in
sync with a tool of your own, and the Overview lists the files your other PCs put there. This program
never contacts another PC: whatever moves the file is your tool.
**Where it stands.** Offered. What it writes is the standard edition's status file, with the name you give this PC: no
conversation's id or title. A folder inside Antigravity's data or this product's is refused, and so is a link.
No sync tool and no second PC has been tried with it yet.

### Read this PC's status from a browser or a script

**What it does.** A small server runs beside the watcher, on this PC alone (127.0.0.1), and answers what
the status file holds - whether the watcher runs, how many recoveries wait, the next check - to a request
that carries the token it makes.
**Where it stands.** Offered. The waiting recoveries are listed as task 1, task 2 and so on, never by name.

### Let whoever holds the token pause and cancel

**What it does.** With the status server on, whoever holds the token can also pause recovery and cancel
one waiting recovery; there is no way to resume from outside.
**Where it stands.** Offered.

### Open the status server to your local network

**What it does.** With the status server on, it answers on every network this PC is on, so another device
can read it with the token. This product never changes a firewall rule.
**Where it stands.** Offered. It has not been tried from another device yet.

### Control recovery from Telegram

**What it does.** The Telegram bot you paired for notices also takes commands from that one chat: the
status, the list of waiting recoveries, cancel one, pause.
**Where it stands.** Offered. Its answers carry task numbers and state words alone. It has not been tried with the
real Telegram service yet.

### Let Telegram continue a held recovery and lift a pause

**What it does.** With the Telegram control on, the paired chat may also let one held recovery go on, and
lift a pause. Neither sends anything itself: the watcher still checks everything before it sends.
**Where it stands.** Offered, with the same thing left to try.

### Use a reset credit at the limit you pick

**What it does.** At a usage limit you pick, spends one of the account's reset credits, so a waiting
recovery can go on.
**Where it stands.** Waits for a measurement. A reset credit refills a usage limit at once; it is
not money. Whether one can be used from outside Antigravity's own window, and how many are left, is
not known. The standard edition never uses one.

### Send your own message when a limit resets

**What it does.** You write a message of your own for one conversation and pick the reset it goes at. At
that reset the watcher sends it once, exactly as you wrote it, with its marker, through every check a
continuation passes.
**Where it stands.** Offered. The resets are those of the two quota pools, each with a five-hour and
a weekly window, counted from `agy`'s usage. It goes through the send relay, into a conversation
with no turn running, in the place of the recovery waiting there for the same reset.

### Longer messages

**What it does.** An action: it lets a message you schedule or queue be longer than 2,000 characters, up
to the most one send can carry.
**Where it stands.** Waits for a measurement: the longest message the send relay carries is not measured.

### Several conversations at once

**What it does.** The standard edition sends one continuation at a time. With this on, a few
continuations wait for their answer at once, each in a conversation of its own - one conversation still
never has two on their way - while every check, every claim and the last look before each send still run
one at a time.
**Where it stands.** Waits for a measurement: whether the send relay carries several sends at once is not
measured.

### Queue for when a conversation is opened

**What it does.** Sends a continuation into a conversation the app does not have open, to be run when you
open it.
**Where it stands.** Not carried over: not needed. In Antigravity the standard edition already sends into
the exact conversation while the desktop app runs, whether or not the conversation is open in its view.

### Open a waiting conversation in Antigravity

**What it does.** Opens a conversation whose recovery waits only because the app does not have it open, so
that the next ordinary check can send.
**Where it stands.** Not carried over: not needed, for the same reason as the queue above.

### Run a conversation here while Antigravity is closed

**What it does.** When a recovery is due while the agent tool's app is closed, runs that one turn on this
PC instead, with the program's ordinary continuation, marker included.
**Where it stands.** Waits for a measurement. The standard edition never starts Antigravity and never runs
`agy`; and `agy` refused to continue a desktop conversation when it was measured, so a route for this is
not known.

### Recover `agy` CLI conversations

**What it does.** Also finds the usage-limit stops of conversations you run with Antigravity's `agy` CLI, in
a terminal or with `agy -p`. After the reset, once a live reading says the stopped model has quota again,
one hidden `agy` continues that same conversation once, with the same model and in the same folder. A
conversation still open in a terminal waits until you close it there. One you opened in the desktop app as
well is continued by neither route until you write in it there; from then on it is a desktop conversation.
The standard edition recovers desktop-app conversations only, and `agy` CLI conversations are the advanced
edition's by the maintainer's decision.
**What it costs.** The same quota, and at most the hours you choose for one run (1 by default, 12 at most).
Nobody can answer an approval request in a hidden run, so a tool that asks for one is refused there.
**Where it stands.** Offered. Where `agy` records a conversation and its stop, and one message into one exact
conversation, were measured on 2026-12-19 with `agy` 1.6.1; a message that was answered, once, by the model
asked for, on 2026-12-24. `agy` took the setting that keeps AI credits off for that run, and the turn came out
of the quota. What that setting does at an empty quota with AI credit overages on was not tried: nothing is
sent without a live reading that says quota is left.

### Continue a turn that ended with no reply

**What it does.** When a turn ended with no reply - judged only by the kinds of item the turn left, never
its words - sends one short continuation of its own, once per turn.
**Where it stands.** Waits for a measurement: how such a turn shows in Antigravity's records is not known.

### Tell a parent which of its subagents stopped

**What it does.** When a subagent of one of your conversations stops on a failure, tells the parent in
fixed words, one line for each subagent. Nothing is ever written to a subagent.
**Where it stands.** Waits for a measurement. The standard edition reads only top-level conversations;
how Antigravity records a subagent's stop is not measured.

### Keep a conversation going

**What it does.** For a conversation you pick, with a count of 1 to 10: when its latest turn ended well and
it has been idle for a minute, sends one continuation of its own, up to the count, and stops when a turn
made no progress or the plan is done.
**Where it stands.** Waits for a measurement: reading a turn's progress and its plan from Antigravity's
records is not measured.

### Queue messages for later

**What it does.** You queue messages of your own for one conversation - after the turn now running,
at a time you pick, or every day or week from a time - and they go in order, each once, exactly as
you wrote them, waiting while a turn is running there.
**Where it stands.** Offered. Text only: no way to send a picture through Antigravity has been
measured. A message never goes into a running turn; a recovery waiting in the same conversation goes
first.

### Steer the running turn

**What it does.** Adds a line you write to the turn that is running now, at once, not after the turn ends.
**Where it stands.** Waits for a measurement. The standard edition never sends into a conversation that is
running a turn; a way to add a line to a running Antigravity turn is not measured.

### Chat with a conversation in the Dashboard

**What it does.** A **Chat** page in the Dashboard reads a conversation's last turns and sends it a message
of yours, on this PC only.
**Where it stands.** Waits for a measurement: which of a conversation's turns the Dashboard may show from
Antigravity's records is not settled.

### Recover every conversation but the app's own

**What it does.** Takes up a failed turn in every conversation of the app except the ones the app makes for
itself.
**Where it stands.** Waits for a measurement: which conversations Antigravity makes for itself, and how they
are marked, is not measured.

### Usage meter

**What it does.** While the app runs, reads your usage every 5 to 60 minutes and shows it in the icon's
tooltip and the popup, with a warning when a window reaches the percentage you set.
**Where it stands.** Offered. It shows the Gemini pool and the one Claude and GPT share, each with
its own windows, read through `agy usage --json`; without `agy` it shows no reading.

### Wrap up near a limit

**What it does.** Needs the usage meter. When a window reaches the percentage you set, each conversation
with a turn running is sent one message asking it to finish the current step.
**Where it stands.** Waits for a measurement: the standard edition never sends into a conversation
that is running a turn, and whether a message put into one reaches that turn is not measured.

### Stop near a limit

**What it does.** Needs the usage meter. When a window reaches the stop percentage you set, this
product sends nothing more of its own into that quota pool until the window resets; the other pool
goes on, and so do a Send now and a message of your own.
**Where it stands.** Offered. It holds what this product itself would send; it does not stop a turn
that is already running, which waits for a measurement of a way to do that in Antigravity.

### Usage and token analytics

**What it does.** Needs the usage meter. Adds up the token counts of each model call by day for each
project - input, input read from the cache and output - and shows how fast each limit is being used. It
keeps counts only, never the text of a conversation. A subagent's tokens count for the conversation that
started it, and `agy` CLI conversations count while their recovery is on. The numbers can be saved as a
CSV file.
**Where it stands.** Offered. The counts were measured in `agy`'s conversations (2026-12-19) and in the
desktop app's (2026-12-24): one count for each model call, in the same fields. That a subagent's calls stand
only in its own file is still to be measured; the page says so.

### Sleep or shut down after tasks you pick

**What it does.** Its card lists your own conversations whose turn is running now. Pick one or more and a
power action - Sleep, Hibernate or Shut down, as Settings offers it - and it arms that power action once,
for when every task you picked has ended and nothing else waits or runs, after a warning you can stop.
**Where it stands.** Offered. A task cut off by a usage limit is recovered first, and it waits for
that task's real end.

### Start the 5-hour window early

**What it does.** When the 5-hour window is idle, sends one tiny request so that the window starts now and
its reset is fixed five hours later, at the times of day you pick.
**Where it stands.** Waits for a measurement and to be judged again: a request in Antigravity spends its
quota, and how an idle window shows is not measured.

### Continue with no words

**What it does.** When a conversation is run on this PC while the app is closed, starts its continuation
with no words at all, proving its arrival another way.
**Where it stands.** Waits for a measurement, as running a conversation here does.

### Check for updates once a week

**What it does.** At most once a week, while no recovery is waiting, being sent or being watched, runs the
same check the Dashboard's **Check for updates** runs, and shows one notification when a newer release is
there. The check refreshes Antigravity Desktop compatibility data. It offers the release for you to install.
**Where it stands.** Offered.

### Switch the Antigravity account

**What it does.** Shows which account the agent tool is signed in to, and signs out and in with another
account on your command.
**Where it stands.** Waits for a measurement. This product never reads, copies or keeps
Antigravity's sign-in or any token, and never runs `agy` beyond its read-only `agy usage --json`; a
switch needs a route that keeps to that.

### Switch to another saved account at a usage limit

**What it does.** At a usage limit, switches to another account you saved, so that the conversation goes on
under that account's limits.
**Where it stands.** Waits for the same measurement as the switch above.

### Run on another Python version

**What it does.** Lets this program run on another official Python from python.org instead of the one it
came with. Nothing is read from the network until you press a button.
**Where it stands.** Offered.

### Compatibility report

**What it does.** Writes a report from this PC's own records - counts, states and times for the
Antigravity version in use, with no conversation text, id or path - and, only when you start it and type `send`,
opens a public pull request with it through gh, the GitHub CLI you installed.
**Where it stands.** Offered. The report is the one the Diagnostics page writes, in the form the project takes.
No real one has been sent this way yet.

## Choosing an edition

- **Standard**, if you want every promise in [PRIVACY.md](PRIVACY.md) and [SECURITY.md](SECURITY.md)
  to hold in the code itself, not in a setting. It is the edition the first release carries.
- **Advanced**, once it is released, if you want one of the capabilities above and accept what its
  statement says. Until you turn one on or have one watched, it behaves as the standard edition.

Two editions installed side by side are not supported: one installation is one edition.

## Switching

Changing edition is a reinstall, never an update. Run the other edition's setup program, or its
archive's `Install.cmd`: the installer says which edition is installed, what the change keeps and
what it changes, and asks before it replaces anything: the setup program in its window, where *Change the
edition* has to be chosen before it will start, and `Install.cmd` with `Change the edition? [y/N]`, where
anything but yes changes nothing. With `-Silent` nobody can be asked, so nothing is changed and it ends with
exit code 14. From a command line, `scripts/bootstrap.ps1 -Edition Standard` or `-Edition
Advanced` chooses the edition, and over the other edition it needs `-Force` as well. The change keeps
your settings, your pause, everything waiting to resume and the sign-in choice, and every advanced
capability starts off (K2). An uninstall that keeps your data notes which edition it removed: the same
edition installed again afterwards is no change, and like an update it keeps what you turned on, what you
kept on and every choice; the advanced edition installed after the standard one was removed is a change,
and every advanced capability starts off.
The installer stops while Antigravity holds the relay, and Diagnostics reports a plugin copy that belongs to the other
edition. A change of edition with Antigravity running has not been tried on a real Desktop.

The Dashboard has a way too: **Install another version...** on the Diagnostics page lists every
released version of either edition, and a row of the other edition is a change of edition. Its
confirmation says what the change means, as the installer does - to the standard edition the advanced
features go, and their code with them; to the advanced edition every advanced feature starts off - and
it passes the change to that version's own installer only after the archive passed its checks. The
[guide](GUIDE.md#installing-another-version) says what else it asks and keeps.

## Updates and pre-releases

An update stays in the edition you have. **Check for updates** fetches the installed edition's
archive, and an archive of the other edition is refused. Like every download, the archive is checked
against the digest pinned for that edition and version in the installed copy's `scripts/release.json`
where there is one, and otherwise against the `.sha256` published beside it, as the [guide](GUIDE.md)
explains. A pre-release never has a pinned digest, so it is checked against its published checksum.
A pre-release it offers is your edition's too, and is installed only if you
say yes (C5, I12, K2). *Install another version...* offers the pre-releases of either edition as it
offers releases, and installs one only after you confirm it; an older one, or one of the other
edition, takes `-Force`, which the confirmation passes (I12).

## Verifying

Each release publishes, for each edition it carries, the archive and the setup program to install
from, each with its `.sha256` beside it, and one build attestation names them all.
`scripts/release.json` keeps a table of pinned digests for each edition.
[VERIFY.md](VERIFY.md) says how to check them, and how to rebuild either edition yourself.

## What comes next

The releases so far are the standard edition's. The advanced edition comes with v0.1.2, with the capabilities
marked *offered* above; those that wait for a measurement follow only once the measurement is made and passes
on this kind of PC. Recovering `agy` CLI conversations is the advanced edition's by the maintainer's decision. Each
capability is the advanced edition's alone, off until you turn it on, with a statement that names the standards it
departs from. This is a direction, not a promise; [ROADMAP.md](ROADMAP.md) has the whole list.
