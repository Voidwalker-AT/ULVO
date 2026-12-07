use super::*;
use std::{cell::RefCell,net::{SocketAddrV4,TcpStream},time::Instant};
thread_local!{static TRACE:RefCell<Option<Vec<serde_json::Value>>>=const {RefCell::new(None)};}
// One-shot test scheduling point; it cannot supply or override ownership.
thread_local!{static BEFORE_FINAL_LIVENESS:RefCell<Option<Box<dyn FnOnce()>>>=const {RefCell::new(None)};}
pub(super) fn before_final_liveness(){
    let hook=BEFORE_FINAL_LIVENESS.with(|h|h.borrow_mut().take());
    if let Some(hook)=hook{hook();}
}
fn update(f:impl FnOnce(&mut serde_json::Value)){
    TRACE.with(|t|{if let Some(row)=t.borrow_mut().as_mut().and_then(|v|v.last_mut()){f(row);}});
}
pub(super) fn attempt(process:&AgentProcess,local:SocketAddrV4,peer:SocketAddrV4){
    TRACE.with(|t|{if let Some(rows)=t.borrow_mut().as_mut(){if rows.len()<512{rows.push(serde_json::json!({
        "expected_pid":process.pid,"expected_created":process.created,"client":local.to_string(),"server":peer.to_string(),"native_query_class":TCP_TABLE_OWNER_PID_CONNECTIONS,
        "expected_server_local_addr_native":u32::from_ne_bytes(peer.ip().octets()),"expected_server_remote_addr_native":u32::from_ne_bytes(local.ip().octets()),
        "queries":[],"flow_rows":[]}));}}});
}
pub(super) fn size_query(status:u32,size:u32){update(|r|{r["size_query_status"]=status.into();r["required_bytes"]=size.into();});}
pub(super) fn table_query(status:u32,allocated:u32,returned:u32){update(|r|r["queries"].as_array_mut().unwrap().push(serde_json::json!({"status":status,"allocated_bytes":allocated,"returned_bytes":returned})));}
pub(super) fn rows(count:u32,rows:&[MibTcpRowOwnerPid],local:SocketAddrV4,peer:SocketAddrV4,pid:u32){
    let tuple=|r:&MibTcpRowOwnerPid,a:SocketAddrV4,b:SocketAddrV4|r.dw_local_addr==u32::from_ne_bytes(a.ip().octets())
        &&u16::from_be((r.dw_local_port&0xffff)as u16)==a.port()&&r.dw_remote_addr==u32::from_ne_bytes(b.ip().octets())
        &&u16::from_be((r.dw_remote_port&0xffff)as u16)==b.port();
    let filtered:Vec<_>=rows.iter().filter(|r|tuple(r,peer,local)||tuple(r,local,peer)).take(8).map(|r|serde_json::json!({
        "state":r.dw_state,"local_addr_native":r.dw_local_addr,"local_port_raw":r.dw_local_port,"local_port":u16::from_be((r.dw_local_port&0xffff)as u16),
        "remote_addr_native":r.dw_remote_addr,"remote_port_raw":r.dw_remote_port,"remote_port":u16::from_be((r.dw_remote_port&0xffff)as u16),
        "owner_pid":r.dw_owning_pid,"server_side":tuple(r,peer,local),"expected_pid_matches":r.dw_owning_pid==pid})).collect();
    update(|r|{r["table_entry_count"]=count.into();r["server_tuple_rows"]=rows.iter().filter(|r|tuple(r,peer,local)).count().into();
        r["established_server_rows"]=rows.iter().filter(|r|tuple(r,peer,local)&&r.dw_state==5).count().into();
        r["matching_owner_server_rows"]=rows.iter().filter(|r|tuple(r,peer,local)&&r.dw_state==5&&r.dw_owning_pid==pid).count().into();r["flow_rows"]=filtered.into();});
}
pub(super) fn observe(process:&AgentProcess,stream:&TcpStream,timeout:Duration)->(Result<(),String>,serde_json::Value){
    TRACE.with(|t|*t.borrow_mut()=Some(Vec::new()));let start=Instant::now();let result=process.owns_connection(stream,timeout);
    let elapsed=start.elapsed();let trace=TRACE.with(|t|t.borrow_mut().take().unwrap());
    let fresh=AgentProcess::open(process.pid);let identity_unchanged=fresh.as_ref().is_ok_and(|p|p.created==process.created&&path_key(&p.executable)==path_key(&process.executable));
    let report=serde_json::json!({"result":result,"elapsed_us":elapsed.as_micros(),"deadline_ms":timeout.as_millis(),"attempts":trace.len(),"snapshots":trace,
        "process_alive_after":process.exited(Duration::ZERO).map(|v|!v),"identity_unchanged_after":identity_unchanged,
        "scope":"test-owned exact loopback flow only; no credentials or unrelated endpoints; cfg(test) instrumentation does not change authorization"});
    (result,report)
}
fn external_observation(process:&AgentProcess,client:&TcpStream)->Option<serde_json::Value>{
    let root=std::path::PathBuf::from(std::env::var_os("ULVO_TCP_DIAGNOSTIC_ROOT")?);
    ulvo_adapters::reject_links(&root).unwrap();let root=root.canonicalize().unwrap();
    let audit=std::path::Path::new("E:/Workspace/Audits/ULVO/Phase4TCPReliabilityRepair").canonicalize().unwrap();assert!(root.starts_with(audit));
    let marker=root.join("OWNER");ulvo_adapters::reject_links(&marker).unwrap();assert!(std::fs::metadata(&marker).unwrap().len()<=256);
    assert!(std::fs::read_to_string(marker).unwrap().starts_with("ULVO_PHASE4R_"));
    let local=client.local_addr().unwrap();let peer=client.peer_addr().unwrap();let name=format!("flow-{}-{}",process.pid,local.port());
    let request=root.join(format!("{name}.request.json"));assert!(!request.exists());
    std::fs::write(&request,serde_json::to_vec(&serde_json::json!({"pid":process.pid,"created":process.created,"client":local.to_string(),"server":peer.to_string(),"sockets_held":true})).unwrap()).unwrap();
    let response=root.join(format!("{name}.response.json"));let deadline=Instant::now()+Duration::from_secs(8);
    while !response.exists(){if Instant::now()>=deadline{return Some(serde_json::json!({"external_observation":"TIMED_OUT"}));}std::thread::sleep(Duration::from_millis(5));}
    Some(serde_json::from_slice(&std::fs::read(response).unwrap()).unwrap())
}

#[test]
fn tcp_fixture_child(){
    if std::env::var_os("ULVO_TCP_NATIVE_CHILD").is_none(){return;}
    use std::{net::TcpListener,io::{Read,Write}};
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();
    println!("tcp_child_ready={}",listener.local_addr().unwrap().port());std::io::stdout().flush().unwrap();
    let (mut server,_)=listener.accept().unwrap();server.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let mut byte=[0];server.read_exact(&mut byte).unwrap();assert_eq!(byte,[b'{']);server.write_all(b"!").unwrap();
    std::io::stdin().read_exact(&mut [0]).unwrap();drop(server);drop(listener);
}
struct ChildFlow{child:std::process::Child,process:AgentProcess,client:TcpStream}
impl Drop for ChildFlow{fn drop(&mut self){let _=self.child.kill();let _=self.child.wait();}}
fn child_flow()->ChildFlow{
    use std::{process::{Command,Stdio},io::{BufRead,Read,Write},sync::mpsc};
    let mut child=Command::new(std::env::current_exe().unwrap()).args(["--exact","agent_process::native::diagnostics::tcp_fixture_child","--nocapture","--test-threads=1"])
        .env("ULVO_TCP_NATIVE_CHILD","1").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let stdout=child.stdout.take().unwrap();let (tx,rx)=mpsc::channel();std::thread::spawn(move||{for line in std::io::BufReader::new(stdout).lines(){let line=line.unwrap();if let Some((_,port))=line.split_once("tcp_child_ready="){let _=tx.send(port.trim().parse::<u16>().unwrap());} /* drain through harness completion */ }});
    let port=match rx.recv_timeout(Duration::from_secs(5)){Ok(port)=>port,Err(error)=>{let _=child.kill();let _=child.wait();panic!("owned child readiness: {error}");}};
    let process=AgentProcess::open(child.id()).unwrap();assert_eq!(path_key(&process.executable),path_key(&std::env::current_exe().unwrap()));
    let mut client=TcpStream::connect(("127.0.0.1",port)).unwrap();client.set_read_timeout(Some(Duration::from_secs(3))).unwrap();client.write_all(b"{").unwrap();
    let mut ack=[0];client.read_exact(&mut ack).unwrap();assert_eq!(ack,[b'!']);ChildFlow{child,process,client}
}
#[test]
fn genuine_child_owner_control(){
    use std::io::Write;
    let mut flow=child_flow();let (result,report)=observe(&flow.process,&flow.client,Duration::from_secs(1));
    println!("tcp_genuine_child={report}");
    if std::env::var_os("ULVO_TCP_DIAGNOSTIC_ROOT").is_some(){println!("tcp_genuine_child_external={:?}",external_observation(&flow.process,&flow.client));}
    flow.child.stdin.take().unwrap().write_all(b"x").unwrap();assert!(flow.child.wait().unwrap().success());
    assert!(result.is_ok(),"genuine child Native ownership: {result:?}");
}

#[test]
fn native_row_negative_controls_preserve_exact_established_server_gate(){
    let local=SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST,51001);let peer=SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST,51000);
    let good=MibTcpRowOwnerPid {dw_state:5,dw_local_addr:u32::from_ne_bytes(peer.ip().octets()),dw_local_port:peer.port().to_be() as u32,
        dw_remote_addr:u32::from_ne_bytes(local.ip().octets()),dw_remote_port:local.port().to_be() as u32,dw_owning_pid:42};
    assert!(owns_row(&good,local,peer,42));
    for state in [0,1,2,3,4,6,7,8,9,10,11,12,u32::MAX]{let mut row=good;row.dw_state=state;assert!(!owns_row(&row,local,peer,42),"unexpected state {state}");}
    for field in ["local-address","remote-address","listening-port","client-port","pid","client-row"]{
        let mut row=good;match field {"local-address"=>row.dw_local_addr=0,"remote-address"=>row.dw_remote_addr=0,
            "listening-port"=>row.dw_local_port=1,"client-port"=>row.dw_remote_port=1,"pid"=>row.dw_owning_pid=43,
            _=>{std::mem::swap(&mut row.dw_local_port,&mut row.dw_remote_port);}}
        assert!(!owns_row(&row,local,peer,42),"{field}");
    }
}
#[test]
fn genuine_wrong_process_closed_flow_and_exited_identity_fail_closed(){
    use std::io::Write;
    let mut a=child_flow();let mut b=child_flow();
    let (wrong,report)=observe(&b.process,&a.client,Duration::from_millis(50));println!("tcp_wrong_genuine_process={report}");assert!(wrong.is_err());
    a.child.stdin.take().unwrap().write_all(b"x").unwrap();assert!(a.child.wait().unwrap().success());
    let (exited,report)=observe(&a.process,&a.client,Duration::from_millis(50));println!("tcp_exited_process={report}");assert!(exited.is_err());
    let current=AgentProcess::open(std::process::id()).unwrap();let (closed,report)=observe(&current,&a.client,Duration::from_millis(50));println!("tcp_closed_server_flow={report}");assert!(closed.is_err());
    b.child.stdin.take().unwrap().write_all(b"x").unwrap();assert!(b.child.wait().unwrap().success());
}
#[test]
fn unsupported_ipv6_information_is_not_ipv4_ownership(){
    let listener=std::net::TcpListener::bind("[::1]:0").unwrap();let client=TcpStream::connect(listener.local_addr().unwrap()).unwrap();let (_server,_)=listener.accept().unwrap();
    let process=AgentProcess::open(std::process::id()).unwrap();assert!(process.owns_connection(&client,Duration::from_millis(50)).is_err());
}

#[test]
fn genuine_server_exit_after_native_match_is_rejected(){
    use std::io::Write;
    let mut flow=child_flow();let client=flow.client.try_clone().unwrap();let process=AgentProcess::open(flow.process.pid).unwrap();
    BEFORE_FINAL_LIVENESS.with(|h|*h.borrow_mut()=Some(Box::new(move||{
        flow.child.stdin.take().unwrap().write_all(b"x").unwrap();
        assert!(flow.child.wait().unwrap().success());
        assert!(flow.process.exited(Duration::ZERO).unwrap());
    })));
    let (result,report)=observe(&process,&client,Duration::from_secs(1));
    let unused=BEFORE_FINAL_LIVENESS.with(|h|h.borrow_mut().take());
    assert!(unused.is_none(),"native match must reach the final liveness check");
    println!("tcp_exit_after_native_match={report}");
    assert!(result.as_ref().is_err_and(|e|e=="agent exited during TCP ownership verification"),"{result:?}");
    assert!(process.exited(Duration::ZERO).unwrap());
}

#[test]
fn closed_flow_is_not_authorized_by_new_same_process_connection(){
    use std::{io::Read,net::{Shutdown,TcpListener}};
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();let endpoint=listener.local_addr().unwrap();
    let mut old=TcpStream::connect(endpoint).unwrap();let (server,_)=listener.accept().unwrap();
    let process=AgentProcess::open(std::process::id()).unwrap();
    assert!(process.owns_connection(&old,Duration::from_secs(1)).is_ok());
    server.shutdown(Shutdown::Both).unwrap();drop(server);
    old.set_read_timeout(Some(Duration::from_secs(1))).unwrap();assert_eq!(old.read(&mut [0]).unwrap(),0);
    let new=TcpStream::connect(endpoint).unwrap();let (_new_server,_)=listener.accept().unwrap();
    assert_ne!(old.local_addr().unwrap(),new.local_addr().unwrap());
    assert!(process.owns_connection(&new,Duration::from_secs(1)).is_ok());
    let (result,report)=observe(&process,&old,Duration::from_millis(50));
    println!("tcp_closed_replaced_same_process={report}");assert!(result.is_err());
    assert!(!process.exited(Duration::ZERO).unwrap());
}

#[test]
fn controlled_ownership_matrix(){
    use std::{io::{Read,Write},net::TcpListener,sync::{Arc,Barrier}};
    let trials=std::env::var("ULVO_TCP_DIAGNOSTIC_TRIALS").ok().and_then(|v|v.parse::<usize>().ok()).unwrap_or(1).min(8);
    let parallel=std::env::var("ULVO_TCP_DIAGNOSTIC_PARALLEL").ok().and_then(|v|v.parse::<usize>().ok()).unwrap_or(1).clamp(1,4);
    let mut reports=Vec::new();
    for trial in 0..trials{
        let barrier=Arc::new(Barrier::new(parallel));let mut workers=Vec::new();
        for worker in 0..parallel{let barrier=barrier.clone();workers.push(std::thread::spawn(move||{
            let listener=TcpListener::bind("127.0.0.1:0").unwrap();let mut client=TcpStream::connect(listener.local_addr().unwrap()).unwrap();let (mut server,_)=listener.accept().unwrap();
            let process=AgentProcess::open(std::process::id()).unwrap();barrier.wait();
            let (before,raw)=observe(&process,&client,Duration::from_secs(1));
            // Controlled intervention matches the existing production exchange:
            // exactly one public JSON byte; no token/action/private payload.
            client.write_all(b"{").unwrap();let (after,probe)=observe(&process,&client,Duration::from_secs(1));
            server.set_read_timeout(Some(Duration::from_secs(1))).unwrap();let mut prefix=[0u8;1];let read_start=Instant::now();let received=server.read_exact(&mut prefix);let read_us=read_start.elapsed().as_micros();
            let (ready,application)=observe(&process,&client,Duration::from_secs(1));
            let external=if ready.is_err()||std::env::var_os("ULVO_TCP_EXTERNAL_ALL").is_some(){external_observation(&process,&client)}else{None};
            let row=serde_json::json!({"trial":trial,"worker":worker,"passive":raw,"after_public_probe":probe,"after_server_read":application,
                "passive_ok":before.is_ok(),"probe_ok":after.is_ok(),"server_read_ok":received.is_ok()&&prefix==[b'{'],"server_read_us":read_us,"application_ready_ok":ready.is_ok(),"external":external,"listener_and_server_held":true});
            drop(server);drop(client);drop(listener);row
        }));}
        for worker in workers{reports.push(worker.join().unwrap());}
    }
    println!("tcp_controlled_matrix={}",serde_json::to_string(&reports).unwrap());
    // This is a diagnostic comparison, not a substitute for the original
    // failing property; all outcomes are recorded without manufacturing PASS.
}
