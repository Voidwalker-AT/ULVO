use super::super::*;
use std::{io::{Read,Write},net::TcpListener,process::{Command,Stdio,Child},time::{SystemTime,UNIX_EPOCH}};
struct OwnedChild(Child);
impl Drop for OwnedChild{fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}}
#[test]
fn verified_metadata_wrong_native_peer_withholds_token_on_wire(){
    let audit_buf=std::env::var_os("ULVO_PHASE4_TCP_AUDIT_ROOT").map(PathBuf::from).unwrap_or_else(||std::env::temp_dir().join("ulvo_phase4_tcp_reliability_repair")); let audit=audit_buf.as_path(); ulvo_adapters::reject_links(audit).unwrap();
    fs::create_dir_all(audit).unwrap();ulvo_adapters::reject_links(audit).unwrap();
    let root=audit.join(format!("_wire_{}_{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));fs::create_dir(&root).unwrap();
    fs::write(root.join("OWNER"),b"ULVO_PHASE4R_WIRE_FIXTURE").unwrap();
    let mut child=OwnedChild(Command::new(std::env::current_exe().unwrap()).args(["--exact","agent_process::native::tests::process_lifetime_child","--test-threads=1"])
        .env("ULVO_NATIVE_HANDLE_TEST_CHILD","1").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
    let process=AgentProcess::open(child.0.id()).unwrap();
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();let port=listener.local_addr().unwrap().port();
    let (exe_id,_)=ulvo_adapters::query_file_identity_and_size(&process.executable).unwrap();let vault=root.canonicalize().unwrap();let (vault_id,_)=ulvo_adapters::query_file_identity_and_size(&vault).unwrap();
    let identity=AgentIdentity {protocol:2,instance_id:"a".repeat(64),pid:process.pid,created:process.created,executable:process.executable.clone(),
        executable_volume:exe_id.volume_serial_number,executable_index:exe_id.file_index,vault_root:vault,vault_volume:vault_id.volume_serial_number,vault_index:vault_id.file_index,port};
    let server=AgentIpcServer::new(&root);
    // A fixture-only credential exists so a premature body write would be
    // observable; never print or export its value.
    fs::write(&server.token_path,"fixture-only-no-production-authority").unwrap();
    let publish=|id:&AgentIdentity|{
        fs::write(&server.instance_path,serde_json::to_vec(id).unwrap()).unwrap();fs::write(&server.pid_path,id.pid.to_string()).unwrap();fs::write(&server.port_path,id.port.to_string()).unwrap();
    };
    publish(&identity);assert!(server.verified_agent().is_ok(),"metadata/held child identity must pass before socket ownership is challenged");
    let mut stale=identity.clone();stale.created=stale.created.checked_add(1).unwrap();publish(&stale);
    assert!(server.send_request(AgentAction::Ping).is_err());listener.set_nonblocking(true).unwrap();assert!(listener.accept().is_err(),"changed creation identity must not connect");
    listener.set_nonblocking(false).unwrap();publish(&identity);
    let reader=std::thread::spawn(move||{let (mut stream,_)=listener.accept().unwrap();stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();let mut bytes=Vec::new();stream.read_to_end(&mut bytes).unwrap();bytes});
    let result=server.send_request(AgentAction::Ping);assert!(result.as_ref().is_err_and(|e|e.contains("connected endpoint is not owned")),"expected native owner rejection, got {result:?}");
    let bytes=reader.join().unwrap();assert!(bytes==b"{","only public probe may precede native peer proof; received length {}",bytes.len());
    println!("tcp_wire_negative={}",serde_json::json!({"wrong_native_owner_rejected":true,"changed_creation_identity_rejected_before_connect":true,"wire_bytes":bytes.len(),"only_public_prefix":true,"token_transmitted":false,"root":root}));
    child.0.stdin.take().unwrap().write_all(b"x").unwrap();assert!(child.0.wait().unwrap().success());
}
