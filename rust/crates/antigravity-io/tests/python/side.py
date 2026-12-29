"""The published Python program's own functions as one side of the protocol, over folders the test made.

`side.py <reference> relay <root> <counter.exe> <stop file>` or `side.py <reference> watch <root> <out> <first> <count> <most ms>`.
Run with `python -I -B`: nothing is written beside the reference. The app around the relay, the store and the summaries are
replaced; taking, marking, starting, answering, waiting and withdrawing are the published code."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import importlib.util
import os
from pathlib import Path
import sys
import threading
import time

reference, role, root = Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3])
# Set before the import: every default then points into the test's own folder.
os.environ["ANTIGRAVITY_AUTO_RESUME_HOME"] = str(root)
os.environ["ANTIGRAVITY_HOME"] = str(root / "desktop")
os.environ["USERPROFILE"] = os.environ["HOME"] = str(root)
sys.path.insert(0, str(reference / "src"))
from antigravity_auto_resume.antigravity import relay  # noqa: E402

CONVERSATION = "0a1b2c3d-0001-4000-8000-000000000001"
CLAIMED = 1767225000.25


def run_relay(counter, stop_file):
    path = reference / "antigravity-plugin" / "sidecars" / "relay" / "run_relay.py"
    spec = importlib.util.spec_from_file_location("published_relay", path)
    worker = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(worker)
    worker.desktop_liveness = lambda: lambda: True
    relay.conversation_is_idle = lambda *_: True

    class Relay(worker.Relay):
        def _plugin_enabled(self):
            return True

        @contextmanager
        def _permit(self, request):
            key = request["text"].rpartition(":")[2].rstrip("]")
            with self._attempt(key, CLAIMED) as problem:
                yield problem

    stop = threading.Event()
    command = (counter, str(root / "starts"), "0", "0")
    one = Relay(relay, relay.relay_root(root), command, stop)

    def ends():
        while not os.path.exists(stop_file):
            time.sleep(0.02)
        stop.set()

    threading.Thread(target=ends, daemon=True).start()
    one.serve("0.1.4")


def watch(out, first, count, most):
    def running():
        while (identity := relay.relay_status(home=root)[1]) is None:
            time.sleep(0.05)
        return identity

    def one(number):
        marker = f"[antigravity-auto-resume:{number:016x}]"
        text = f'Go on with "this", %PATH% & \uacc4\uc18d \U0001f680\\\n\n{marker}'
        any_ = number * 2654435761
        wait = (most - any_ % 250 if number % 2 else any_ % 250) / 1000
        end = relay.request_send(CONVERSATION, text, timeout=wait, home=root, app_identity=running(),
                                 target_home=root / "desktop")
        return f"- {marker} {end}\n"

    with ThreadPoolExecutor(4) as pool, open(out, "w", encoding="utf-8") as stream:
        stream.writelines(pool.map(one, range(first, first + count)))


if role == "relay":
    run_relay(*sys.argv[4:])
else:
    watch(sys.argv[4], *map(int, sys.argv[5:]))
