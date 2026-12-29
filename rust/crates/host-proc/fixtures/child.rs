#![windows_subsystem="windows"]
//! Start only the next program supplied by the test. No inherited console or argument logging.
use std::{env,fs,os::windows::process::CommandExt,path::PathBuf,process::Command,thread::sleep,time::{Duration,Instant}};
fn main(){
    let mut args=env::args_os().skip(1);
    let Some(root)=args.next().map(PathBuf::from) else{return;};
    let level=args.next().unwrap().to_str().unwrap().parse::<u32>().unwrap();
    let mut child=if let Some(image)=args.next().filter(|s|s!="-"){
        sleep(Duration::from_millis(15));
        Some(Command::new(image).arg(&root).arg((level+1).to_string()).args(args.take_while(|s|s!="-"))
             .creation_flags(0x08000000).spawn().unwrap())
    }else{None};
    let pid=std::process::id();
    fs::write(root.join(level.to_string()),pid.to_string()).unwrap();
    let start=Instant::now();
    while start.elapsed()<Duration::from_secs(15){
        if root.join(format!("exit-{pid}")).exists(){return;}
        if root.join(format!("stop-{pid}")).exists(){break;}
        sleep(Duration::from_millis(8));
    }
    if let Some(child)=child.as_mut(){
        for _ in 0..100{
            if child.try_wait().unwrap().is_some(){return;}
            sleep(Duration::from_millis(10));
        }
        let _=child.kill();
    }
}
