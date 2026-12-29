use antigravity_io::{files::{self,Sharing},relay::status_in};
use app_antigravity::{forbidden::is_forbidden,readiness::{compat,plugin::*}};
use serde_json::{Value,json};
use std::{fs,os::windows::fs::MetadataExt,path::{Component,Path,Prefix}};

// Check parents first. A path copied out of a summary must never select a share.
pub fn plain(path:&Path)->bool{
    let Ok(path)=std::path::absolute(path) else{return false};
    matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
    && path.to_str().is_some_and(|s| !is_forbidden(s,false))
    && path.ancestors().collect::<Vec<_>>().into_iter().rev().all(|p|match fs::symlink_metadata(p){
        Ok(m)=>m.file_attributes() & 0x400 == 0,
        Err(e)=>e.kind()==std::io::ErrorKind::NotFound,
    })
}

pub fn relay(home:&Path,now:f64)->Value {
    let root=home.join("relay");
    if !plain(&root.join("heartbeat.json")){return json!("unknown")}
    json!(status_in(&root,||now).as_str())
}

pub fn plugin(root:&Path,home:&Path)->Value{
    let dir=root.join("antigravity-auto-resume");
    let file=dir.join("plugin.json");
    let side=dir.join("sidecars/relay/sidecar.json");
    if !plain(&side)|| !plain(&file){return json!("unreadable")}
    if matches!(dir.try_exists(),Ok(false)){return json!("missing")}
    let plugin=files::read(&file,65536,Sharing::Everyone).ok();
    let sidecar=files::read(&side,65536,Sharing::Everyone).ok();
    let same_home=sidecar.as_deref().and_then(bound_home).map(|bound|{
        std::path::absolute(home).ok().and_then(|p|p.to_str().map(|s|s.eq_ignore_ascii_case(&bound))).unwrap_or(false)
    });
    json!(plugin_copy(PluginFolder::There{plugin_json:plugin.as_deref(),sidecar_json:sidecar.as_deref(),same_home},Edition::Standard).as_str())
}

pub fn program(root:&Path)->Value{
    use host_proc::trust::{Trust,Verdict};
    let file=root.join("Programs/Antigravity/Antigravity.exe");
    let found=if plain(&file){file.try_exists().ok()}else{None};
    let signed=match found{
        Some(true)=>match Trust::default().check(&file,"Antigravity.exe","Google LLC"){
            Verdict::Trusted=>Some(true),Verdict::Refused=>Some(false),Verdict::Unknown=>None,
        },
        other=>other,
    };
    let version=signed.filter(|yes|*yes).and_then(|_|host_proc::antigravity::installed_version(&file));
    let data=serde_json::from_slice(include_bytes!("../../../../src/antigravity_auto_resume/data/antigravity_compat.json")).ok();
    json!({"found":found,"signed":signed,"version":version.is_some(),"compat":compat::verdict_for(version.as_deref(),data.as_ref()).as_str()})
}
