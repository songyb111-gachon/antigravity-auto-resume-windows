"""Queue and Chat decisions from Python, with no real state or random ids."""
from pathlib import Path
import sys
from types import SimpleNamespace
root=Path(sys.argv[1]).resolve();sys.path[:0]=[str(root/'src'),str(root/'advanced/src')]
from antigravity_auto_resume import continuation
from antigravity_auto_resume_advanced.engine import messages,queued,chatmessages
from antigravity_auto_resume_advanced.state import prompts
from antigravity_auto_resume_advanced.vocabulary import PromptState,PromptTrigger,PromptEvery,PromptReason,RecordState,ChatState
from compact import save

NOW=3000000
THREAD='00000000-0000-4000-8000-000000000001'
queued.secrets.token_hex=lambda _: 'a'*64


def prompt(**kw):
    row=dict(prompt_id=2,position=1,thread_id=THREAD,state=PromptState.WAITING,reason=None,record_state=None,record_id=None,
             words='example words',trigger=PromptTrigger.AFTER_TURN,depends=False,created_at=NOW-100,due_at=NOW-100,
             waiting_since=None,finished_at=None,launching_at=None,sent_at=None,sent_count=0,occurrences=1,until=None,every=None,
             gate=None,gate_reason=None)
    row.update(kw)
    return row


class Handle:
    def __init__(self,rows):self.rows=rows;self.changes=[];self.occurs=[];self.ends=[];self.drops=[]
    def now(self):return NOW
    def prompts(self,**kw):return self.rows
    def change(self,key,**kw):self.changes.append([key,kw])
    def end(self,reason,**kw):self.ends.append(reason)
    def drop(self,key):self.drops.append(key)
    def occur(self,key,record,thread,due):self.occurs.append([key,due]);return True
    def prompt(self,key):return dict(next(r for r in self.rows if r['prompt_id']==key),state=PromptState.READY,record_id='a'*64,record_state=RecordState.WAITING)


class Queue(messages.MessageQueue):
    def __init__(self,runs):super().__init__(None);self.runs=runs
    def _running(self,thread):return self.runs


def valid(words):
    try:continuation.validate_prompt(words);return True
    except Exception:return False


def queues():
    out=[]
    def add(over=None,before=None,runs=False,recovery=False,on=True,long=True):
        row=prompt(**(over or {}));rows=([before] if before else [])+[row]
        h=Handle(rows);counts=[];q=Queue(runs);q.bind(SimpleNamespace(count=counts.append))
        view=SimpleNamespace(records_in=lambda _: [{'thread_id':THREAD}] if recovery else [],thread_enabled=lambda _:on)
        initial=[dict(r) for r in rows]
        q._keep(h,view);kept=h.changes[:];h.changes=[]
        # _first receives the rows after the keep write in the real records call.
        for key,changes in kept:
            for r in rows:
                if r['prompt_id']==key:r.update(changes)
        ans=q._first(h,view,THREAD,rows,NOW,long)
        out.append(dict(rows=rows,initial=initial,runs=runs,recovery=recovery,on=on,long=long,valid=[valid(r['words']) for r in rows],
                        sent=ans is not None,changes=h.changes,occurs=h.occurs,ends=h.ends,drops=h.drops,counts=counts,kept=kept))
    for runs,recovery in ((False,False),(True,False),(None,False),(False,True),(True,True)):
        for offset in (-86401,-86400,-86399,-3601,-3600,-3599,0,1):
            add(dict(due_at=NOW+offset),runs=runs,recovery=recovery)
    for state in (PromptState.READY,PromptState.HELD,PromptState.DONE,PromptState.CANCELLED):
        for offset in (-86400,-86399,0):
            add(dict(state=state,due_at=NOW+offset,record_state=RecordState.WAITING,record_id='b'*64))
    add(dict(state=PromptState.READY,record_state=RecordState.IN_FLIGHT,record_id='b'*64))
    for on,long,words in ((False,True,'example'),(None,True,'example'),(True,False,'x'*2000),(True,False,'x'*2001),
                          (True,True,None),(True,True,'  '),(True,True,'\x00'),(True,True,'[antigravity-auto-resume:abc]')):
        add(dict(words=words),on=on,long=long)
    for prev in (PromptState.WAITING,PromptState.HELD,PromptState.DONE):
        for reason in (PromptReason.DELIVERED,PromptReason.SUPERSEDED):
            add(dict(depends=True),before=prompt(prompt_id=1,position=0,state=prev,reason=reason,finished_at=NOW-1))
    for period,n in ((PromptEvery.DAY,86400),(PromptEvery.WEEK,604800)):
        for age in (n-1,n,n+1,2*n,3*n):
            add(dict(trigger=PromptTrigger.RECURRING,every=period,occurrences=3,due_at=NOW-age))
        add(dict(trigger=PromptTrigger.RECURRING,every=period,occurrences=3,due_at=NOW-2*n,until=NOW-1))
        add(dict(trigger=PromptTrigger.RECURRING,every=period,occurrences=3,due_at=NOW-n),runs=True)
    return out


def orders():
    out=[]
    for trigger,created,due,chat_at,gate,reason,same in [
            (PromptTrigger.AFTER_TURN,NOW-10,NOW,NOW-d,None,None,True) for d in (11,10,9)]+[
            (PromptTrigger.AT_TIME,NOW-100,NOW-10,NOW-20,None,None,True),
            (PromptTrigger.AT_TIME,NOW-100,NOW-10,NOW-10,None,None,True),
            (PromptTrigger.AFTER_TURN,NOW-100,NOW-10,NOW-10,'submission_safe','held',True),
            (PromptTrigger.AFTER_TURN,NOW-100,NOW-10,NOW-10,'usage','held',True),
            (PromptTrigger.AFTER_TURN,NOW-100,NOW-10,NOW-10,None,None,False)]:
        t=THREAD if same else '00000000-0000-4000-8000-000000000002'
        q=prompt(trigger=trigger,created_at=created,due_at=due,gate=gate,gate_reason=reason,record_id='a'*64)
        chat=dict(record_id='b'*64,created_at=chat_at,thread_id=t)
        state=SimpleNamespace(chats=lambda **kw:[chat],prompts=lambda **kw:[q])
        records=[dict(record_id=q['record_id'],thread_id=THREAD,state='waiting'),dict(record_id=chat['record_id'],thread_id=t,state='waiting')]
        got=chatmessages.in_written_order(state,records)
        out.append(dict(queue=q,chat=chat,expected=[r['record_id'] for r in got],written=chatmessages._written(q)))
    return out


def chat_cases():
    out=[]
    for state,record,on,runs,recovery in [(ChatState.WAITING,RecordState.WAITING,on,runs,recovery) for on,runs,recovery in
                ((True,False,False),(True,True,False),(True,None,False),(True,False,True),(False,False,False),(None,False,False))]+[
                (ChatState.IN_FLIGHT,RecordState.IN_FLIGHT,True,False,False),(ChatState.WAITING,RecordState.IN_FLIGHT,True,False,False)]:
        row=dict(record_id='b'*64,thread_id=THREAD,state=state,record_state=record,words='example',sent_at=None)
        changes=[]; chat=SimpleNamespace(pending=lambda:[row],conversation_off=lambda key:changes.append(key))
        turns=SimpleNamespace(latest=lambda _:SimpleNamespace(status=None if runs is None else 'inProgress' if runs else 'completed'))
        cap=chatmessages.ChatMessages(None,turns=turns);cap.bind(SimpleNamespace(chat=chat))
        view=SimpleNamespace(records_in=lambda _: [{'thread_id':THREAD}] if recovery else [],thread_enabled=lambda _:on)
        answer=cap.records(view)
        out.append(dict(row=row,on=on,runs=runs,recovery=recovery,sent=isinstance(answer,list),off=bool(changes)))
    return out


def occasions():
    out=[]
    for trigger,at,every,n,until,while_running in [
            ('after_turn',None,None,1,None,'queue'),('after_turn',None,None,1,None,'wait'),('after_turn',NOW,None,1,None,'queue'),
            ('at_time',NOW-61,None,1,None,'wait'),('at_time',NOW-60,None,1,None,'wait'),('at_time',NOW+0.5,None,1,None,'queue'),('at_time',253402300799,None,1,None,'queue'),('at_time',253402300800,None,1,None,'queue'),('at_time',NOW,None,2,None,'queue'),
            ('recurring',NOW,'day',0,None,'queue'),('recurring',NOW,'day',1,None,'queue'),('recurring',NOW,'week',30,None,'wait'),
            ('recurring',NOW,'week',31,None,'wait'),('recurring',NOW,'day',2,NOW,'wait'),('recurring',NOW,'day',2,NOW+30*86400,'wait'),('recurring',NOW,'day',2,NOW+30*86400+1,'wait')]:
        try:result=prompts._occasion('example',trigger,at,every,n,until,while_running,NOW);expected=result[3]
        except prompts.Refused:expected=None
        out.append(dict(trigger=trigger,at=at,every=every,n=n,until=until,while_running=while_running,expected=expected))
    return out


def slots():
    out=[]
    for trigger,every,used,until in [(PromptTrigger.RECURRING,p,n,until) for p in (PromptEvery.DAY,PromptEvery.WEEK)
            for n,until in ((0,None),(1,None),(2,None),(1,NOW+86400),(1,NOW+604800),(1,NOW+604799))]+[(PromptTrigger.AT_TIME,None,0,None)]:
        row=prompt(trigger=trigger,every=every,sent_count=used,occurrences=3,until=until,due_at=NOW)
        expected=prompts.next_slot(dict(row,sent_count=used+1))
        out.append(dict(row=row,expected=expected))
    return out


if __name__=='__main__':save('messages',dict(queues=queues(),orders=orders(),chats=chat_cases(),occasions=occasions(),slots=slots()))
