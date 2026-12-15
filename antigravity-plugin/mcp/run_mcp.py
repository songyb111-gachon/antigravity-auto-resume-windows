"""Antigravity starts this for the plugin's tools and settings panel. The installed product holds everything it runs."""
from __future__ import annotations

import sys


def main(source: str, *arguments: str) -> int:
    # -I ignores PYTHONPATH. The rendered configuration names the product's installed app/src explicitly.
    sys.path.insert(0, source)
    from antigravity_auto_resume.mcpserver import main as serve

    return serve(list(arguments))


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
