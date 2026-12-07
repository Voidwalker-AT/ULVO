use super::*;
use std::{path::PathBuf,sync::{Arc,Barrier,atomic::AtomicUsize},process::Command};
use std::os::windows::process::CommandExt;
use ulvo_core::{Abi,Architecture,Backend,Ecosystem,Ownership,Platform,Provenance,ResourceKind,UnifiedResourceRecord,VerificationStatus};
use std::sync::atomic::AtomicU64;
static NEXT:AtomicU64=AtomicU64::new(1);
const OWNER:&str="ULVO_PHASE3_COORDINATION_FIXTURE";
fn payload()->Vec<u8>{(0..128*1024).map(|i|(i%251) as u8).collect()}
fn resource(hash:&str)->Resource{
    let mut r=Resource::new(ResourceKind::SharedLibrary,Ecosystem::Python,"fixture",Some("1.0".into()),Platform::Windows,
        Architecture::X86_64,Backend::Windows,Abi::None,None,Some("uv".into()),Ownership::Managed,VerificationStatus::Verified,
        Some(Provenance {source_type:"isolated-fixture-producer".into(),canonical_url:None,expected_sha256:Some(hash.into()),actual_sha256:None,manifest_path:None,notes:None}),vec![]);
    r.storage_profile=Some(UnifiedResourceRecord::new("fixture==1.0","uv",true));r
}
fn facts()->Vec<(Facet,String)>{vec![(Facet::PackageIdentity,"fixture==1.0".into()),(Facet::TrustScope,"fixture-producer".into()),
    (Facet::PythonInterpreter,"cp311".into()),(Facet::WheelTag,"py3-none-any".into()),(Facet::NativeStoreScope,"fixture-native-domain".into()),(Facet::CompilerConfiguration,"configuration-a".into())]}
fn request_for(r:&Resource,facts:&[(Facet,String)],hash:&str)->Result<AcquisitionRequest,AcquisitionError>{
    let f:Vec<_>=facts.iter().map(|(k,v)|(*k,v.as_str())).collect();
    AcquisitionRequest::new(&ResourceRequest {query:&r.name,required:Some(r),exact_id:None,profile:canonical::Profile::PythonWheel,
        facts:&f,content:Some(ContentIdentity {representation:Representation::Archive,sha256:hash})},payload().len() as u64,true,true)
}
fn request()->AcquisitionRequest{let hash=sha256_hex(&payload());request_for(&resource(&hash),&facts(),&hash).unwrap()}
fn root(label:&str)->PathBuf{
    std::env::temp_dir().join(format!("ulvo-acquire-{label}-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)))
}
fn coordinator(label:&str)->FixtureCoordinator{FixtureCoordinator::create(&root(label),OWNER).unwrap()}
fn control(flag:&AtomicBool)->WaitControl<'_>{WaitControl {timeout:Duration::from_secs(5),cancelled:flag}}
#[test]fn identity_is_semantic_complete_and_order_stable(){
    let h=sha256_hex(&payload());let r=resource(&h);let f=facts();let first=request_for(&r,&f,&h).unwrap();
    let mut reversed=f.clone();reversed.reverse();assert_eq!(first.key(),request_for(&r,&reversed,&h).unwrap().key());
    let mut relocated=r.clone();relocated.installation_path=Some("E:/different/location".into());
    relocated.storage_profile.as_mut().unwrap().ntfs_file_index=Some(999);
    assert_eq!(first.key(),request_for(&relocated,&f,&h).unwrap().key());
    let mut same=r.clone();same.name="FIXTURE".into();same.version=Some(" 1.0 ".into());same.provenance.as_mut().unwrap().source_type=" isolated-fixture-producer ".into();
    assert_eq!(first.key(),request_for(&same,&f,&h).unwrap().key());
    for field in ["abi","version","hash","configuration","runtime"]{
        let mut r=r.clone();let mut f=f.clone();let mut hash=h.clone();
        match field {"abi"=>r.abi=Abi::Msvc,"version"=>r.version=Some("2.0".into()),
            "hash"=>{hash="a".repeat(64);r.provenance.as_mut().unwrap().expected_sha256=Some(hash.clone());},
            "configuration"=>f.iter_mut().find(|(k,_)|*k==Facet::CompilerConfiguration).unwrap().1="configuration-b".into(),
            _=>f.iter_mut().find(|(k,_)|*k==Facet::PythonInterpreter).unwrap().1="cp310".into()}
        assert_ne!(first.key(),request_for(&r,&f,&hash).unwrap().key());
    }
    let mut unknown=f.clone();unknown[0].1="unknown".into();assert!(request_for(&r,&unknown,&h).is_err());
    let mut mutable=r.clone();mutable.storage_profile.as_mut().unwrap().is_immutable=false;assert!(request_for(&mutable,&f,&h).is_err());
    let mut duplicate=f.clone();duplicate.push(duplicate[0].clone());assert!(request_for(&r,&duplicate,&h).is_err());
    let refs:Vec<_>=f.iter().map(|(k,v)|(*k,v.as_str())).collect();
    let raw=ResourceRequest {query:&r.name,required:Some(&r),exact_id:None,profile:canonical::Profile::PythonWheel,facts:&refs,content:Some(ContentIdentity {representation:Representation::Archive,sha256:&h})};
    assert!(matches!(AcquisitionRequest::new(&raw,payload().len() as u64,true,false),Err(AcquisitionError::UntrustedSource)));
    assert!(matches!(AcquisitionRequest::new(&raw,payload().len() as u64,false,true),Err(AcquisitionError::UntrustedSource)));
}
#[test]fn concurrent_requests_have_one_owner_and_private_consumers(){
    let c=Arc::new(coordinator("concurrent"));let r=Arc::new(request());let barrier=Arc::new(Barrier::new(4));let count=Arc::new(AtomicUsize::new(0));
    let mut threads=Vec::new();
    for i in 0..3 {let (c,r,b,n)=(c.clone(),r.clone(),barrier.clone(),count.clone());threads.push(thread::spawn(move||{
        b.wait();let flag=AtomicBool::new(false);let mut acquired=c.acquire(&r,&format!("consumer-{i}"),&control(&flag),|_|{n.fetch_add(1,Ordering::SeqCst);thread::sleep(Duration::from_millis(40));Ok(payload())}).unwrap();
        let receipt=acquired.receipt().clone();let private=FixtureScope::create(&root("private"),OWNER).unwrap();let copied=acquired.copy_private(&private,"consumer.bin").unwrap();
        assert_ne!(copied.file_id,receipt.verification.file_id);assert!(!receipt.physical_sharing_permitted);acquired.finish().unwrap();receipt
    }));}
    barrier.wait();let results:Vec<_>=threads.into_iter().map(|t|t.join().unwrap()).collect();assert_eq!(count.load(Ordering::SeqCst),1);
    assert_eq!(results.iter().filter(|r|r.performed_acquisition).count(),1);assert!(results.iter().all(|r|r.verification.file_id==results[0].verification.file_id));
}
#[test]fn producer_failure_retry_and_tamper_refusal(){
    let c=coordinator("retry");let r=request();let flag=AtomicBool::new(false);
    assert!(matches!(c.acquire(&r,"first",&control(&flag),|_|Err(AcquisitionError::ProducerFailed)),Err(AcquisitionError::ProducerFailed)));
    let result=c.acquire(&r,"second",&control(&flag),|_|Ok(payload())).unwrap();assert_eq!(result.receipt().attempt,2);result.finish().unwrap();
    std::fs::write(c.root().join(r.payload()),vec![0;payload().len()]).unwrap();
    assert!(matches!(c.acquire(&r,"third",&control(&flag),|_|panic!("must not reacquire tampered publication")),Err(AcquisitionError::IntegrityFailure)));
    assert!(matches!(c.acquire(&r,"fourth",&control(&flag),|_|panic!("invalidated")),Err(AcquisitionError::Invalidated)));
    let bad=coordinator("bad-source");assert!(matches!(bad.acquire(&r,"bad",&control(&flag),|_|Ok(vec![0;payload().len()])),Err(AcquisitionError::IntegrityFailure)));
    assert!(!bad.root().join(r.payload()).exists());
}
#[test]fn waiter_timeout_and_cancellation_do_not_steal_owner(){
    let c=coordinator("wait");let r=request();let lock=EnvironmentFileLock::acquire(&c.root().join(format!("{}.lock",r.key)),0).unwrap();
    let flag=AtomicBool::new(false);let short=WaitControl {timeout:Duration::from_millis(15),cancelled:&flag};
    assert!(matches!(c.acquire(&r,"waiter",&short,|_|panic!("not owner")),Err(AcquisitionError::Timeout)));
    flag.store(true,Ordering::Release);assert!(matches!(c.acquire(&r,"cancel",&control(&flag),|_|panic!("cancelled")),Err(AcquisitionError::Cancelled)));drop(lock);
    flag.store(false,Ordering::Release);let result=c.acquire(&r,"retry",&control(&flag),|_|Ok(payload())).unwrap();assert!(result.receipt().performed_acquisition);
    result.finish().unwrap();
    let lock=EnvironmentFileLock::acquire(&c.root().join(format!("{}.lock",r.key)),0).unwrap();
    let cancelled=thread::scope(|scope|{
        let waiter=scope.spawn(||c.acquire(&r,"cancel-during-wait",&control(&flag),|_|panic!("not owner")));
        thread::sleep(Duration::from_millis(20));flag.store(true,Ordering::Release);waiter.join().unwrap()
    });
    assert!(matches!(cancelled,Err(AcquisitionError::Cancelled)));drop(lock);
}
#[test]fn consumers_leases_pins_and_retirement_are_conservative(){
    let c=coordinator("leases");let r=request();let flag=AtomicBool::new(false);let result=c.acquire(&r,"consumer",&control(&flag),|_|Ok(payload())).unwrap();
    c.offline_pin(&r,true).unwrap();assert_eq!(c.request_retirement(&r),Err(AcquisitionError::RetirementBlocked));
    assert_eq!(c.unregister(&r,"consumer"),Err(AcquisitionError::RetirementBlocked));result.finish().unwrap();
    assert_eq!(c.request_retirement(&r),Err(AcquisitionError::RetirementBlocked));c.unregister(&r,"consumer").unwrap();
    assert_eq!(c.request_retirement(&r),Err(AcquisitionError::RetirementBlocked));c.offline_pin(&r,false).unwrap();c.request_retirement(&r).unwrap();
    assert!(c.root().join(r.payload()).exists());assert!(matches!(c.acquire(&r,"new",&control(&flag),|_|panic!()),Err(AcquisitionError::Retired)));
}
#[test]fn unknown_lease_and_external_alias_block_retirement(){
    let c=coordinator("unknown");let r=request();let flag=AtomicBool::new(false);let result=c.acquire(&r,"consumer",&control(&flag),|_|Ok(payload())).unwrap();result.finish().unwrap();
    let mut data=c.read(&r).unwrap();data.canonical.registered_consumers.push("unknown".into());data.canonical.active_leases.push("unknown".into());data.leased_processes.push(LeasedProcess {pid:std::process::id(),process_creation_time:None,owner_token:"unknown".into(),registered_at_unix:0});c.save(&r,&data).unwrap();
    c.reconcile_exited(&r).unwrap();assert!(c.read(&r).unwrap().canonical.active_leases.contains(&"unknown".into()));
    assert_eq!(c.request_retirement(&r),Err(AcquisitionError::RetirementBlocked));
    let c=coordinator("alias");let r=request();let result=c.acquire(&r,"consumer",&control(&flag),|_|Ok(payload())).unwrap();result.finish().unwrap();c.unregister(&r,"consumer").unwrap();
    let external=root("external-alias.bin");std::fs::hard_link(c.root().join(r.payload()),&external).unwrap();
    assert_eq!(c.request_retirement(&r),Err(AcquisitionError::IntegrityFailure));assert!(external.exists());
}
#[test]fn independent_keys_do_not_use_one_global_lock(){
    let c=Arc::new(coordinator("independent"));let a=request();let mut different=facts();different[5].1="another-config".into();let h=sha256_hex(&payload());let b=request_for(&resource(&h),&different,&h).unwrap();
    let rendezvous=Arc::new(AtomicUsize::new(0));let mut handles=Vec::new();for (r,label) in [(a,"a"),(b,"b")] {let c=c.clone();let both=rendezvous.clone();handles.push(thread::spawn(move||{let flag=AtomicBool::new(false);let result=c.acquire(&r,label,&control(&flag),|_|{
        both.fetch_add(1,Ordering::SeqCst);let deadline=Instant::now()+Duration::from_secs(2);
        while both.load(Ordering::SeqCst)<2{assert!(Instant::now()<deadline,"global serialization during producer work");thread::sleep(Duration::from_millis(5));}Ok(payload())
    }).unwrap();result.finish().unwrap();}));}
    for h in handles{h.join().unwrap();}
}
#[test]fn conflicting_state_and_unknown_live_owner_are_not_replayed(){
    let c=coordinator("stale");let r=request();let flag=AtomicBool::new(false);let mut data=AcquisitionRecord::absent(&r);
    data.state=AcquisitionState::Acquiring;data.attempts=1;data.owner=Some(LeasedProcess {pid:std::process::id(),process_creation_time:None,owner_token:"unknown".into(),registered_at_unix:0});
    {let _lock=c.lock(&r,&control(&flag)).unwrap();c.save(&r,&data).unwrap();}
    assert!(matches!(c.acquire(&r,"consumer",&control(&flag),|_|panic!()),Err(AcquisitionError::RecoveryRequired)));
    data.canonical.abi=Abi::Msvc;c.save(&r,&data).unwrap();assert!(matches!(c.acquire(&r,"consumer",&control(&flag),|_|panic!()),Err(AcquisitionError::Conflict)));
    data.canonical.abi=r.resource.abi.clone();data.key="incorrect-key".into();c.save(&r,&data).unwrap();assert!(matches!(c.acquire(&r,"consumer",&control(&flag),|_|panic!()),Err(AcquisitionError::Conflict)));
    data.key=r.key.clone();data.owner=None;data.canonical.registered_consumers=vec!["duplicate".into(),"duplicate".into()];
    c.save(&r,&data).unwrap();assert!(matches!(c.read(&r),Err(AcquisitionError::Conflict)));
    data.canonical.registered_consumers=vec!["consumer".into()];data.canonical.active_leases=vec!["consumer".into()];
    c.save(&r,&data).unwrap();assert!(matches!(c.read(&r),Err(AcquisitionError::Conflict)),"active/process lease tokens must agree");
    let bounded=coordinator("metadata-residue");bounded.offline_pin(&r,false).unwrap();
    for index in 0..257{OpenOptions::new().write(true).create_new(true).open(bounded.root().join(format!("retained-{index}"))).unwrap();}
    assert_eq!(bounded.offline_pin(&r,true),Err(AcquisitionError::Capacity),"existing-key saves must refuse accumulated residue");
}
#[test]fn concurrent_new_key_admission_cannot_exceed_budget(){
    let c=Arc::new(coordinator("capacity"));let hash=sha256_hex(&payload());
    let variant=|index:usize|{let mut r=resource(&hash);r.version=Some(format!("1.{index}"));let mut f=facts();f[0].1=format!("fixture==1.{index}");request_for(&r,&f,&hash).unwrap()};
    for index in 0..15{c.offline_pin(&variant(index),false).unwrap();}
    let barrier=Arc::new(Barrier::new(3));let mut jobs=Vec::new();
    for index in 15..17{let c=c.clone();let b=barrier.clone();let r=variant(index);jobs.push(thread::spawn(move||{
        b.wait();let flag=AtomicBool::new(false);match c.acquire(&r,"race",&control(&flag),|_|Ok(payload())){Ok(a)=>{a.finish().unwrap();Ok(())},Err(e)=>Err(e)}
    }));}
    barrier.wait();let results:Vec<_>=jobs.into_iter().map(|j|j.join().unwrap()).collect();assert_eq!(results.iter().filter(|r|r.is_ok()).count(),1);
    assert!(results.contains(&Err(AcquisitionError::Capacity)));
    let slots=std::fs::read_dir(c.root()).unwrap().filter(|e|{let n=e.as_ref().unwrap().file_name();let n=n.to_string_lossy();n.len()==69&&n.ends_with(".lock")}).count();assert_eq!(slots,16);
}

fn child(c:&FixtureCoordinator,mode:&str)->std::process::Output{
    let id=query_file_identity_and_size(c.root()).unwrap().0;
    Command::new(std::env::current_exe().unwrap()).args(["--exact","coordinated_acquisition::tests::fixture_child","--nocapture"])
        .env("ULVO_PHASE3_CHILD",mode).env("ULVO_PHASE3_CHILD_ROOT",c.root()).env("ULVO_PHASE3_CHILD_ID",format!("{}:{}",id.volume_serial_number,id.file_index))
        .creation_flags(0x08000000).output().unwrap()
}
#[test]fn fixture_child(){
    let Some(mode)=std::env::var_os("ULVO_PHASE3_CHILD") else{return};let mode=mode.to_string_lossy();
    let root=PathBuf::from(std::env::var_os("ULVO_PHASE3_CHILD_ROOT").unwrap());let raw=std::env::var("ULVO_PHASE3_CHILD_ID").unwrap();let (v,i)=raw.split_once(':').unwrap();
    let c=FixtureCoordinator::resume(&root,OWNER,FileSystemIdentity {volume_serial_number:v.parse().unwrap(),file_index:i.parse().unwrap()}).unwrap();
    if let Ok(count)=std::env::var("ULVO_PHASE3_BARRIER_COUNT") {
        let count:usize=count.parse().unwrap();OpenOptions::new().write(true).create_new(true).open(c.root().join(format!("ready-{}",std::process::id()))).unwrap();
        let deadline=Instant::now()+Duration::from_secs(10);
        while std::fs::read_dir(c.root()).unwrap().filter(|e|e.as_ref().unwrap().file_name().to_string_lossy().starts_with("ready-")).count()<count {
            assert!(Instant::now()<deadline,"process barrier timeout");thread::sleep(Duration::from_millis(5));
        }
    }
    let r=request();let flag=AtomicBool::new(false);let label=format!("child-{}",std::process::id());
    let result=c.acquire_inner(&r,&label,&control(&flag),|epoch|{
        let marker=c.root().join(format!("call-{}-{epoch}",std::process::id()));OpenOptions::new().write(true).create_new(true).open(marker).unwrap().sync_all().unwrap();
        if mode=="crash"{let mut file=OpenOptions::new().write(true).create_new(true).open(c.root().join("partial-staging")).unwrap();file.write_all(&[42;64]).unwrap();file.sync_all().unwrap();std::process::exit(73);}
        thread::sleep(Duration::from_millis(80));Ok(payload())
    },||{if mode=="published-crash"{std::process::exit(75);}}).unwrap();
    if mode=="lease-exit"{std::mem::forget(result);std::process::exit(0);}
    result.finish().unwrap();
}
#[test]fn interruption_recovery_is_fresh_and_idempotent(){
    for (mode,exit) in [("crash",73),("published-crash",75)]{
        let c=coordinator(mode);let output=child(&c,mode);assert_eq!(output.status.code(),Some(exit));let r=request();let flag=AtomicBool::new(false);
        let calls=AtomicUsize::new(0);let result=c.acquire(&r,"recover",&control(&flag),|_|{calls.fetch_add(1,Ordering::SeqCst);Ok(payload())}).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst),if mode=="crash"{1}else{0});result.finish().unwrap();
        let result=c.acquire(&r,"warm",&control(&flag),|_|panic!("idempotent" )).unwrap();assert!(!result.receipt().performed_acquisition);result.finish().unwrap();
    }
}
#[test]fn process_exit_releases_kernel_handles_but_not_offline_references(){
    let c=coordinator("exit");let output=child(&c,"lease-exit");assert!(output.status.success());let r=request();let data=c.read(&r).unwrap();let consumer=data.canonical.registered_consumers[0].clone();
    assert_eq!(data.leased_processes.len(),1);c.reconcile_exited(&r).unwrap();assert!(c.read(&r).unwrap().canonical.active_leases.is_empty());
    assert_eq!(c.request_retirement(&r),Err(AcquisitionError::RetirementBlocked));c.unregister(&r,&consumer).unwrap();c.request_retirement(&r).unwrap();
}

#[test]#[ignore="explicit isolated E: acquisition/storage qualification"]
fn qualification(){
    let stage=PathBuf::from(std::env::var_os("ULVO_PHASE3_ROOT").unwrap());assert_eq!(std::fs::read_to_string(stage.join("OWNER")).unwrap(),"ULVO_PHASE3__work_996b78bef51f4d1485cc82034d19e733");
    let base=stage.join(format!("fixtures-{}",std::process::id()));std::fs::create_dir(&base).unwrap();let mut rows=Vec::new();
    let mut materialization=Vec::new();
    for trial in 1..=3 {
        let scope=FixtureScope::create(&base.join(format!("materialization-{trial}")),OWNER).unwrap();
        let bytes=payload();let hash=sha256_hex(&bytes);let source_path=scope.root().join("source.bin");std::fs::write(&source_path,&bytes).unwrap();
        let started=Instant::now();std::fs::hard_link(&source_path,scope.root().join("alias1.bin")).unwrap();let alias1_us=started.elapsed().as_micros();
        let started=Instant::now();std::fs::hard_link(&source_path,scope.root().join("alias2.bin")).unwrap();let alias2_us=started.elapsed().as_micros();
        let identity=query_file_identity_and_size(&source_path).unwrap().0;
        let expected=ExpectedFile {content:ContentIdentity {representation:Representation::Archive,sha256:&hash},identity,length:bytes.len() as u64,links:3};
        let mut source=scope.verify("source.bin",&expected).unwrap();let r=request();
        let decision=protection::protection_decision(&r.resource,DecisionClass::CompatibleReuseCandidate,true,true,Ok(()),Some(false),true);
        let started=Instant::now();let private1=protection::copy_fixture(&mut source,&scope,"private1.bin",&decision).unwrap();let private1_us=started.elapsed().as_micros();
        let started=Instant::now();let private2=protection::copy_fixture(&mut source,&scope,"private2.bin",&decision).unwrap();let private2_us=started.elapsed().as_micros();drop(source);
        std::fs::write(scope.root().join("alias1.bin"),vec![13;bytes.len()]).unwrap();
        assert_eq!(std::fs::read(&source_path).unwrap(),vec![13;bytes.len()]);assert_eq!(std::fs::read(scope.root().join("private1.bin")).unwrap(),bytes);
        materialization.push(serde_json::json!({"trial":trial,"fixture":scope.root(),"hardlink_us":[alias1_us,alias2_us],"private_copy_us":[private1_us,private2_us],
            "private_copies":[private1,private2],"alias_mutation_propagated":true,"private_copy_unchanged":true,"physical_sharing_permitted":false}));
    }
    for trial in 1..=3 {for mode in ["coordinated","independent"]{
        let group=base.join(format!("{mode}-{trial}"));std::fs::create_dir(&group).unwrap();let common=if mode=="coordinated"{Some(Arc::new(FixtureCoordinator::create(&group.join("shared"),OWNER).unwrap()))}else{None};let r=Arc::new(request());
        let barrier=Arc::new(Barrier::new(4));let calls=Arc::new(AtomicUsize::new(0));let mut jobs=Vec::new();
        for i in 0..3 {let (r,barrier,count)=(r.clone(),barrier.clone(),calls.clone());
            let c=if let Some(c)=&common{c.clone()}else{Arc::new(FixtureCoordinator::create(&group.join(format!("independent-{i}")),OWNER).unwrap())};
            let private=FixtureScope::create(&group.join(format!("consumer-{i}")),OWNER).unwrap();
            jobs.push(thread::spawn(move||{barrier.wait();let started=Instant::now();let flag=AtomicBool::new(false);let mut acquired=c.acquire(&r,&format!("consumer-{i}"),&control(&flag),|_|{count.fetch_add(1,Ordering::SeqCst);thread::sleep(Duration::from_millis(60));Ok(payload())}).unwrap();
                let receipt=acquired.receipt().clone();let copied=acquired.copy_private(&private,"private.bin").unwrap();
                std::fs::write(private.root().join("private.bin"),vec![(i+7) as u8;payload().len()]).unwrap();
                assert_eq!(std::fs::read(c.root().join(r.payload())).unwrap(),payload());
                let elapsed=started.elapsed().as_micros();acquired.finish().unwrap();
                serde_json::json!({"consumer":i,"receipt":receipt,"private_copy":copied,"private_mutation_source_unchanged":true,"total_us":elapsed})
            }));
        }
        let start=Instant::now();barrier.wait();let consumers:Vec<_>=jobs.into_iter().map(|h|h.join().unwrap()).collect();let elapsed=start.elapsed().as_micros();
        assert_eq!(calls.load(Ordering::SeqCst),if mode=="coordinated"{1}else{3});
        rows.push(serde_json::json!({"trial":trial,"mode":mode,"fixture":group,"acquisitions":calls.load(Ordering::SeqCst),"consumers":consumers,"wall_us":elapsed}));
    }}
    let c=FixtureCoordinator::create(&base.join("cross-process"),OWNER).unwrap();let id=query_file_identity_and_size(c.root()).unwrap().0;let mut children=Vec::new();
    for _ in 0..3{children.push(Command::new(std::env::current_exe().unwrap()).args(["--exact","coordinated_acquisition::tests::fixture_child","--nocapture"])
        .env("ULVO_PHASE3_CHILD","normal").env("ULVO_PHASE3_BARRIER_COUNT","3").env("ULVO_PHASE3_CHILD_ROOT",c.root()).env("ULVO_PHASE3_CHILD_ID",format!("{}:{}",id.volume_serial_number,id.file_index))
        .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).creation_flags(0x08000000).spawn().unwrap());}
    let mut process_results=Vec::new();
    for (index,child) in children.into_iter().enumerate(){let pid=child.id();let output=child.wait_with_output().unwrap();
        std::fs::write(stage.join(format!("concurrent-child-{index}.stdout")),&output.stdout).unwrap();std::fs::write(stage.join(format!("concurrent-child-{index}.stderr")),&output.stderr).unwrap();
        assert!(output.status.success());process_results.push(serde_json::json!({"pid":pid,"exit_code":output.status.code()}));}
    let calls=std::fs::read_dir(c.root()).unwrap().filter(|e|e.as_ref().unwrap().file_name().to_string_lossy().starts_with("call-")).count();assert_eq!(calls,1);
    let mut recovery=Vec::new();
    for (mode,expected_exit) in [("crash",73),("published-crash",75),("lease-exit",0)] {
        let c=FixtureCoordinator::create(&base.join(format!("recovery-{mode}")),OWNER).unwrap();let output=child(&c,mode);assert_eq!(output.status.code(),Some(expected_exit));
        std::fs::write(stage.join(format!("recovery-{mode}.stdout")),&output.stdout).unwrap();std::fs::write(stage.join(format!("recovery-{mode}.stderr")),&output.stderr).unwrap();
        let r=request();let before=c.read(&r).unwrap();let retried=AtomicUsize::new(0);let flag=AtomicBool::new(false);
        if mode=="lease-exit"{
            let consumer=before.canonical.registered_consumers[0].clone();c.reconcile_exited(&r).unwrap();
            assert_eq!(c.request_retirement(&r),Err(AcquisitionError::RetirementBlocked));c.unregister(&r,&consumer).unwrap();c.request_retirement(&r).unwrap();
        }else{
            let result=c.acquire(&r,"recover",&control(&flag),|_|{retried.fetch_add(1,Ordering::SeqCst);Ok(payload())}).unwrap();result.finish().unwrap();
            let result=c.acquire(&r,"idempotent",&control(&flag),|_|panic!("must reverify without reacquisition")).unwrap();result.finish().unwrap();
            assert_eq!(retried.load(Ordering::SeqCst),if mode=="crash"{1}else{0});
        }
        recovery.push(serde_json::json!({"mode":mode,"executable":std::env::current_exe().unwrap(),"arguments":["--exact","coordinated_acquisition::tests::fixture_child","--nocapture"],
            "exit_code":output.status.code(),"fixture":c.root(),"before":before,"after":c.read(&r).unwrap(),"retry_producer_calls":retried.load(Ordering::SeqCst),"payload_retained":c.root().join(r.payload()).exists()}));
    }
    #[repr(C)]struct Memory {size:u32,faults:u32,values:[usize;9]}
    #[link(name="kernel32")]extern "system"{fn GetCurrentProcess()->*mut std::ffi::c_void;fn K32GetProcessMemoryInfo(p:*mut std::ffi::c_void,m:*mut Memory,size:u32)->i32;}
    let mut memory:Memory=unsafe{std::mem::zeroed()};memory.size=std::mem::size_of::<Memory>() as u32;let measured=unsafe{K32GetProcessMemoryInfo(GetCurrentProcess(),&mut memory,memory.size)}!=0;
    let report=serde_json::json!({"groups":rows,"materialization":materialization,"qualified_immutable_sharing":"NOT QUALIFIED; Phase2 private-copy fallback retained", "recovery":recovery,
        "memory":{"measured":measured,"process_peak_working_set_bytes":memory.values[0],"private_bytes":memory.values[8],"scope":"whole qualification process, not per-operation delta or child aggregate"},
        "cross_process_calls":calls,"cross_processes":process_results,"cross_process_note":"three separately spawned processes synchronize on ready markers before acquisition", "boundary":"synthetic acquisition callback; no native package interception; shared writable delivery prohibited"});
    let path=stage.join("PHASE3_ISOLATED_SHARING_RESULTS.json");if path.exists(){std::fs::copy(&path,stage.join(format!("PHASE3_ISOLATED_SHARING_RESULTS.before-{}.json",std::process::id()))).unwrap();}
    std::fs::write(path,serde_json::to_vec_pretty(&report).unwrap()).unwrap();
}
