# Live acceptance evidence

One JSON file per step of [`docs/LIVE_ACCEPTANCE.md`](../../LIVE_ACCEPTANCE.md), written
by the person who ran that step on a real Windows machine against a real Antigravity
Desktop installation, using format tag `antigravity-auto-resume-live-acceptance/1`.
Measurement records written by the harness (such as `measurement-am8.json`, format
`antigravity-auto-resume-measurement/1`) live alongside them and are held to the same
content rules without counting towards release acceptance.

Validate everything in this folder with:

```powershell
python scripts/live_evidence.py docs/evidence/live
```

**This directory holding no acceptance step files means nothing has been accepted yet.**
`example.json` is an example of the schema and counts towards no step. The validator exits
2 rather than 0 when no step has been recorded and passed.

What may never appear in any file here: a raw conversation, error or interruption id (use
the aliases the diagnostics export produces), a delivery marker hex token or digest, a
file-system path, a Windows user name, an e-mail address, or anything a conversation said
— no prompt, no reply, no title, no workspace. Only JSON files are accepted; screenshots
of a real Antigravity window are refused.
