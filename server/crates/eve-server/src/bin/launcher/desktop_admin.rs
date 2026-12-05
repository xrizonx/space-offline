//! Fixed loopback admin bridge for the Windows desktop. No token in argv,
//! stdout, GUI state or a file created by the launcher. Server retains policy.
use std::path::Path;
fn word(s:&str)->bool {
    !s.is_empty() && s.len()<=48 && s.bytes().all(|b|b.is_ascii_alphanumeric() || matches!(b,b'_'|b'-'))
}
fn request(dev:bool,verb:&str,args:&[&str])->Result<(&'static str,&'static str,String),String>{
    let group=|s:&str| if dev {word(s)&&!s.eq_ignore_ascii_case("all")} else {
        (3..=16).contains(&s.len())&&s.bytes().all(|b|b.is_ascii_alphabetic())&&!s.eq_ignore_ascii_case("all")
    };
    let words=match (verb,args){
        ("status",[])=>return Ok(("GET","/api/status",String::new())),
        ("save",[])=>return Ok(("POST","/api/action/save","{}".into())),
        ("list",[])=>"list".to_owned(),
        ("despawn"|"pause"|"resume",[g]) if group(g)=>format!("{verb} {g}"),
        ("spawn"|"restart",[g]) if !dev&&group(g)=>format!("{verb} {g}"),
        ("spawn",[g,side,role,count,skills,ship,rest @ ..]) if dev&&group(g)&&word(side)&&word(role)&&word(skills)&&word(ship)&&count.parse::<u32>().is_ok_and(|n|(1..=1000).contains(&n))&&
            (rest.is_empty() || (rest.len()==1&&rest[0].parse::<u64>().is_ok_and(|n|n>0)))=>{
            format!("spawn {}",args.join(" "))
        }
        _=>return Err("Invalid or unavailable bot action for selected world".into()),
    };
    Ok(("POST","/api/action/bots",format!("{{\"words\":\"{words}\"}}")))
}

#[cfg(windows)]
fn exchange(root:&Path,pid:u32,dev:bool,verb:&str,args:&[&str])->Result<(),String>{
    use std::{io::{Read,Write},net::{SocketAddr,Ipv4Addr},time::Duration};
    use eve_server::game_clock::clock::{wall,wall_tcp_connect};
    let (method,route,body)=request(dev,verb,args)?;
    if pid==0{return Err("Invalid owned server PID".into());}
    super::windows_control::owned(8090,pid)?;
    let path=super::session_runtime::desktop_control_path(root,dev)?.join("admin.token");
    eve_server::private_acl::verify_file(&path).map_err(|_|"Private admin token verification failed")?;
    let mut token=String::new();
    std::fs::File::open(path).map_err(|_|"Admin token unavailable")?.take(257).read_to_string(&mut token).map_err(|_|"Invalid admin token")?;
    let token=token.trim();
    if !(32..=128).contains(&token.len())||!token.bytes().all(|b|b.is_ascii_hexdigit()){
        return Err("Invalid private admin token".into());
    }
    let addr=SocketAddr::from((Ipv4Addr::LOCALHOST,8090));
    let mut stream=wall_tcp_connect(&addr,Duration::from_secs(2)).map_err(|_|"Admin connection refused")?;
    super::windows_control::owned(8090,pid)?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).map_err(|_|"Admin read timeout unavailable")?;
    stream.set_write_timeout(Some(Duration::from_secs(2))).map_err(|_|"Admin write timeout unavailable")?;
    write!(stream,"{method} {route} HTTP/1.1\r\nHost: 127.0.0.1:8090\r\nX-Admin-Token: {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).map_err(|_|"Admin request failed")?;
    let deadline=wall()+Duration::from_secs(14);
    let mut reply=Vec::new();
    let mut buf=[0u8;4096];
    loop{
        if wall()>=deadline{return Err("Admin response timed out; action may have executed, refresh before retry".into());}
        match stream.read(&mut buf){
            Ok(0)=>break,
            Ok(n)=>{if reply.len()+n>128*1024{return Err("Admin response exceeds limit".into());}reply.extend_from_slice(&buf[..n]);}
            Err(e) if matches!(e.kind(),std::io::ErrorKind::TimedOut|std::io::ErrorKind::WouldBlock)=>continue,
            Err(_)=>return Err("Admin response interrupted; refresh before retry".into()),
        }
    }
    let text=std::str::from_utf8(&reply).map_err(|_|"Invalid admin response")?;
    let (head,body)=text.split_once("\r\n\r\n").ok_or("Incomplete admin response")?;
    let status=head.split_whitespace().nth(1).and_then(|s|s.parse::<u16>().ok()).ok_or("Invalid admin status")?;
    if status!=200{return Err(format!("Server refused {verb} (HTTP {status}); inspect server log/dashboard."));}
    // Status and list are display-only. Mutating responses deliberately omit
    // payloads, which may contain private provisioning details.
    if verb=="status"||verb=="list"{
        if body.contains(token)||body.contains("tokens="){return Err("Private response omitted".into());}
        println!("{body}");
    }else{println!("Server accepted {verb}. Refresh status/list to confirm the resulting state.");}
    Ok(())
}
#[cfg(not(windows))]
fn exchange(_root:&Path,_pid:u32,_dev:bool,_verb:&str,_args:&[&str])->Result<(),String>{
    Err("Windows admin bridge required".into())
}
pub(super) fn run(args:&[std::ffi::OsString])->Option<Result<(),String>>{
    if args.first().and_then(|a|a.to_str())!=Some("desktop-admin"){return None;}
    Some((||{
        let [_,root,pid,mode,verb,rest @ ..]=args else{return Err("Invalid desktop admin request".into());};
        let pid=pid.to_str().and_then(|s|s.parse::<u32>().ok()).ok_or("Invalid PID")?;
        let dev=match mode.to_str(){Some("admin")=>false,Some("dev")=>true,_=>return Err("Administration mode required".into())};
        let verb=verb.to_str().ok_or("Invalid action")?;
        let rest=rest.iter().map(|s|s.to_str().ok_or("Invalid action field")).collect::<Result<Vec<_>,_>>()?;
        // Validate before the OS query on all targets.
        request(dev,verb,&rest)?;
        exchange(Path::new(root),pid,dev,verb,&rest)
    })())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn production_and_developer_are_separate(){
        assert!(request(false,"spawn",&["Miner"]).is_ok());
        assert!(request(false,"spawn",&["Miner","red","mine","3","role","Hulk"]).is_err());
        assert!(request(false,"despawn",&["all"]).is_err());
        assert!(request(true,"spawn",&["Miner","red","mine","3","role","Hulk","30000042"]).is_ok());
        assert!(request(true,"spawn",&["Miner","red","mine","1001","role","Hulk"]).is_err());
        assert!(request(true,"spawn",&["Miner","red","mine","3","role","Hulk","bad"]).is_err());
        assert!(request(true,"despawn",&["a\"b"]).is_err());
        assert!(request(false,"save",&[]).is_ok());
    }
}
