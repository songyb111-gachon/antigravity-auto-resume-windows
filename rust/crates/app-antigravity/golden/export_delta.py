"""Run with python -B -S export_delta.py (PYTHONPATH points to the 0.1.2 src)."""
import ast
import json
from pathlib import Path
from antigravity_auto_resume.antigravity import errors, source, usage, quota, relay, history
from antigravity_auto_resume.domain import pools, gates
from antigravity_auto_resume import settings, continuation
from antigravity_auto_resume.store.validate import _asked_at

out = Path(__file__).resolve().parents[1] / "tests" / "golden"
base = Path(errors.__file__).resolve().parents[3]
# Load only the pure parser. The rest of this module imports the advanced runtime.
path = base / "advanced/src/antigravity_auto_resume_advanced/engine/models.py"
tree = ast.parse(path.read_text(encoding="utf8"))
tree.body = [node for node in tree.body if isinstance(node, ast.FunctionDef)
             and node.name == "parse_models"]
exec(compile(tree, str(path), "exec"))

changed = {}
for i, c in enumerate(json.loads((out / "errors.json").read_bytes())):
    entry = dict(step_payload=bytes(c["data"]), step_index=c["step"], step_status=c["status"],
                 summary_cut_off=c["cut"], summary_refusal=c["refusal"])
    now = errors.classify_error(entry, conversation_model=c["model"], blocked_model=True)
    now = json.loads(json.dumps(now))
    if now != c["expected"]:
        changed[str(i)] = now
        print(i, c["expected"].get("reason"), now.get("reason"))
marker = "[antigravity-auto-resume:0123456789abcdef]"
ids = ["gemini-x", "Claude-a", "gpt-4.1", "o3", "gpt-x/y", "gpt-x\n", "-gpt-x",
       "x_gpt", "a", "", "gpt-" + "x"*60, "gpt-" + "x"*61, "gpt-\u03bb"]
data = dict(errors=changed,
            kinds=[[n, t, *errors._kind(n,t,{})] for n in (7,403,503)
                   for t in ("MODEL_CAPACITY_EXHAUSTED","PREFILL_QUEUE_OVERLOADED","MODEL_NOT_FOUND")],
            ids=[[x,pools.valid_model_id(x),pools.model_prefix_pool(x)] for x in ids],
            words=[[x,continuation.carried(x,marker)] for x in ("- list"," a","abc")],
            asked=[[x,_asked_at(x)] for x in ("123.5 rescan","nan","inf","","4e2","x")])
listing = b"gemini-x\tExample X\nclaude-b\tClaude   B\no3\tO\n"
data.update(listing=listing.decode(), models=parse_models(listing))
turns = [dict(type="USER_INPUT",step_index=1,markers=[marker]),
         dict(type="PLANNER_RESPONSE",step_index=2,model="gemini-x"),
         dict(type="PLANNER_RESPONSE",step_index=3,model="claude-b"),
         dict(type="USER_INPUT",step_index=4,markers=[]),
         dict(type="PLANNER_RESPONSE",step_index=5,model="gpt-4")]
data["answer"] = pools.answer_model(dict(exists=True,turns=turns),marker)
def reading(f,reset):
    return {"gemini":dict(available=True,buckets=[
        dict(window=x,fraction=True,disabled=False,remaining=f,reset_at=reset)
        for x in pools.KNOWN_WINDOWS])}
data["room"] = [[f,t,n,pools.pool_room(reading(f,t),"gemini",n)]
                for f,t,n in ((.1,200,10),(.09,200,10),(.01,None,95),(1,200,100),
                              (1,200,101),(.5,200,0),(.11,200,10))]
(out / "delta.json").write_bytes((json.dumps(data,indent=2)+"\n").encode())
print("1",usage._combined(usage._newest_reset([(2,30),(2,50)]),{"available":True},40))
raw = {"command":{"data":{"groups":[{"buckets":[dict(id="gemini-x",window="5h",remaining_fraction=2)]}]}}}
q = quota.parse_usage(json.dumps(raw).encode())
print("2",q,usage.live_windows(q))
print("3",source._slice_status([dict(type="PLANNER_RESPONSE",step_index=1)],[]))
print("4/8",[(w,relay._receipt_outcome(w),w in relay.NOT_STARTED)
              for w in ("expired","withdrawn","refused:consent","refused:model")])
row = dict(state="submission_unknown",last_error=next(iter(gates.RESENDABLE)),submitted_at=100,gate_eval="{")
print("6",gates.was_resent(row),gates.resend_candidate(row,200,(10,300)))
print("7",[(k,settings.coerce({k:"bad"})[k],settings.coerce(settings._migrate([]))[k])
           for k in ("observe_only","enabled") if k in settings.FIELDS])
print("new",data["room"], "absent last model",pools.answer_model(
    dict(exists=True,turns=turns[:2]+[dict(type="PLANNER_RESPONSE",step_index=3)]),marker))

# Repeat the original draws with the old sample pool, so changed answers cannot
# silently replace their own inputs. All the readers are in-memory fakes.
import io
import random
import sys
from datetime import datetime, timezone
from types import SimpleNamespace
from unittest import mock
from antigravity_auto_resume.antigravity import passed, transcript
from antigravity_auto_resume.domain import ids
sys.path.insert(0, str(Path(__file__).resolve().parent))
from export import field

OUT = out
UUID = "12345678-1234-4234-8234-123456789abc"
KEY, OTHER = "c3" * 32, "b2" * 32
MARK = ids.short_marker(KEY)

def save(name, cases):
    original = json.loads((out / (name + ".json")).read_bytes())
    assert len(cases) == len(original)
    delta = {}
    for i, (previous, new) in enumerate(zip(original, json.loads(json.dumps(cases)))):
        answer = {k:v for k,v in new.items() if previous[k] != v}
        if answer:
            assert answer.keys() <= {"record","why","meta","told","same","over","unknown","claim"}, answer.keys()
            if "claim" in answer:
                # A generated target depends on the classification. Keep the original claim.
                assert new["record"] is None and not new["same"]
                answer.pop("claim")
            delta[str(i)] = answer
    print(name, len(delta), list(delta))
    (out / (name + "_delta.json")).write_bytes((json.dumps(delta,sort_keys=True)+"\n").encode())

path = Path(__file__).with_name("export2_listing.py")
tree = ast.parse(path.read_text(encoding="utf8"))
tree.body = [node for node in tree.body if isinstance(node,(ast.Assign,ast.FunctionDef,ast.ClassDef))]
exec(compile(tree, str(path), "exec"))
with mock.patch.object(history, "_is_file", lambda _: True):
    judge_cases()
    over_cases()


def lag():
    # A recoverable payload in the old fixture set, identified without a real history.
    samples=json.loads((out/'errors.json').read_bytes())
    user=dict(type="USER_INPUT",step_index=3,created_at_epoch=1750000000.)
    parsed=dict(turns=[user],user_inputs=[user],last_step_index=3,complete=True,exists=True,
                conversation_model="gemini-x",conversation_pool="gemini",errors=[])
    summary=dict(last_user_input_step_index=3,step_count=0,status="IDLE",termination_reason=1,nesting_depth=0)
    for case in samples:
        if not case["expected"]["recoverable"]:continue
        step=dict(step_payload=bytes(case["data"]),step_status=case["status"],step_index=case["step"],user_step_index=3,stop_epoch=1750000030.)
        with mock.patch.object(passed.time,"time",lambda:1750000031.):
            record,why,meta=passed.evaluate_error_step("12345678-1234-4234-8234-123456789abc",step,parsed,summary,errors.classify_error,latest_turn_step_index=case["step"])
        if record:
            print("8a taken",record["category"],"last look",source.AntigravitySource._projection_agrees(summary,parsed),
                  "ordinary",source.AntigravitySource._projection_agrees(dict(summary,step_count=40),parsed))
            print("time",meta["identity_at"],meta["completed_at"])
            return
    raise AssertionError("no sample")
lag()
# Extract the pure comparison. Never call beat, handle, request_send or _send.
side = base / "antigravity-plugin/sidecars/relay/run_relay.py"
source_tree = ast.parse(side.read_text(encoding="utf8"))
def method(name):
    return next(n for n in ast.walk(source_tree) if isinstance(n,ast.FunctionDef) and n.name == name)

beat = next(n.test for n in ast.walk(method("beat")) if isinstance(n,ast.If)
            and "last > self.started" in ast.unparse(n.test))
def suppressed(last):
    fake = SimpleNamespace(protocol=relay,started=1000,app_alive=lambda:True)
    return eval(compile(ast.Expression(beat),str(side),"eval"), {"self":fake,"last":last})
print("8b future suppresses",suppressed(2000),"ordinary",suppressed(999))
# Only this one boolean is evaluated. It has no calls except the pure shape predicates.
request = ast.parse(Path(relay.__file__).read_text(encoding="utf8"))
receipt = next(n.test for n in ast.walk(request) if isinstance(n,ast.If)
               and "_receipt_outcome(outcome)" in ast.unparse(n.test))
generation = [4242,900.25]
row = dict(target_home_key="a1"*32,created_at=1000)
request_id = "12"*16
result = dict(format=relay.RESULT_FORMAT,request_id=request_id,target_home_key=row["target_home_key"],
              finished_at=5000,relay_identity=generation,outcome="expired")
bindings = dict(vars(relay),result=result,request_id=request_id,row=row,generation=generation,
                app_identity=generation,outcome=result["outcome"])
print("4 accepts late expired",eval(compile(ast.Expression(receipt),"<receipt>","eval"),bindings))
print("4 source order",[(n.lineno,n.func.attr) for n in ast.walk(method("handle"))
                        if isinstance(n,ast.Call) and isinstance(n.func,ast.Attribute)
                        and n.func.attr in ("_out_of_drop","touch")])

print('step time',history._step_times(bytes.fromhex('0a060880c8b2c20642060881c8b2c206'),None))
print("4",relay._receipt_outcome("expired"),relay._receipt_outcome("withdrawn"))

# The list normally opens SQLite. All rows and all file tests here are synthetic.
visibility=[]
for blob in [bytes.fromhex(h) for h in ("2801","7a022001","b00116","b00117","8a010462021801")]:
    db=SimpleNamespace(close=lambda:None)
    db.execute=lambda sql,*args: [(0,"raw_summary")] if sql.startswith("PRAGMA") else SimpleNamespace(fetchall=lambda:[(UUID,blob)])
    with (mock.patch.object(history,"summaries_db",lambda _:None),
          mock.patch.object(history,"assert_safe_read_path",lambda _:None),
          mock.patch.object(history,"_is_file",lambda _:True),
          mock.patch.object(history,"_open_readonly",lambda _:db)):
        visibility.append([list(blob),UUID in history.kept_out_of_sight(None)])
times=[]
for meta in ("0a060880c8b2c20642060881c8b2c206","0a060880c8b2c206","ff"):
    blob=bytes.fromhex(meta)
    step=history._error_step(dict(idx=2,status=3,metadata=blob,step_payload=b"",user_step_index=1))
    times.append([list(blob),step["stop_epoch"]])
(out/"steps_delta.json").write_bytes((json.dumps(dict(visibility=visibility,times=times),indent=2)+"\n").encode())
