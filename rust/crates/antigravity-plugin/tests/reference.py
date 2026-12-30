"""Run the published functions with only this test's homes."""
import sys
import shutil
from pathlib import Path

repo, role = Path(sys.argv[1]), sys.argv[2]
root = Path.cwd()
if role in ("standard", "advanced"):
    # The program folder of a release's archive. edition.name() and plugin_files() look at the layout, and the
    # release's own step writes the edition into the plugin's manifest.
    stage = root / "release"
    app = stage / "payload" / "app"
    src = app / "src"
    src.mkdir(parents=True)
    import antigravity_auto_resume as package

    local = src / "antigravity_auto_resume"
    local.mkdir()
    shutil.copyfile(repo / "src" / local.name / "edition.py", local / "edition.py")
    package.__path__.insert(0, str(local))
    for name in ("antigravity-plugin", "plugin", "skills/antigravity-auto-resume"):
        shutil.copytree(repo / name, app / name)
    shutil.copyfile(repo / "build/plugin-mcp.json", app / ".mcp.json")
    if role == "advanced":
        extra = Path("skills/antigravity-auto-resume-advanced")
        shutil.copytree(repo / "advanced" / extra, app / extra)
        init = Path("antigravity_auto_resume_advanced/__init__.py")
        (src / init.parent).mkdir()
        shutil.copyfile(repo / "advanced/src" / init, src / init)
    sys.path[:0] = [str(repo / "scripts"), str(repo / "build")]
    import make_release
    make_release.declare_mcp_server(stage, role)
    import plugin_setup as setup
    from antigravity_auto_resume.antigravity import relay

    assert setup.edition.name().value == role
    templates = app / "antigravity-plugin"
    product, target = map(Path, sys.argv[3:])
    commands = relay.render_plugin_commands(templates, target, home=product)
    setup.install_antigravity_plugin(templates, target, commands, force=False)
else:
    from antigravity_auto_resume.antigravity import relay

    if role == "hint":
        path = relay.relay_root(root) / "stop.json"
        row = relay.read_json(path)
        assert set(row) == {"at", "event"} and row["event"] == "stop"
        assert relay._timestamp(row["at"])
        relay.record_stop(root)
        print(relay.read_json(path)["at"])
    elif role == "send":
        import json
        import time
        for line in sys.stdin:
            conversation, text, model = json.loads(line)
            deadline = time.monotonic() + 60
            while not (who := relay.relay_status(home=root)[1]):
                assert time.monotonic() < deadline
                time.sleep(0.05)
            print(relay.request_send(conversation, text, timeout=50, home=root, app_identity=who,
                                     target_home=root / "desktop", model=model or None), flush=True)
    else:
        raise AssertionError("unknown role")
