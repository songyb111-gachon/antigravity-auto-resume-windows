"""A path Windows opens however long it is.

Windows opens a plain path of up to 259 characters, and a folder of up to 247, whatever the PC's long path setting is;
in its extended form (the prefix below) a path may be about 32,000 long. SQLite puts up to eight characters more behind a database's
name (`-journal`), so the extended form is used from 240 on. A shorter path is handed on as it is: nothing changes for it.
"""
from __future__ import annotations

import re

LONGEST_PLAIN = 239
_PREFIX = "\\\\?\\"


def extended(path) -> str:
    """`path` as text, in the extended form where it is absolute and longer than LONGEST_PLAIN. One that names `.` or
    `..` stays plain, since Windows resolves neither in that form."""
    text = str(path)
    if text.startswith(_PREFIX) or len(text.encode("utf-16-le", "surrogatepass")) // 2 <= LONGEST_PLAIN:
        return text
    parts = text.replace("/", "\\").split("\\")
    if "." in parts or ".." in parts:
        return text
    if parts[:2] == ["", ""]:                          # a share, server and folder
        return _PREFIX + "UNC\\" + "\\".join(part for part in parts if part)
    if re.fullmatch("[A-Za-z]:", parts[0]):
        return _PREFIX + "\\".join(part for part in parts if part)
    return text
