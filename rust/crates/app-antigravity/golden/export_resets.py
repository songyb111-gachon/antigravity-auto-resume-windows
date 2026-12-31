"""Recorded reset counting and message decisions from adv013. All rows are invented."""
from pathlib import Path
import sys
from types import SimpleNamespace
root = Path(sys.argv[1]).resolve()
sys.path[:0] = [str(root / 'src'), str(root / 'advanced/src')]
from antigravity_auto_resume import failures
from antigravity_auto_resume.domain.plug import Alternative
from antigravity_auto_resume_advanced.engine import windowcount as wc, poolresets as pr, resetsend as rs
from antigravity_auto_resume_advanced.vocabulary import RuleState, RecordState
from compact import save

NOW = 1000000


def row(**kw):
    r = wc.blank('gemini', 300)
    r.update(kw)
    return r


def win(used, reset, bucket='gemini', minutes=300):
    return dict(bucket=bucket, window_minutes=minutes, reset_at=reset, used_percent=used)


def advances():
    cases = []
    def add(r, w, now=NOW, early=True, strict=False):
        after, events = wc.advance(r, w, now, early=early)
        cases.append(dict(row=r, window=w, now=now, early=early, strict=strict, after=after, events=events))
    for minutes in (300, 10080):
        for pool in ('gemini','claude_gpt'):
            for used in (0, 0.000001, 99.999999, 100):
                for reset in (None, NOW, NOW+600, NOW+601, NOW+18000):
                    add(row(bucket=pool, minutes=minutes), win(used,reset,pool,minutes))
    for delta in (-601,-600,-599,599,600,601):
        add(row(open_reset_at=NOW+2000), win(100,NOW+2000+delta))
        add(row(open_reset_at=NOW+2000,open_full=True), win(100,NOW+2000+delta), early=False)
    for offset in (-61,-60,-59,0,1000):
        add(row(open_reset_at=NOW+offset,open_full=True,resets=2,hits=4), win(1,NOW+20000))
    for misses in (0,1,2,3):
        add(row(misses=misses),None)
    for age in (17999,18000,18001):
        add(row(seen_at=NOW-age),None)
    add(row(open_reset_at=NOW+3000),win(0,None))
    add(row(open_reset_at=NOW+3000),win(1,None),strict=True)
    add(row(seen_at=NOW+1),win(1,NOW+3600),strict=True)
    for last in (None,NOW,NOW-1):
        add(row(last_closed_at=last),win(1,NOW+600))
    return cases


def rule(**kw):
    r=dict(rule_id=1, capability='reset_message', bucket='gemini', minutes=300, state=RuleState.COUNTING,
           base=2, ordinal=1, adopted_at=NOW-2000, created_at=NOW-3000, record_state=RecordState.WAITING,
           words='example message', due_at=None, waiting_since=None, launching_at=None,sent_at=None,
           record_id='a'*64,thread_id='00000000-0000-4000-8000-000000000001',gate_reason=None)
    r.update(kw)
    return r


class Handle:
    def __init__(self, rules=(), rows=None):
        self.rules=list(rules); self.rows=rows or {}; self.changes=[]; self.ends=[]
    def reset_rules(self, **kw): return self.rules
    def windows(self): return self.rows
    def change_rule(self, key, **kw): self.changes.append([key,kw])
    def end_rule(self,key,*args): self.ends.append([key,*args])


class Scoped:
    def __init__(self,handle,long=True): self.resets=handle; self.long=long; self.counts=[]
    def now(self): return NOW
    def armed(self,cap): return self.long
    def count(self,code): self.counts.append(code)


def rules():
    cases=[]
    for overrides in ({},dict(base=None,adopted_at=None),dict(ordinal=2),dict(state=RuleState.READY),dict(capability='reset_credit'),dict(base=4)):
        for r in (None,row(resets=2,hits=3),row(resets=3,hits=1,open_reset_at=NOW+1000),row(resets=4,hits=4,open_reset_at=NOW+1000)):
            for events in ([],['gap'],['gone','gap']):
                rule_=rule(**overrides); handle=Handle(); family=(rule_['bucket'],rule_['minutes'])
                wc.settle(handle,[rule_],{family:r},{family:events},lambda _:True,NOW)
                cases.append(dict(rule=rule_,row=r,events=events,adopts=True,due=wc.due(rule_,r),next=wc.next_due(rule_,r),changes=handle.changes))
    return cases


def messages():
    cases=[]
    for overrides in ({},dict(state=RuleState.READY),dict(record_state=RecordState.IN_FLIGHT),dict(record_state=RecordState.IN_FLIGHT,launching_at=NOW-60),
                      dict(state=RuleState.HELD),dict(words=None),dict(created_at=NOW-rs.KEEP_FOR),dict(created_at=NOW-rs.KEEP_FOR+1),
                      dict(state=RuleState.READY,due_at=NOW-rs.DUE_FOR),dict(state=RuleState.READY,due_at=NOW-rs.DUE_FOR,waiting_since=NOW-1),
                      dict(words='x'*2001),dict(words='x'*2000),dict(base=None)):
        for on,long in ((True,True),(False,True),(True,False),(None,True)):
            r=rule(**overrides); handle=Handle([r],{('gemini',300):row(resets=3)})
            cap=pr.MessageAtPoolReset(None); cap.bind(Scoped(handle,long))
            ans=cap.records(SimpleNamespace(thread_enabled=lambda _:on))
            if handle.ends: expected=handle.ends[0][-1]
            elif isinstance(ans,list): expected=ans[0]['state']
            else: expected='wait'
            cases.append(dict(rule=r,on=on,long=long,expected=expected,changes=handle.changes))
    return cases


class GateCap(pr.MessageAtPoolReset):
    def __init__(self,ordered): super().__init__(None); self.ordered=ordered
    def _ordered(self,record): return self.ordered


def gates():
    cases=[]
    for state,due_at,reset,early,sending,ordered in [
            (RuleState.READY,NOW-x,NOW-x,False,None,False) for x in (0,1799,1800,1801)]+[
            (RuleState.COUNTING,None,NOW+d,True,None,False) for d in (-601,-600,-599,599,600,601,1000,1600,1601)]+[
            (RuleState.COUNTING,None,NOW+1000,True,'claude_gpt',False),
            (RuleState.READY,NOW-1,NOW-1,False,None,True)]:
        r=rule(state=state,due_at=due_at); w=row(resets=2,open_reset_at=NOW+1000)
        cap=GateCap(ordered); cap.bind(Scoped(Handle([r],{('gemini',300):w})))
        record=dict(interruption_id='a'*64,thread_id=r['thread_id'],category=failures.USAGE_LIMIT,reset_at=reset,
                    blocked_pool='gemini',sending_pool=sending,completed_at=NOW-300)
        facts={'schedule':pr.LOOKED_EARLY if early else None}
        since=cap._goes_since(record,facts,NOW)
        ans=cap.gate('usage',record,facts)
        cases.append(dict(rule=r,row=w,reset=reset,early=early,sending=sending,ordered=ordered,since=since,hold=ans==Alternative.HOLD))
    return cases


def keep_and_close():
    out=[]
    for age, reset, reason in [(3599,NOW+1,None),(3600,NOW+1,None),(3601,None,'usage_unavailable'),
                                (3600,NOW-3600,None),(3600,None,None),(3600,None,'other')]:
        r=rule(state=RuleState.READY,due_at=NOW-age,gate_reason=reason)
        h=Handle([r]); cap=pr.MessageAtPoolReset(None);cap.bind(Scoped(h))
        records=[] if reset is None else [dict(thread_id=r['thread_id'],category=failures.USAGE_LIMIT,reset_at=reset)]
        cap._keep([r],SimpleNamespace(records_in=lambda _:records),NOW)
        out.append(dict(rule=r,reset=reset,reason=reason,moved=bool(h.changes)))
    return out


if __name__=='__main__':
    save('resets',dict(advance=advances(),rules=rules(),messages=messages(),gates=gates(),keep=keep_and_close()))
