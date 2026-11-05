//! Controlled lifecycle adversary; never a production agent.
//! Compile with existing workspace rlibs. A fixture marker is mandatory.
use std::{fs, io::{BufRead, BufReader, Write}, net::TcpListener, path::PathBuf, time::{Duration, Instant}};
use ulvo_services::AgentIdentity;
fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    let vault = PathBuf::from(args[args.iter().position(|v| v == "--vault").unwrap() + 1].clone());
    let parent = vault.parent().unwrap();
    assert_eq!(fs::read_to_string(parent.join(".ulvo-lifecycle-fixture")).unwrap(), "owned-test-only");
    let mode = std::env::var("ULVO_AGENT_TEST_FAULT").unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let release = || vault.join("fault-release").exists() || Instant::now() >= deadline;
    let executable = std::env::current_exe().unwrap().canonicalize().unwrap();
    let created = ulvo_adapters::get_process_creation_time(std::process::id()).unwrap();
    fs::write(vault.join("fault-process.json"), serde_json::to_vec(&serde_json::json!({"pid":std::process::id(),"created":created,"executable":executable})).unwrap()).unwrap();
    if mode == "early_exit" { std::process::exit(7); }
    let _lock = ulvo_adapters::EnvironmentFileLock::acquire(&vault.join("agent.lock"), 100).unwrap();
    if mode == "never_ready" {
        while !release() { std::thread::sleep(Duration::from_millis(20)); }
        return;
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let actual = listener.local_addr().unwrap().port();
    let wrong_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = if mode == "wrong_port" { wrong_listener.local_addr().unwrap().port() } else { actual };
    let (exe_id, _) = ulvo_adapters::query_file_identity_and_size(&executable).unwrap();
    let vault = vault.canonicalize().unwrap();
    let (vault_id, _) = ulvo_adapters::query_file_identity_and_size(&vault).unwrap();
    let identity = AgentIdentity { protocol:2, instance_id:"a".repeat(64),pid:std::process::id(),created,executable,
        executable_volume:exe_id.volume_serial_number,executable_index:exe_id.file_index,
        vault_root:vault.clone(),vault_volume:vault_id.volume_serial_number,vault_index:vault_id.file_index,port };
    let token = fs::read_to_string(vault.join("agent.token")).unwrap();
    fs::write(vault.join("agent.port"),port.to_string()).unwrap();
    fs::write(vault.join("agent.pid"),std::process::id().to_string()).unwrap();
    fs::write(vault.join("fault-actual-port"),actual.to_string()).unwrap();
    fs::write(vault.join("agent.instance.json"),serde_json::to_vec(&identity).unwrap()).unwrap();
    while !release() {
        match listener.accept() {
            Ok((mut stream,_)) => {
                stream.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
                stream.set_write_timeout(Some(Duration::from_millis(300))).unwrap();
                let mut text=String::new();
                if BufReader::new(&mut stream).read_line(&mut text).is_err() { continue; }
                let Ok(req)=serde_json::from_str::<serde_json::Value>(&text) else { continue };
                if mode=="slow_response" { while !release() {std::thread::sleep(Duration::from_millis(20));} continue; }
                let action=req["action"]["action"].as_str().unwrap_or("");
                let mut reply_id=identity.clone();if mode=="wrong_instance" {reply_id.instance_id="b".repeat(64);}
                let valid=req["auth_token"].as_str()==Some(token.trim());
                let success=valid && !(action=="shutdown" && mode=="reject_shutdown");
                let data=serde_json::json!({"pid":identity.pid,"vault_root":vault,"active_leases":0,"operational":mode!="not_operational"});
                let reply=serde_json::json!({"success":success,"message":"controlled lifecycle fixture","data":data,"identity":reply_id});
                let _=stream.write_all(&serde_json::to_vec(&reply).unwrap());
                if mode=="exit_on_status" && action=="status" {return;}
                if action=="shutdown" && success && mode!="ignore_shutdown" {return;}
            }
            Err(e) if e.kind()==std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(10)),
            Err(e)=>panic!("fixture listener failed: {e}"),
        }
    }
}
