"""Synthetic fixtures for the relay, CLI, listing and readiness modules, from the published Python implementation.

Run: python -B export2.py [group ...], PYTHONPATH = the reference's src and advanced/src. Every call that would read a
file, write one, open a database or start a program is replaced here by a value made in this script.
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import export2_cli
import export2_forbidden
import export2_listing
import export2_readiness
import export2_relay

GROUPS = {"relay": export2_relay.run, "cli": export2_cli.run, "listing": export2_listing.run,
          "readiness": export2_readiness.run, "forbidden": export2_forbidden.run}

if __name__ == "__main__":
    for name in sys.argv[1:] or GROUPS:
        GROUPS[name]()
