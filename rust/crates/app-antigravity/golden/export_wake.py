"""Python wake choices, using a fake timer and no Windows calls."""
from pathlib import Path
import sys
from types import SimpleNamespace
root=Path(sys.argv[1]).resolve();sys.path[:0]=[str(root/'src'),str(root/'advanced/src')]
from antigravity_auto_resume.domain import states
from antigravity_auto_resume_advanced.engine import wake,models,wrapup,windowcount
from antigravity_auto_resume_advanced.vocabulary import OptionKey,RuleState,ContinuationKind,ContinuationReason
from compact import save
NOW=1000000


def recover(**kw):
    row=dict(state='waiting_reset',category='usage_limit',hold=None,next_retry_at=NOW+500,reset_at=NOW+600,not_before=None,blocked_pool='gemini')
    row.update(kw);return row


def view(rows,reading=None,poll=None):
    return SimpleNamespace(records_in=lambda wanted:[row for row in rows if row['state'] in wanted],live_quota=lambda **kw:(0,reading),settings=lambda:{'poll_seconds':poll})


class Scoped:
    def __init__(self,lead=None,armed=True,stored=True):
        self.chosen=lead;self.armed_=armed;self.stored=stored;self.counts=[]
    def now(self):return NOW
    def options(self):return {} if self.chosen is None else {OptionKey.WAKE_LEAD_MINUTES:self.chosen}
    def armed(self,_):return self.armed_
    def stored_on(self):return self.stored
    def count(self,code):self.counts.append(code)


class Timer:
    def __init__(self,current,allowed,success):self.due=current;self.permitted=allowed;self.success=success;self.asks=0;self.sets=[];self.cancels=0
    def allowed(self):self.asks+=1;return self.permitted
    def set(self,at):
        self.sets.append(at)
        if self.success:self.due=at
        return self.success
    def cancel(self):
        self.cancels+=1;old=self.due;self.due=None;return old is not None


def recoveries():
    out=[]
    for rows in ([recover(**kw)] for kw in ({},dict(state='queued'),dict(category='server_5xx'),dict(hold='paused'),dict(not_before=NOW+601),dict(next_retry_at=None,reset_at=None),dict(reset_at=NOW,next_retry_at=NOW),dict(reset_at=NOW+1,next_retry_at=NOW),dict(reset_at=-1,next_retry_at=None),dict(reset_at=None,next_retry_at=NOW+7))):
        out.append(dict(rows=rows,expected=wake.earliest_due(view(rows),NOW)))
    rows=[recover(hold='paused'),recover(reset_at=NOW+800),recover(reset_at=NOW+200,next_retry_at=None)]
    out.append(dict(rows=rows,expected=wake.earliest_due(view(rows),NOW)))
    return out


def pools():
    out=[]
    for hold,post,pick,available,reset in [(None,None,'claude-example',False,NOW+300),(None,None,'claude-example',True,NOW+300),
            (None,None,'claude-example',None,NOW+300),(None,None,'claude-example',False,NOW),(None,None,'claude-example',False,None),
            (None,None,None,False,NOW+300),(None,None,'gemini-example',False,NOW+300),('paused',None,'claude-example',False,NOW+300),
            (None,NOW+700,'claude-example',False,NOW+300)]:
        row=recover(hold=hold,not_before=post);reading={'claude_gpt':dict(available=available,reset_at=reset)}
        ans=models.earlier_reset_for(view([row],reading),NOW,{'pool_switch_to_claude':pick})
        out.append(dict(row=row,pick=pick,available=available,reset=reset,expected=ans))
    return out


class Wake(wake.WakeForReset):
    def _anchor_due(self,now):return self.anchor


def combined():
    out=[]
    for rule_on,meter_on,anchor_on,wrap_on,after,stored in [(True,True,True,True,True,True),(False,True,True,True,True,True),
             (False,False,True,True,True,True),(False,False,False,True,True,True),(False,False,False,True,False,True),(True,True,True,True,True,False)]:
        armed={'reset_message':rule_on,'usage_pause':meter_on,'window_anchor':anchor_on,'usage_wrap_up':wrap_on}
        rule=dict(capability='reset_message',bucket='gemini',minutes=300,state=RuleState.COUNTING,base=0,ordinal=1,due_at=None)
        row=dict(windowcount.blank('gemini',300),open_reset_at=NOW+40)
        w=dict(kind=ContinuationKind.WRAP_UP,reason=ContinuationReason.DELIVERED,thread_id='00000000-0000-4000-8000-000000000001',
               chain=wrapup._pack_window('gemini',300,NOW+100),answer_id='a'*64,created_at=NOW-100)
        scope=Scoped();scope.armed=lambda key:armed.get(key,False);scope.stored_on_of=lambda key:stored;scope.options_of=lambda _: {OptionKey.WRAP_AFTER_RESET:int(after)}
        scope.resets=SimpleNamespace(reset_rules=lambda:[rule],windows=lambda:{('gemini',300):row});scope.meter=SimpleNamespace(rows=lambda:{1:dict(paused_reset_at=NOW+120,reset_at=NOW+120)})
        scope.continuations_of=lambda *a,**kw:[w]
        cap=Wake(None,timer=Timer(None,True,True),start=lambda _:None,paused=lambda _:False);cap.anchor=NOW+140 if anchor_on and stored else None;cap.bind(scope)
        out.append(dict(rule_on=rule_on,meter_on=meter_on,anchor_on=anchor_on,wrap_on=wrap_on,after=after,stored=stored,expected=cap.earliest(view([recover()]))))
    return out


def timer_cases():
    out=[]
    for due,lead,current,allowed,success,asked,cached in [(NOW+x,2,None,True,True,None,None) for x in (119,120,121,600)]+[
           (None,None,None,True,True,None,None),(None,2,NOW+500,True,True,None,None),(NOW+600,2,NOW+480,True,True,None,None),
           (NOW+600,2,NOW+500,True,True,None,None),(NOW+600,2,NOW+500,True,False,None,None),(NOW+600,2,NOW+500,False,True,None,None),
           (NOW+600,2,NOW+500,None,True,None,None),(NOW+600,2,NOW+500,True,True,NOW-59,False),
           (NOW+600,2,NOW+500,True,True,NOW-60,False),(NOW+600,1,None,True,True,None,None),(NOW+600,5,None,True,True,None,None),
           (NOW+600,3,None,True,True,None,None)]:
        t=Timer(current,allowed,success);s=Scoped(lead);cap=wake.WakeForReset(None,timer=t,start=lambda _:None,paused=lambda _:False);cap.bind(s);cap._asked=asked;cap._allowed=cached
        cap.apply(due)
        out.append(dict(due=due,lead=lead,current=current,allowed=allowed,success=success,asked=asked,cached=cached,expected=t.due,asks=t.asks,counts=s.counts))
    return out


def watches():
    out=[]
    for poll in (None,0,1,82,83,84,300,3600,3601):
        cap=wake.WakeForReset(None,timer=Timer(None,True,True),start=lambda _:None,paused=lambda _:False);cap.learn_poll(view([],poll=poll))
        for elapsed,armed,stored,paused in ((cap._stale-1,True,True,False),(cap._stale,True,True,False),(-1,True,True,False),(0,False,True,False),(0,True,False,False),(0,True,True,None),(0,True,True,True)):
            t=Timer(NOW+500,True,True);s=Scoped(armed=armed,stored=stored);w=wake.WakeForReset(None,timer=t,start=lambda _:None,paused=lambda _:paused);w.bind(s);w._ticked=NOW-elapsed;w._stale=cap._stale
            out.append(dict(poll=poll,elapsed=elapsed,armed=armed,stored=stored,paused=paused,stale=cap._stale,expected=w.look(),cancelled=t.due is None))
    return out


if __name__=='__main__':save('wake',dict(recoveries=recoveries(),pools=pools(),combined=combined(),timers=timer_cases(),watches=watches()))
