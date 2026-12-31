"""Windows argument escaping and prompt boundaries from the Codex reference."""
from pathlib import Path
import sys

root = Path(sys.argv[1])
sys.path[:0] = [str(root), str(root / 'advanced/src')]
from codex_auto_resume import continuation
from compact import save

rows = []
for arg in ('', 'abc', 'a b', 'a\tb', 'a\nb', 'a"', '\\"', 'a \\', 'abc\\', '😀', '中', 'a \\"'):
    rows.append(dict(arg=arg, units=continuation.command_line_units([arg])))
for char in ('x', '"', '😀', '中', '\\'):
    for count in (1, 1999, 2000, 2001, 16000, 16001, 29956, 29957, 29962, 29963):
        rows.append(dict(arg=char, count=count, units=continuation.command_line_units([char*count])))
for char, count in ((None, 0), ('', 0), (' ', 1), ('x\x00', 1), ('x\t', 1), ('-x', 1),
                    ('x', 1), ('x', 2000), ('x', 2001), ('x', 29956), ('x', 29957),
                    ('x', 29962), ('x', 29963), ('"', 16000), ('😀', 16000)):
    words = None if char is None else char * count
    try:
        continuation.validate_prompt(words)
        expected = 'accept'
    except continuation.PromptError as exc:
        expected = exc.code
    rows.append(dict(arg=char, count=count, expected=expected))
save('longtext', rows)
