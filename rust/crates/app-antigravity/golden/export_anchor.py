"""PoolAnchor's actual decision methods, with fake reads, state, version, folder and launch."""
from pathlib import Path
from contextlib import nullcontext
from types import SimpleNamespace
import sys
root=Path(sys.argv[1]).resolve();sys.path[:0]=[str(root/'src'),str(root/'advanced/src')]
from antigravity_auto_resume_advanced.engine import poolanchor as pa
from compact import save
NOW=1000000
POOL='gemini';MODEL='gemini-example'


class Scope:
    def __init__(self,stamps=(),switch=None):
        self.stamps=dict(stamps);self.writes=[];self.counts=[]
        self.pool_switches=SimpleNamespace(recent_to=lambda *a:switch)
    def name(self,key):return next(k for k,v in pa.POOL_STAMPS[POOL].items() if v==key)
    def stamped(self,key):return self.stamps.get(self.name(key))
    def stamp(self,key,value):name=self.name(key);self.stamps[name]=value;self.writes.append([name,value])
    def unstamp(self,key):name=self.name(key);self.stamps.pop(name,None);self.writes.append([name,None])
    def count(self,code):self.counts.append(code)
    def now(self):return NOW


class Anchor(pa.PoolAnchor):
    def __init__(self,config,scope):
        super().__init__(None,locate=lambda:Path('example-agy') if config.get('version',True) else None,
                         launch=lambda *a,**kw:object(),sync=True);self.cfg=config;self.bind(scope)
    def _turn_running_on_pool(self,pool):return self.cfg.get('running',False)
    def _check_version(self,exe):return self.cfg.get('version',True)
    def _get_lister(self):return SimpleNamespace(list_models=lambda *a,**kw:('ok',{MODEL:MODEL}) if self.cfg.get('listed',True) else ('ok',{}))
    def _prepare_files(self):
        if not self.cfg.get('folder',True):raise OSError('example')
        return Path('example-folder'),Path('example-settings')
    def _wait_child(self,*a):pass


def reading(kind):
    if kind=='pending':return None
    five=dict(window='5h',remaining=1.0,reset_at=None,disabled=False,fraction=True)
    weekly=dict(window='weekly',remaining=1.0,reset_at=None,disabled=False,fraction=True)
    if kind=='running':five.update(remaining=.5,reset_at=NOW+1000)
    if kind=='weekly':weekly.update(remaining=0.0,reset_at=NOW+4000)
    if kind=='weekly_unknown':weekly.update(remaining=0.0)
    if kind=='amount':five.update(fraction=False,remaining=2.0)
    if kind=='unreadable':five.update(remaining=None)
    if kind=='fixed':five.update(reset_at=NOW+18000)
    if kind=='too_far':five.update(reset_at=NOW+18601)
    if kind=='fractional_late':five.update(reset_at=NOW+18595.5)
    return {POOL:dict(buckets=[five,weekly])}


def memory(cap):
    first=cap._first.get(POOL);held=cap._held.get(POOL)
    return dict(first=None if first is None else {k:first[k] for k in ('at','kind','occasion')},held=held)


def holds():
    out=[]
    for kind,reason,age,next_,until in [(k,r,a,None,None) for k in ('slot','reset') for r in ('paused','running','weekly','ceiling','near_limit','state') for a in (0,1800,18000)]+[
            ('reset','weekly',0,NOW+60,NOW+60),('reset','weekly',0,NOW+61,NOW+60),('slot','near_limit',0,NOW+60,NOW+90)]:
        scope=Scope();cap=Anchor({},scope);occasion=NOW-age
        cap._hold_or_finish(POOL,kind,occasion,reason,NOW,next_at=next_,until=until)
        out.append(dict(kind=kind,reason=reason,occasion=occasion,next=next_,until=until,memory=memory(cap),writes=scope.writes,counts=scope.counts))
    return out


def attempts():
    out=[]
    def add(**kw):
        c=dict(kind='reset',occasion=NOW-100,stamps={},switch=None,enabled=True,observe=False,running=False,version=True,
               read='idle',age=0,first=None,pause=None,listed=True,folder=True,guard=True,strict=False)
        c.update(kw);scope=Scope(c['stamps'].items(),c['switch']);cap=Anchor(c,scope)
        if c['first'] is not None:cap._first[POOL]=dict(at=c['first'],reading=reading('idle'),kind=c['kind'],occasion=c['occasion'])
        original=pa.limits.paused_until;pa.limits.paused_until=lambda *a:c['pause']
        view=SimpleNamespace(settings=lambda:dict(enabled=c['enabled'],observe_only=c['observe']),
                             live_quota=lambda **kw:(c['age'],reading(c['read'])) if c['read']!='pending' else (None,None))
        try:cap._try_occasion(POOL,MODEL,c['kind'],c['occasion'],view,lambda:nullcontext(c['guard']),NOW,first=cap._first.get(POOL))
        finally:pa.limits.paused_until=original
        c.update(memory=memory(cap),writes=scope.writes,counts=scope.counts,started=bool(cap._running));out.append(c)
    for k in ('idle','running','weekly','weekly_unknown','unreadable','pending'):add(read=k)
    add(kind='slot',read='weekly');add(read='amount',strict=True);add(age=301,strict=True)
    for started in (NOW-18000,NOW-17999,NOW,NOW+1):add(stamps={'started_at':started},strict=started>NOW)
    for switch in (NOW-18000,NOW-17999,NOW,NOW+1):add(switch=switch,strict=switch>NOW)
    for day,count in ((NOW//86400,4),(NOW//86400,5),(NOW//86400-1,5),(NOW//86400,None)):add(stamps={'day':day,'count':count},strict=count is None)
    for field,values in dict(enabled=[False,None],observe=[True,None],running=[True,None],version=[False],pause=[NOW+500]).items():
        for value in values:add(**{field:value},strict=field=='observe' and value is None)
    for first in (NOW-299,NOW-300,NOW-301):add(first=first)
    for field,values in dict(read=['running','weekly','unreadable','pending'],listed=[False],folder=[False],guard=[False,None]).items():
        for val in values:add(first=NOW-300,**{field:val})
    return out


def settlements():
    out=[]
    for timed,rc,read,age in [(True,0,'fixed',0),(False,1,'fixed',0),(False,0,'fixed',0),(False,0,'fixed',5),
                             (False,0,'fixed',6),(False,0,'too_far',0),(False,0,'fractional_late',0),(False,0,'idle',0),(False,0,'pending',None)]:
        scope=Scope();cap=Anchor({},scope);info=dict(started_at=NOW,finished_at=NOW-5,returncode=rc,timed_out=timed)
        # A start before its finish, while keeping the upper reset bound at NOW+18600.
        info['started_at']=NOW-5
        view=SimpleNamespace(live_quota=lambda **kw:(age,reading(read)))
        ans=cap._settle(POOL,info,view,NOW)
        out.append(dict(info=info,read=read,age=age,settled=ans,writes=scope.writes,counts=scope.counts))
    return out


class StepAnchor(Anchor):
    def _try_occasion(self,pool,model,kind,occasion,view,guard,now,first=None): self.answer=['try',kind,occasion,first is not None]
    def _finish_occasion(self,pool,kind,occasion,reason,now):self.answer=['finish',kind,occasion,reason]
    def _learn_reset(self,*args):self.answer=['learn']


def steps():
    out=[]
    for first,held,next_,until,seen,done,learned,slot in [(None,None,None,None,None,None,None,None),(None,None,None,None,NOW+1,None,None,None),
         (None,None,None,None,NOW-60,None,None,None),(None,None,None,None,NOW-59,None,None,None),
         (None,None,None,None,NOW-60,NOW-60,NOW-1800,None),(None,None,None,None,None,None,NOW-1799,None),
         (NOW-299,None,None,None,None,None,None,NOW),(NOW-300,None,None,None,None,None,None,NOW),
         (None,'paused',NOW+1,NOW+60,None,None,None,NOW),(None,'paused',NOW,NOW,None,None,None,NOW),(None,'paused',NOW,NOW+60,None,None,None,NOW),
         (None,None,None,None,NOW-60,None,None,NOW)]:
        scope=Scope([('seen_reset',seen),('reset_done',done)]);cap=StepAnchor({},scope);cap.answer=None
        if first is not None:cap._first[POOL]=dict(at=first,kind='reset',occasion=NOW-100,reading=reading('idle'))
        if held is not None:cap._held[POOL]=dict(kind='reset',occasion=NOW-100,reason=held,next_at=next_,until=until)
        if learned is not None:cap._learned[POOL]=learned
        original=pa.slot_due;pa.slot_due=lambda *a:slot
        try:cap._step_pool(POOL,MODEL,{},None,None,NOW)
        finally:pa.slot_due=original
        out.append(dict(first=first,held=held,next=next_,until=until,seen=seen,done=done,learned=learned,slot=slot,expected=cap.answer))
    return out


if __name__=='__main__':save('anchor',dict(holds=holds(),attempts=attempts(),settlements=settlements(),steps=steps()))
