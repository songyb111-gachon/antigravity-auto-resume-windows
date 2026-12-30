from antigravity_auto_resume.antigravity import errors, history
from antigravity_auto_resume.domain import pools
from antigravity_auto_resume import continuation
from antigravity_auto_resume.store.validate import _asked_at
from types import SimpleNamespace
from unittest import mock

from export2_relay import UUID
from antigravity_auto_resume_advanced.engine.models import parse_models

marker = "[antigravity-auto-resume:0123456789abcdef]"
ids = ["gemini-pro-orchestrator", "gemini-pro-Orchestrator-neon", "gemini-orchestrators", "gemini-x", "Claude-a", "gpt-4.1", "o3", "gpt-x/y", "gpt-x\n", "-gpt-x",
       "x_gpt", "a", "", "gpt-" + "x"*60, "gpt-" + "x"*61, "gpt-\u03bb"]
data = dict(
            asked=[[x, _asked_at(x)] for x in ("123.5 rescan", "nan", "inf", "", "4e2", "x")],
            kinds=[[n, t, *errors._kind(n,t,{})] for n in (7,403,503)
                   for t in ("MODEL_CAPACITY_EXHAUSTED","PREFILL_QUEUE_OVERLOADED","MODEL_NOT_FOUND")],
            ids=[[x,pools.valid_model_id(x),pools.model_prefix_pool(x)] for x in ids],
            words=[[x,continuation.carried(x,marker)] for x in ("- list"," a","abc")])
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
