"""Synthetic fixtures from the published Python implementation. Run with python -B."""
import json
import random

from antigravity_auto_resume.antigravity import wire, errors, history, quota, usage, transcript, delivery, source
from antigravity_auto_resume.domain import ids, pools

from compact import save


def varint(n):
    result = bytearray()
    while n >= 128:
        result.append((n & 127) | 128)
        n >>= 7
    result.append(n)
    return bytes(result)


def field(n, value):
    if isinstance(value, str):
        value = value.encode()
    if isinstance(value, bytes):
        return varint(n * 8 + 2) + varint(len(value)) + value
    return varint(n * 8) + varint(value)


def wire_cases():
    rng = random.Random(7123)
    inputs = [(b"", 0), (b"\x00", 0), (b"\x08\x80", 0), (b"\x08" + b"\xff" * 9 + b"\x02", 0),
              (field(1, 2**64-1), 8), (field(1, "한글"), 9), (field(1, b"\xff"), 0),
              (field(1, 1) + field(1, 2), 0), (field(2**29, 1), 0),
              (b"\x09" + bytes(8) + b"\x15" + bytes(4), 0), (b"\x0b", 0)]
    for i in range(560):
        data = b"".join(field(rng.randint(1, 6), rng.getrandbits(64) if rng.randrange(2) else rng.randbytes(rng.randrange(40)))
                        for _ in range(rng.randrange(8)))
        if i % 3 == 0:
            data = data[:rng.randrange(len(data)+1)]
        if i % 5 == 0:
            data += rng.randbytes(3)
        inputs.append((data, rng.randrange(10)))
    cases = []
    for data, depth in inputs:
        message = wire.decode(data, depth=depth)
        expected = None if message is None else {str(k): [v.hex() if isinstance(v, bytes) else v for v in vals]
                                                   for k, vals in message.fields.items()}
        cases.append(dict(data=list(data), depth=depth, expected=expected))
    save("wire", cases)


def error_cases():
    rng = random.Random(1134)
    cases = []
    reasons = [None, "SAMPLE_NEW_REASON", "QUOTA_EXHAUSTED", "RATE_LIMIT_EXCEEDED", "MODEL_CAPACITY_EXHAUSTED",
               "PREFILL_QUEUE_OVERLOADED", "PREPAID_BALANCE_EXHAUSTED", "VALIDATION_REQUIRED", "MODEL_NOT_FOUND",
               "TURN_BUDGET_EXCEEDED", "INSUFFICIENT_G1_CREDITS_BALANCE", "TOS_VIOLATION", "NON_RETRYABLE_QUOTA_EXCEEDED"]
    codes = [None, *range(1,17), 400,401,403,404,413,422,429,500,503,599,600,1000000]
    models = [None,"sample-gemini","sample-claude","sample-gpt","unknown", "한글"]
    for i in range(1500):
        code = rng.choice(codes)
        reason = rng.choice(reasons)
        if i % 3 == 0: reason = None
        if i % 11 == 0: code, reason = 429, "QUOTA_EXHAUSTED"
        model = rng.choice(models)
        meta = {"quotaResetTimeStamp": rng.choice(["2026-01-01T01:02:03.25Z", "2026-02-30T01:02:03Z", "", "2024-02-29t12:00:00+00:00"]), "quotaResetDelay": "1h2m3.5s", "model": rng.choice(models)}
        if i%7==0: meta["appeal_url"]="sample"
        detail = []
        if reason is not None: detail.append({"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":reason,"metadata":meta})
        if i%3==0: detail.append({"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":rng.choice(["0s","5.23s","86400s","86400.1s","soon"])})
        err = field(1,"sample") + field(6,"sample-35") + field(2,"RESOURCE_EXHAUSTED")
        if code is not None: err += field(7,code)
        if detail and i % 2:
            err += field(10,json.dumps(detail,ensure_ascii=False))
        elif detail:
            for item in detail:
                if item["@type"].endswith("ErrorInfo"):
                    info=field(1,item["reason"])+field(2,"sample.example")
                    for key,value in meta.items():
                        if isinstance(value,str):info+=field(3,field(1,key)+field(2,value))
                    err+=field(10,field(1,item["@type"])+field(2,info))
                else:
                    seconds,nanos=rng.choice([(0,0),(5,230000000),(86400,0),(86400,1),(2**64-1,0),(5,1000000000)])
                    err+=field(10,field(1,item["@type"])+field(2,field(1,field(1,seconds)+field(2,nanos))))
            if i%37==0:
                err+=field(10,field(1,"google.rpc.RetryInfo")+field(2,field(1,field(1,5))))
        env=field(3,err)
        if i%5==0: env+=field(6,rng.randrange(10))
        payload=field(24,env)
        if i%13==0: payload=payload[:-1]
        if i%17==0: payload+=field(1,15)
        status = rng.choice([None,3,3,7,12,"3",2]) if i%4==0 else 3
        step = 34 if i%23==0 else 35
        cut = i%31==0
        refusal = rng.choice(["not_fully_idle","background_tasks","termination_not_error","sample"]) if i%29==0 else None
        entry=dict(step_payload=payload, step_index=step,step_status=status,summary_cut_off=cut,summary_refusal=refusal)
        expected=errors.classify_error(entry,conversation_model=model,blocked_model=True)
        shape=errors.error_shape(entry,admission=True)
        cases.append(dict(data=list(payload),step=step,status=status,cut=cut,refusal=refusal,model=model,expected=expected,shape=shape))
    # Measured step status in envelope field 4 and dual status text in error field 9.
    for envelope_status, second in [(3,"RESOURCE_EXHAUSTED"),(7,"UNAVAILABLE"),(12,"RESOURCE_EXHAUSTED"),(2,"RESOURCE_EXHAUSTED"),(3,"UNAVAILABLE")]:
        meta={"quotaResetTimeStamp":"2026-01-01T01:02:03Z","model":"sample-gemini"}
        detail={"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"QUOTA_EXHAUSTED","metadata":meta}
        err=field(1,"sample")+field(6,"sample-35")+field(7,429)+field(2,"RESOURCE_EXHAUSTED")+field(9,second)+field(10,json.dumps(detail))
        payload=field(4,envelope_status)+field(24,field(3,err))
        entry=dict(step_payload=payload,step_index=35,step_status=3,summary_cut_off=False,summary_refusal=None)
        cases.append(dict(data=list(payload),step=35,status=3,cut=False,refusal=None,model="sample-gemini",expected=errors.classify_error(entry,conversation_model="sample-gemini",blocked_model=True),shape=errors.error_shape(entry,admission=True)))
    # A literal private-number key is ordinary JSON to Python. Rust must refuse the ambiguous representation.
    for metadata in [{"sample":{"$serde_json::private::Number":"1"}},{"appeal_url":{"$serde_json::private::Number":"0"}}]:
        detail={"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"RATE_LIMIT_EXCEEDED","metadata":metadata}
        err=field(1,"sample")+field(6,"sample-35")+field(7,429)+field(10,json.dumps(detail))
        payload=field(4,3)+field(24,field(3,err))
        entry=dict(step_payload=payload,step_index=35,step_status=3,summary_cut_off=False,summary_refusal=None)
        cases.append(dict(data=list(payload),step=35,status=3,cut=False,refusal=None,model="sample-gemini",expected=errors.classify_error(entry,conversation_model="sample-gemini",blocked_model=True),shape=errors.error_shape(entry,admission=True),private_number=True))
    detail={"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"RATE_LIMIT_EXCEEDED","metadata":{"model":"claude-"+"x"*256}}
    err=field(1,"sample")+field(6,"sample-35")+field(7,429)+field(10,json.dumps(detail))
    payload=field(4,3)+field(24,field(3,err))
    entry=dict(step_payload=payload,step_index=35,step_status=3,summary_cut_off=False,summary_refusal=None)
    cases.append(dict(data=list(payload),step=35,status=3,cut=False,refusal=None,model="sample-gemini",expected=errors.classify_error(entry,conversation_model="sample-gemini",blocked_model=True),shape=errors.error_shape(entry,admission=True),oversized_model=True))
    save("errors",cases)


def step_cases():
    rng=random.Random(993)
    cases=[]
    for i in range(580):
        ts=field(1,rng.choice([946684799,946684800,1700000000,4102444800,4102444801,2**63]))+field(2,rng.choice([0,1,999999999,1000000000]))
        blob=b"".join(field(n,rng.randrange(5)) for n in [5,21,23,25,28,29,30] if rng.randrange(2)) + field(3,ts)
        if i%7==0: blob+=field(28,2)+field(28,3)
        kind=rng.choice(["blob","blob","blob","null","text"])
        summary=history._summary_facts(kind,blob)
        idle=rng.choice([True,False])
        refusal=history.stop_refusal(dict(summary,not_fully_idle=idle))
        meta=b"".join(field(n,ts) for n in [1,8,32] if rng.randrange(2))
        payload=field(5,meta)
        if i%3==0: meta=None
        elif i%5==0: meta=b"\xff"
        times=history._step_times(meta,payload)
        last=rng.randrange(-1,6);user=rng.randrange(6)
        status=rng.choice(["IDLE","CASCADE_RUN_STATUS_IDLE","RUNNING","BUSY","CANCELING",1,2,3,4])
        cases.append(dict(blob=list(blob),kind=kind,summary=summary,idle=idle,refusal=refusal,meta=None if meta is None else list(meta),payload=list(payload),times=times,last=last,user=user,names=history.names_user_step(last,user),status=status,is_idle=history.is_idle_status(status)))
    from examples import visibility, times as ends
    save("steps", dict(rows=cases, visibility=visibility, times=ends))


def quota_cases():
    rng=random.Random(833)
    cases=[]
    for i in range(600):
        buckets=[]
        for j in range(rng.randrange(9)):
            b=dict(id=rng.choice(["gemini-5h","3p-weekly","unknown"]),window=rng.choice(["5h","weekly",None]),disabled=rng.choice([False,False,True]),reset_time=rng.choice([None,"2026-01-01T04:00:00.25+03:00","sample"]))
            b[rng.choice(["remaining_fraction","remaining_amount"])]=rng.choice([0,0.5,1,2,-1,True,None,0.000000001])
            buckets.append(b)
        value=dict(command=dict(data=dict(groups=[dict(name=rng.choice(["Claude and GPT models","Gemini","sample"]),buckets=buckets)])))
        raw=json.dumps(value).encode()
        if i%17==0:raw=raw[:-1]
        reading=quota.parse_usage(raw)
        times=[rng.choice([None,0,10,20]) for _ in range(rng.randrange(5))]
        stops=[(t,rng.choice([10,20,30])) for t in times]
        reset=rng.choice([None,0,10,20]);now=10;unread=i%2==0
        combined=usage._combined(reset,reading["gemini"],now,unread)
        pool=rng.choice(["gemini","claude_gpt","unknown"])
        credits=rng.choice([True,False,None]); snap=dict(pools=reading,ai_credits_safe=credits)
        cases.append(dict(data=list(raw),reading=reading,windows=usage.live_windows(reading),times=times,stops=stops,newest_stop=usage._newest_stop(times),newest_reset=usage._newest_reset(stops),reset=reset,now=now,unread=unread,combined=combined,pool=pool,credits=credits,ready=pools.pool_ready(snap,pool),projection=pools.pool_usage(snap,pool),complete=pools.complete_pool(reading,pool)))
    positive=[dict(id="gemini-5h",window="5h",remaining_fraction=1),dict(id="gemini-weekly",window="weekly",remaining_fraction=0.5)]
    scenarios=[(positive,[],10,False), (positive,[(5,20),(5,30)],10,False),
               (positive,[(5,20),(5,30)],30,False), ([],[(5,10)],10,True),
               (positive,[],10,True), ([dict(id="gemini-5h",remaining_fraction=2),dict(id="gemini-weekly",remaining_fraction=2)],[],10,False),
               ([dict(id="gemini-5h",remaining_fraction=1,reset_time="2026-01-01T00:00:00++1:00")],[],10,False),
               ([dict(id="gemini-5h",remaining_fraction={"$serde_json::private::Number":"1"})],[],10,False),
               ([dict(id="gemini-5h",window="5h",remaining_amount=2),dict(id="gemini-weekly",window="weekly",remaining_amount=3)],[],10,False)]
    for buckets,stops,now,live_only in scenarios:
        raw=json.dumps(dict(command=dict(data=dict(groups=[dict(buckets=buckets)])))).encode()
        reading=quota.parse_usage(raw); times=[t for t,_ in stops]; reset=usage._newest_reset(stops)
        combined=usage._combined(reset,reading["gemini"],now,False)
        snap=dict(pools=reading,ai_credits_safe=True)
        combined_snap=dict(pools=dict(gemini=combined,claude_gpt=reading["claude_gpt"]),ai_credits_safe=True)
        cases.append(dict(data=list(raw),reading=reading,windows=usage.live_windows(reading),times=times,stops=stops,newest_stop=usage._newest_stop(times),newest_reset=reset,reset=reset,now=now,unread=False,combined=combined,pool="gemini",credits=True,ready=pools.pool_ready(snap,"gemini"),projection=pools.pool_usage(snap,"gemini"),complete=pools.complete_pool(reading,"gemini"),combine_stops=True,live_only=live_only,combined_projection=pools.pool_usage(combined_snap,"gemini",live_only=live_only)))
    save("quota",cases)


def delivery_cases():
    rng=random.Random(8332)
    thread="00000000-0000-0000-0000-000000000001"
    marker="[antigravity-auto-resume:0123456789abcdef]"
    cases=[]
    for i in range(580):
        rows=[]; users=[]; turns=[]; errs=[];markers_all=[];total=0;latest_model=None
        for j in range(rng.randrange(1,9)):
            kind=rng.choice(["USER_INPUT","USER_INPUT","PLANNER_RESPONSE","ERROR_MESSAGE"])
            content=rng.choice(["sample",marker,marker*2,"<USER_REQUEST>\n"+marker+"\n</USER_REQUEST>"+marker,"<USER_REQUEST>\n"+marker,"한글"+marker])
            row=dict(type=kind,step_index=j,source=rng.choice(["USER_EXPLICIT","USER_EXPLICIT","other"]),content=content,status=rng.choice(["DONE","RUNNING","ERROR"]),truncated_fields=rng.choice([[],[],["content"]]))
            row.update(created_at=rng.choice(["2026-01-01T01:02:03Z","2026-01-01T01:02:03.5+03:00",1700000000.25,None]),model=rng.choice([None," sample-gemini ","sample-gpt"]),input_tokens=rng.randrange(100),error="sample error")
            rows.append(row)
            total+=row["input_tokens"]
            if row["model"]:latest_model=row["model"].strip()
            timing=dict(created_at=row["created_at"],created_at_epoch=transcript._parse_iso_epoch(row["created_at"]))
            if kind=="USER_INPUT":
                markers=transcript._user_markers(row)
                trusted=transcript.can_trust_compact_row(row)
                if trusted:markers_all.extend(ids.find_markers(content))
                user=dict(step_index=j,markers=markers,content_complete=trusted and bool(content.strip()),source=row["source"],status=row["status"],**timing)
                users.append(user); turns.append(dict(type=kind,step_index=j,status=row["status"],markers=markers,**timing))
            elif kind=="PLANNER_RESPONSE":turns.append(dict(type=kind,step_index=j,status=row["status"],markers=[],**timing))
            if kind=="ERROR_MESSAGE" or row["status"]=="ERROR":errs.append(dict(step_index=j,type=kind,status=row["status"],model=latest_model,error=row["error"],**timing))
        complete=i%13!=0
        parsed=dict(complete=complete,user_inputs=users,turns=turns,errors=errs)
        after=rng.randrange(-1,4)
        found=source.AntigravitySource._marker_rows(thread,marker,parsed)
        later=delivery.user_input_after(parsed,after)
        cases.append(dict(rows=rows,thread=thread,marker=marker,complete=complete,after=after,found=found,later={str(k):None if v is None else v["markers"] for k,v in later.items()},users=users,turns=turns,errors=errs,markers=list(dict.fromkeys(markers_all)),token_total=total,conversation_model=latest_model,conversation_pool=pools.pool_for_model(latest_model),last_step_index=len(rows)-1))
    # Explicit missing planner status and incomplete evidence, with both pure reference helpers.
    for complete in [True,False]:
        rows=[dict(step_index=1,type="USER_INPUT",source="USER_EXPLICIT",content=marker,status="DONE",error="sample error"),dict(step_index=2,type="PLANNER_RESPONSE",error="sample error")]
        users=[dict(step_index=1,markers=transcript._user_markers(rows[0]),content_complete=True,source="USER_EXPLICIT",status="DONE",created_at=None,created_at_epoch=None)]
        turns=[dict(step_index=1,type="USER_INPUT",markers=users[0]["markers"],status="DONE",created_at=None,created_at_epoch=None),dict(step_index=2,type="PLANNER_RESPONSE",markers=[],status=None,created_at=None,created_at_epoch=None)]
        parsed=dict(complete=complete,user_inputs=users,turns=turns,errors=[])
        found=source.AntigravitySource._marker_rows(thread,marker,parsed); later=delivery.user_input_after(parsed,0)
        cases.append(dict(rows=rows,thread=thread,marker=marker,complete=complete,after=0,found=found,later={str(k):None if v is None else v["markers"] for k,v in later.items()},users=users,turns=turns,errors=[],markers=ids.find_markers(marker),token_total=None,conversation_model=None,conversation_pool="unknown",last_step_index=2))
    save("delivery",cases)


if __name__ == "__main__":
    wire_cases()
    error_cases()
    step_cases()
    quota_cases()
    delivery_cases()
    from examples import data
    save("models", data)
    from export2 import GROUPS
    for group in GROUPS.values():
        group()
