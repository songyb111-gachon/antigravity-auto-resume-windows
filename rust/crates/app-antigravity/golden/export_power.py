"""Power-after-tasks decisions, with invented turns, no file or power operation."""
from pathlib import Path
import sys
from types import SimpleNamespace
root=Path(sys.argv[1]).resolve();sys.path[:0]=[str(root/'src'),str(root/'advanced/src')]
from antigravity_auto_resume_advanced.engine import powertasks as pt
from antigravity_auto_resume_advanced.vocabulary import PromptState,RuleState
from compact import save

NOW=1000000
NONCE='a'*16
def uid(n):return f'00000000-0000-4000-8000-{n:012d}'
THREAD=uid(101);OTHER=uid(102)
def task(thread=THREAD,turn=1):return dict(thread_id=thread,turn_id=uid(turn))
def turn(n,status=None,aliases=(),pending=False,ordinal=None):return dict(id=uid(n),status=status,aliases=None if aliases is None else list(aliases),pending=pending,ordinal=n if ordinal is None else ordinal)
def record(n,state,turn_id=1,recovery=None,parent=None,thread=THREAD,at=None):
    return dict(interruption_id=f'{n:064x}',thread_id=thread,turn_id=uid(turn_id),state=state,recovery_turn_id=None if recovery is None else uid(recovery),parent_interruption_id=None if parent is None else f'{parent:064x}',detected_at=NOW+n if at is None else at)


class Turns:
    def __init__(self,rows,latest):self.rows={r['id']:r for r in rows};self.latest_id=latest
    def row(self,thread,turn):return self.rows[turn]
    def status(self,thread,turn):return self.row(thread,turn)['status']
    def error_turns(self,thread,turn):
        found=self.row(thread,turn)['aliases']
        if found is None:raise OSError('unreadable aliases')
        return set(found)
    def pending_failure(self,thread,turn):return self.row(thread,turn)['pending']
    def latest(self,thread):return SimpleNamespace(turn_id=self.latest_id) if self.latest_id is not None else None


def ends():
    out=[]
    def add(rows,records=(),latest=1,first=1,strict=False):
        t=Turns(rows,None if latest is None else uid(latest))
        ans=pt.end_of(task(turn=first),[r for r in records if r['thread_id']==THREAD],t.status,t.latest,t.error_turns,t.pending_failure)
        out.append(dict(task=task(turn=first),turns=rows,records=records,latest=None if latest is None else uid(latest),expected=ans,strict=strict))
    for status in ('inProgress','completed','failed','interrupted',None,'other'):add([turn(1,status)])
    add([turn(1,'failed',pending=True)]);add([turn(1,'failed',pending=None)],strict=True)
    add([turn(1,None),turn(2,'completed')],latest=2)
    add([turn(1,None),turn(2,'completed',ordinal=0)],latest=2,strict=True)
    for state in ('waiting_reset','waiting_poll','submitting','queued','withdrawn_unconfirmed','turn_started','turn_completed','submission_unknown','outcome_unverified','recovered','resumed','handed_over','recovery_turn_failed','cancelled','terminal_failure','retry_budget_exhausted','no_progress_exhausted','completed_no_progress','stopped_by_user','failed','superseded','superseded_by_user','unrecognized'):
        add([turn(1,'failed')],[record(1,state)],strict=state in ('superseded','superseded_by_user','unrecognized'))
    for state in ('recovered','resumed','handed_over','recovery_turn_failed','superseded','superseded_by_user'):
        for status in ('completed','inProgress','failed','interrupted',None):
            add([turn(1,None),turn(2,status)],[record(1,state,recovery=2)],latest=2)
    add([turn(1,None,aliases=[uid(9)]),turn(2,'completed')],[record(1,'recovered',turn_id=9,recovery=2)],latest=2)
    add([turn(1,None),turn(2,None),turn(3,'completed')],[record(1,'recovered',recovery=2),record(2,'recovered',turn_id=8,parent=1,recovery=3)],latest=3)
    add([turn(1,None),turn(2,'completed')],[record(1,'recovered',recovery=2),record(2,'waiting_reset',turn_id=2,thread=OTHER)],latest=2)
    add([turn(1,None),turn(2,'completed')],[record(1,'waiting_reset'),record(2,'recovered',recovery=2)],latest=2)
    add([turn(1,None),turn(2,'completed')],[record(1,'recovered',recovery=2),record(2,'recovered',turn_id=2,recovery=1)],latest=2)
    add([turn(1,'completed',aliases=None)])
    for n in (11,12,13):add([turn(i,'completed' if i==n else None) for i in range(1,n+1)],[record(i,'recovered',turn_id=i,recovery=i+1) for i in range(1,n)],latest=n)
    return out


def docs():
    out=[]
    def add(**kw):
        doc=dict(format=pt.FORMAT,nonce=NONCE,armed_at=NOW,failed=False,interrupted=False,tasks=[task()]);doc.update(kw)
        out.append(dict(doc=doc,valid=pt.valid(doc)))
    add();add(format='wrong');add(nonce='A'*16);add(nonce='a'*15);add(nonce='a'*17);add(nonce=None);add(armed_at=None);add(armed_at=True);add(failed=1);add(interrupted=None);add(extra=True)
    add(tasks=[]);add(tasks=[task(uid(101+i),i+1) for i in range(16)]);add(tasks=[task(uid(101+i),i+1) for i in range(17)]);add(tasks=[task(),task(turn=2)]);add(tasks=[dict(thread_id='bad',turn_id=uid(1))]);add(tasks=[dict(task(),extra=1)])
    return out


def judges():
    return [dict(ends=ends,failed=failed,interrupted=interrupted,expected=pt.judge(ends,failed,interrupted)) for ends in ([],['completed'],['failed'],['interrupted'],['running'],['unknown'],['completed','failed'],['failed','interrupted'],['running','unknown'],['completed','interrupted']) for failed,interrupted in ((False,False),(True,False),(False,True),(True,True))]


def powers():
    out=[]
    original=pt.read
    try:
        for kind,thread,armed,value,due,nonce in [('reset',THREAD,True,True,None,NONCE),('reset',OTHER,True,True,None,NONCE),('reset',OTHER,True,False,None,NONCE),
                ('queue',THREAD,True,False,NOW,NONCE),('queue',OTHER,True,False,NOW+1,NONCE),('queue',OTHER,True,True,NOW,NONCE),
                ('queue',OTHER,True,False,None,NONCE),('chat',OTHER,True,True,None,NONCE),('wrap',OTHER,True,True,None,NONCE),
                ('wrap',OTHER,True,False,None,NONCE),('chat',OTHER,False,True,None,NONCE),('chat',OTHER,True,True,None,'b'*16),
                ('chat',OTHER,False,True,None,None)]:
            doc=dict(format=pt.FORMAT,nonce=NONCE,armed_at=NOW,failed=False,interrupted=False,tasks=[task()])
            pt.read=lambda _:doc
            scope=SimpleNamespace(armed=lambda cap:armed and cap=={'reset':'reset_message','queue':'prompt_queue','chat':'codex_chat','wrap':'usage_wrap_up'}[kind],
                resets=SimpleNamespace(reset_rules=lambda **kw:[dict(thread_id=thread,state=RuleState.READY if value else RuleState.COUNTING)]),
                continuations_of=lambda *a,**kw:[dict(thread_id=thread,record_id='example' if value else None)],
                chat=SimpleNamespace(pending=lambda:[dict(thread_id=thread)]),
                prompts=SimpleNamespace(now=lambda:NOW,prompts=lambda **kw:[dict(thread_id=thread,state=PromptState.HELD if value else PromptState.WAITING,due_at=due)]))
            turns=Turns([turn(1,'completed')],uid(1));cap=pt.PowerAfterTasks(None,records=lambda:[],turns=turns);cap.bind(scope)
            out.append(dict(doc=doc,kind=kind,thread=thread,armed=armed,value=value,due=due,nonce=nonce,stand=[end for _,end in cap.stand(doc)],expected=cap.power(dict(nonce=nonce))))
    finally:pt.read=original
    return out


if __name__=='__main__':save('power',dict(ends=ends(),docs=docs(),judges=judges(),powers=powers()))
