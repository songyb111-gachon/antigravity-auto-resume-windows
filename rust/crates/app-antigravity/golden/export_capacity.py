"""Python capacity retry and model fallback answers, with the shared switch fixtures."""
from export_switching import FakeScoped, FakeLedger, FakeLister, make_reading, NOW, GEMINI, GEMINI_ALT, CLAUDE, CLAUDE_ALT
from types import SimpleNamespace
from antigravity_auto_resume.domain.plug import Alternative, DEFER
from antigravity_auto_resume_advanced.engine import capacity, capacitymodel
from antigravity_auto_resume_advanced.vocabulary import OptionKey, WordingKey
from compact import save


def retries():
    out=[]
    def add(hours,started,**kw):
        failure=dict(antigravity=True,category='server_5xx',form='tagged',conversation_pool='gemini',blocked_pool='gemini',
                     turn_id='00000000-0000-4000-8000-000000000001',ordinal=1,capacity_reason='MODEL_CAPACITY_EXHAUSTED',
                     asked_wait=None,retry_after=None,chain=None if started=='first' else dict(chain_started_at=started))
        failure.update(kw)
        cap=capacity.CapacityRetry(None);cap.bind(FakeScoped(options={} if hours is None else {OptionKey.CEILING_HOURS:hours}))
        ans=cap.admission(failure); gate=cap.gate('known_failure',dict(category=failure['category'],chain_started_at=started),{})
        out.append(dict(hours=hours,started=started,failure=failure,admission=ans==Alternative.CAPACITY,gate=gate==Alternative.CAPACITY))
    for hours in (None,1,2,3,4,6,8,12,24):
        h=2 if hours is None else hours
        for age in (-1,0,h*3600-1,h*3600,h*3600+1):add(hours,NOW-age)
    add(None,'first');add(None,None)
    for k,values in dict(category=['usage_limit','unknown'],form=['absent','status_only'],conversation_pool=[None,'claude_gpt'],blocked_pool=[None,'claude_gpt'],
                         turn_id=[None,'bad'],ordinal=[None,-1,0],capacity_reason=[None,'PREFILL_QUEUE_OVERLOADED','QUOTA_EXHAUSTED'],
                         asked_wait=[0,1,86400,86401],retry_after=[0,1,86400,86401]).items():
        for val in values:add(None,'first',**{k:val})
    return out


def models():
    out=[]
    def add(**kw):
        cfg=dict(model_due=True,model=GEMINI,pool='gemini',category='server_5xx',at_capacity=True,continuations=2,attempts=2,
                 picked=GEMINI_ALT,active=None,ours=[],relay=True,primary=True,reading_kind='good',reading_at=NOW-10,stop_at=NOW-60,
                 lister='ok',listed=[GEMINI,GEMINI_ALT,CLAUDE,CLAUDE_ALT],strict=False)
        cfg.update(kw)
        ledger=FakeLedger(active=cfg['active'],ours=cfg['ours']); scoped=FakeScoped(options={OptionKey.ATTEMPTS:cfg['attempts']},
             wordings={str(WordingKey.FALLBACK_GEMINI):cfg['picked'],str(WordingKey.FALLBACK_CLAUDE_GPT):cfg['picked']},ledger=ledger)
        lister=FakeLister(cfg['lister'],{m:m for m in cfg['listed']});cap=capacitymodel.ModelFallback(SimpleNamespace(home=None),lister=lister);cap.bind(scoped)
        rec=dict(interruption_id='a'*64,thread_id='00000000-0000-4000-8000-000000000001',home_key='',model_due=cfg['model_due'],
                 conversation_model=cfg['model'],conversation_pool=cfg['pool'],blocked_pool=cfg['pool'],category=cfg['category'],at_capacity=cfg['at_capacity'],
                 chain_continuations=cfg['continuations'],relay_takes_model=cfg['relay'],primary_home=cfg['primary'],
                 live_reading=make_reading(cfg['reading_kind']),reading_at=cfg['reading_at'],completed_at=cfg['stop_at'],detected_at=cfg['stop_at'])
        got=cap.model(rec)
        offer=None if got is DEFER else dict(model=got.model,pool=got.pool,returning=cap._pending['a'*64]['returning'],min=got.min_percent,early=got.early)
        cfg.update(expected=offer,count=scoped.counts[0] if scoped.counts else None,returned=ledger.returned_calls>0,lister_asked=lister.list_calls>0)
        out.append(cfg)
    for attempts in (None,0,1,2,3,4,5,6):
        expected=attempts if attempts in (1,2,3,4,5) else 2
        for n in (expected-1,expected,expected+1):add(attempts=attempts,continuations=n)
    for field,values in dict(model_due=[False,None],pool=[None,'claude_gpt'],category=['usage_limit','unknown'],at_capacity=[False,None],continuations=[None],
                             picked=[None,' ',GEMINI,CLAUDE],relay=[False,None],reading_kind=['none','failed','pending','spent','low_5h','low_weekly'],
                             reading_at=[None,NOW-301,NOW-60,NOW-61,NOW+2],stop_at=[NOW-9],lister=['listing_unavailable','listing_stale'],listed=[[GEMINI]]).items():
        for val in values:add(**{field:val})
    add(pool='claude_gpt',model=CLAUDE,picked=CLAUDE_ALT)
    add(primary=False,relay=False)
    add(model=None,strict=True)
    active=dict(from_model=GEMINI,to_model=GEMINI_ALT,from_pool='gemini',to_pool='gemini')
    add(active=active,model=GEMINI_ALT,category='usage_limit',at_capacity=False,continuations=0)
    add(active=active,model=None,strict=True)
    add(active=active,model=GEMINI,continuations=0)
    add(active=active,model=CLAUDE,pool='claude_gpt',ours=[CLAUDE],picked=CLAUDE_ALT)
    add(active=active,model=CLAUDE,pool='claude_gpt',picked=CLAUDE_ALT)
    add(active=dict(active,from_model=None),model=GEMINI_ALT)
    add(active=active,model=GEMINI_ALT,reading_kind='spent')
    return out


def rechecks():
    out=[]
    active=dict(from_model=GEMINI,to_model=GEMINI_ALT,from_pool='gemini',to_pool='gemini')
    for returning,armed,age,picked,listed in [(False,True,600,GEMINI_ALT,[GEMINI_ALT]),(False,True,601,GEMINI_ALT,[GEMINI_ALT]),
            (False,False,1,GEMINI_ALT,[GEMINI_ALT]),(False,True,1,GEMINI,[GEMINI_ALT]),(False,True,1,GEMINI_ALT,[]),
            (True,True,1,None,[GEMINI]),(True,True,601,None,[GEMINI]),(True,False,1,None,[GEMINI])]:
        model=GEMINI if returning else GEMINI_ALT
        ledger=FakeLedger(active=active if returning else None)
        scoped=FakeScoped(armed=armed,wordings={str(WordingKey.FALLBACK_GEMINI):picked},ledger=ledger)
        cap=capacitymodel.ModelFallback(SimpleNamespace(home=None),lister=FakeLister('ok',{m:m for m in listed},fresh_taken_at=NOW-age));cap.bind(scoped)
        ok=cap._recheck(from_pool='gemini',target_pool='gemini',model=model,returning=returning,
                        thread_id='00000000-0000-4000-8000-000000000001',home_key='')
        out.append(dict(model=model,returning=returning,armed=armed,age=age,picked=picked,listed=listed,active=active if returning else None,expected=ok))
    return out


if __name__=='__main__':
    save('capacity',dict(retries=retries(),models=models(),rechecks=rechecks()))
