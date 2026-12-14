# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""This PC's own compatibility report (v0.6.19), kept by the advanced edition: written on request from the
product's own records, whole with its SHA-256, and sent nowhere.

The standard edition no longer offers it. It was the Dashboard's "Compatibility report from this PC..." and the
diagnostics export's `compatibility_report`, both of which counted this PC's records by Codex version; with the
Codex Compatibility Registry gone from the standard edition there is no Codex version to count them by there. What
stays is the code the advanced edition's report, which a person can send (report/), reads and counts with:

    reading    the files read for it, read-only: the state, the logs and the watcher's own report
    evidence   what those records say, counted as codex-compat-reporter counts them: pure
    document   the file: every version's body in an envelope that names nobody, and the self-check
               every report passes before it is shown or exported

The advanced edition's report adds its spend ledger, Codex's history for the progress counts, a GitHub login and a
send of its own.
"""


def write(paths, *, now=None, view=None) -> dict:
    """The report for the installation at `paths`, as document.written gives it, or {"refusal": code} when the
    records cannot be read or the report would be more than a report holds."""
    from . import document, reading
    try:
        made = document.assemble(reading.read_all(paths, view=view), now=now)
    except (reading.ReadRefused, document.DocumentRefused) as refused:
        return {"refusal": str(refused.code)}
    return document.written(made)
