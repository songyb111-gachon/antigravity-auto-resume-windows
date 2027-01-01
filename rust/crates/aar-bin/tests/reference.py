"""Give 0.1.4 the same empty process list and empty registrations as the debug build."""
import os
from pathlib import Path
import sys
import winreg


scratch = Path(__file__).resolve().parents[3] / "target/scratch"
if not Path.cwd().is_relative_to(scratch) or not Path(os.environ["USERPROFILE"]).is_relative_to(Path.cwd()):
    raise SystemExit("the reference requires a scratch profile")


def audit(event, args):
    if event in {"subprocess.Popen", "os.system", "os.startfile", "socket.connect"}:
        raise RuntimeError(event)
    if event.startswith("winreg.") and event not in {"winreg.OpenKey", "winreg.OpenKey/result"}:
        raise RuntimeError(event)


def missing(*args, **kwargs):
    raise FileNotFoundError()


sys.addaudithook(audit)
winreg.OpenKey = missing
winreg.OpenKeyEx = missing

from antigravity_auto_resume.win import kernel, sync
from antigravity_auto_resume import cli

kernel.images_named = lambda *args, **kw: []
kernel.running_images = lambda *args, **kw: []
kernel.processes_named = lambda *args, **kw: []

state = Path(os.environ["ANTIGRAVITY_AUTO_RESUME_HOME"]) / "config"
assert Path.home().resolve().is_relative_to(Path.cwd())
assert sync.Mutex(str(state)).name != sync.Mutex(str(state.parent)).name
sys.exit(cli.main())
