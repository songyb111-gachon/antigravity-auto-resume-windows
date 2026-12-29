use crate::devices::plain;
use antigravity_io::data::{Home,summaries::{Summaries,Summary},steps::Conversation,transcript,git};
use app_antigravity::{chat,listing,task,passed::{self,window},turns::Turns,quota::{self,ResetEvidence},errors::Category};
use serde_json::{json,Value};
use std::{collections::BTreeMap,path::Path};

const SINCE:f64=946684800.0;
type Counts=BTreeMap<&'static str,u64>;
#[derive(Default)]
struct Report{
    counts:Counts,
    groups:BTreeMap<&'static str,Counts>,
    limits:BTreeMap<&'static str,Vec<(Option<f64>,f64)>>,
    stops:Vec<(&'static str,Option<f64>)>,
    unread:bool,
    nearest:Option<u64>,
}
impl Report {
    fn add(&mut self,key:&'static str,n:u64){
        let v=self.counts.entry(key).or_default();
        *v=v.saturating_add(n);
    }
    fn bump(&mut self,key:&'static str,word:&'static str){
        let v=self.groups.entry(key).or_default().entry(word).or_default();
        *v=v.saturating_add(1);
    }
    fn flag(&mut self,key:&'static str,yes:bool){
        self.bump(key,if yes{"yes"}else{"no"});
    }
    fn finish(mut self,now:f64,whole:bool)->Value{
        for (pool,own) in std::mem::take(&mut self.stops){
            let evidence=quota::newest_reset(self.limits.get(pool).map_or(&[],Vec::as_slice));
            let reset=match evidence{
                ResetEvidence::Conflicting{latest_reset}=>{
                    self.add("disagree",1);
                    Some(latest_reset)
                }
                ResetEvidence::Agreed(t)=>Some(t),
                _=>None
            };
            let when=own.zip(reset).map(|(a,b)|a.max(b));
            match when{
                Some(t) if t>now=>{
                    self.add("waiting",1);
                    let seconds=(t-now).ceil() as u64;
                    self.nearest=Some(self.nearest.map_or(seconds,|n|n.min(seconds)));
                }
                Some(_) if whole && !self.unread=>self.add("ready",1),
                _=>self.add("reset_unknown",1),
            }
        }
        json!({"whole":whole,"counts":self.counts,"by":self.groups,"nearest_seconds":self.nearest})
    }
}

fn history(root:&Path,id:&str)->[std::path::PathBuf;2]{
    [root.join(format!("conversations/{id}.db")),root.join(format!("brain/{id}/.system_generated/logs/transcript_full.jsonl"))]
}

pub fn read(root:&Path,desktop:Option<&Path>,now:f64)->Value{
    let mut r=Report::default();
    for key in ["listed","shown","subagents","hidden","unreadable","running","queued","background","transcripts","ready","waiting","reset_unknown","disagree"]{
        r.add(key,0)
    }
    let rows=||{
        if !plain(&root.join("conversation_summaries.db")){return None}
        let home=Home::inspection(root).ok()?;
        let (rows,whole)=Summaries::open(&home).ok()?.all().ok()?;
        Some((home,rows,whole))
    };
    let Some((home,rows,whole))=rows() else{return json!({"whole":false,"fault":"list_unreadable"})};
    for s in rows {
        if desktop.is_some() && s.row.as_deref().is_some_and(|row|!listing::is_shown_for_cli(row,true)){continue}
        r.add("listed",1);
        if let Err(reason)=inspect(&mut r,&home,s,desktop,now){
            r.add("unreadable",1);
            r.bump("fault",reason);
            r.bump("open",reason);
            r.unread=true;
        }
    }
    r.finish(now,whole)
}

fn inspect(r:&mut Report,home:&Home,s:Summary,desktop:Option<&Path>,now:f64)->Result<(),&'static str>{
    let idle=s.is_idle();
    let row=s.row.ok_or("bad_row")?;
    let id=s.id.as_str();
    if row.is_subagent(){r.add("subagents",1)}
    if row.summary.kept_out_of_sight==Some(true){r.add("hidden",1)}
    let [db,text]=history(home.root(),id);
    if !plain(&db)||!plain(&text){return Err("unsafe_history")}
    if chat::visible(&row) && (desktop.is_none() || (db.is_file()&&text.is_file())){r.add("shown",1)}
    if row.summary.summary_unreadable{return Err("summary_unreadable")}
    let continues=row.killed==Some(true)||row.summary.cut_off;
    r.flag("app_continues",continues);
    let running=listing::is_running(&row,now,SINCE);
    r.add("running",u64::from(running));
    r.add("background",row.summary.background_task_count.unwrap_or_default());
    let folder=task::workspace_path(Some(&row));
    r.flag("folder",folder.is_some());
    let head=folder.as_deref().filter(|ws|{
        let path=Path::new(ws);
        path.starts_with(home.root()) && plain(&path.join(".git/HEAD")) && path.join(".git").is_dir()
    }).map(git::workspace_head_digest);
    r.bump("head",match head.as_deref(){Some(task::HEAD_NONE)=>"no",Some(task::HEAD_UNREADABLE)|None=>"unknown",Some(_)=>"yes"});
    let db=Conversation::open(home,&s.id).map_err(|_|"database")?;
    let steps=db.steps().map_err(|_|"database")?;
    let queued=db.queued_steps(SINCE,row.modified_at()).map_err(|_|"queue")?;
    r.add("queued",queued.into());
    for limit in db.limits().map_err(|_|"limits")?{
        r.limits.entry(limit.pool.as_str()).or_default().push((limit.stopped_at,limit.reset_at));
    }
    let errors=db.errors().map_err(|_|"errors")?;
    let text=transcript::read(home,&s.id).map_err(|_|"transcript")?.ok_or("no_transcript")?;
    r.add("transcripts",1);
    let parsed=text.parsed;
    r.flag("tokens",parsed.token_total.is_some());
    if !parsed.complete{return Err("transcript_incomplete")}
    let newest=steps.latest_turn();
    let around=passed::Around{conversation:id,transcript:Some(&parsed),summary:Some(&row),latest_turn_step:newest,allow_subagent:false,now};
    let collision=desktop.is_some_and(|p|history(p,id).iter().any(|path|!plain(path)||!matches!(path.try_exists(),Ok(false))));
    let mut inspected=window::Inspected{conversation:id.to_owned(),errors:vec![],last_turn:None};
    let mut latest=None;
    for e in &errors{
        let user=steps.all.iter().filter(|x|x.step_type==14 && x.index<e.index).map(|x|x.index).max();
        let step=passed::ErrorStep{step_index:e.index,status:&e.status,payload:e.payload.as_deref(),times:&e.times,user_index:user};
        if latest.is_none(){latest=Some(step)}
        let judged=passed::judge(&step,&around).ok_or("judgment")?;
        if !judged.later && !row.is_subagent() && !row.killed.unwrap_or(true){
            if judged.category==Some(Category::Unknown){r.flag("unknown_tag",judged.unknown_code.is_some())}
            if let Ok(record)=&judged.verdict && !collision && (desktop.is_none() || judged.category==Some(Category::UsageLimit)){
                let c=&record.classified;
                let pool=c.blocked_pool.as_str();
                r.bump("kind",c.category.map_or("unknown",Category::as_str));
                r.bump("pool",pool);
                r.stops.push((pool,c.reset_at));
                r.flag("progress",task::failed_turn_progress(&parsed,e.index,user).is_some());
            }
        }
        inspected.errors.push(judged);
    }
    let w=window::Window{since:SINCE,before:SINCE,every_status:false,known:&Default::default()};
    for line in window::passed_over(&[Some(inspected)],&w).lines{
        if let Some(why)=line.why{r.bump("passed",why.skip.as_str())}
    }
    let open=if collision||row.is_subagent()||continues||running||queued>0{"no"}
        else if row.has_unknown_state(){"no_flag"}
        else if !listing::projection_agrees(Some(&row),Some(&parsed)){"projection_stale"}
        else if !idle{"no"} else if desktop.is_some(){"lock_unknown"}else{"yes"};
    r.bump("open",open);
    let turn=Turns::read(row,parsed,latest.as_ref(),newest,now).and_then(|t|t.latest());
    use app_antigravity::turns::End;
    r.bump("turns",match turn.map(|t|t.status){
        Some(End::Running)=>"running",Some(End::Completed)=>"completed",Some(End::Failed)=>"failed",Some(End::Interrupted)=>"interrupted",_=>"unknown"
    });
    Ok(())
}
