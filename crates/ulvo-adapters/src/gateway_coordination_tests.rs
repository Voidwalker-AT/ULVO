use super::*;
use std::{sync::{Arc,Barrier,atomic::{AtomicBool,AtomicU64,Ordering}},thread,time::Duration,process::{Output,Stdio}};
use std::os::windows::process::CommandExt;
use ulvo_core::{Abi,Architecture,Backend,Ecosystem,MemoryVaultRegistry,Ownership,Platform,Provenance,UnifiedResourceRecord,VaultRegistry,VerificationStatus};
use crate::{sha256_hex,EnvironmentFileLock};
static NEXT:AtomicU64=AtomicU64::new(1);
#[path="gateway_test_support.rs"]mod support;
fn base()->PathBuf{support::stage()}
fn bytes()->Vec<u8>{support::bytes()}
fn root(label:&str)->PathBuf{base().join(format!("test-{label}-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::SeqCst)))}
fn manifest(data:&[u8])->FixtureManifest {
    let h=sha256_hex(data);
    let mut r=Resource::new(ResourceKind::Executable,Ecosystem::Rust,"fixture-tool",Some("1.0".into()),Platform::Windows,
        Architecture::X86_64,Backend::Windows,Abi::Gnu,None,Some("cargo".into()),Ownership::Managed,VerificationStatus::Verified,
        Some(Provenance {source_type:"phase4-offline-fixture".into(),canonical_url:None,expected_sha256:Some(h),actual_sha256:None,manifest_path:None,notes:None}),vec![]);
    r.storage_profile=Some(UnifiedResourceRecord::new("fixture-tool==1.0","cargo",true));
    let facts=vec![(Facet::TrustScope,"explicit-owned-fixture".into()),(Facet::PackageIdentity,"fixture-tool==1.0".into()),
        (Facet::CompilerConfiguration,"managed-gnu-fixture".into()),(Facet::NativeStoreScope,"offline-fixture-not-live-cargo".into())];
    FixtureManifest {schema:1,wanted:r.clone(),observed:Some(r),profile:Profile::Executable,wanted_facts:facts.clone(),observed_facts:facts,
        source_volume:0,source_id:0,source_length:0,coordinator_volume:0,coordinator_id:0}
}
fn fixture(label:&str)->GatewayFixture{let b=bytes();GatewayFixture::create(&root(label),manifest(&b),&b).unwrap()}
fn registry(f:&GatewayFixture)->MemoryVaultRegistry{let mut r=MemoryVaultRegistry::new();r.register(f.manifest.wanted.clone()).unwrap();r}
fn control(flag:&AtomicBool)->WaitControl<'_>{WaitControl {timeout:Duration::from_secs(10),cancelled:flag}}
fn execute(f:&GatewayFixture,mode:AcquisitionMode)->Result<(Output,CoordinationEvidence),IntegrationError>{
    let reg=registry(f);let flag=AtomicBool::new(false);
    GatewayResolver::with_system_path(&reg,String::new()).with_acquisition(mode,Some(f),&f.manifest.wanted.resource_id.0,&["hello".into()],&control(&flag),|mut c|c.output().map_err(|e|e.to_string()))
}
fn record(f:&GatewayFixture)->serde_json::Value{
    let (request,_)=f.evaluate().unwrap();serde_json::from_slice(&std::fs::read(f.coordinator.root().join(format!("{}.json",request.key()))).unwrap()).unwrap()
}
#[test]fn mode_boundary_and_disabled_equivalence(){
    assert_eq!("bogus".parse::<AcquisitionMode>(),Err(IntegrationError::UnknownMode));assert_eq!(AcquisitionMode::default(),AcquisitionMode::Disabled);
    assert!(GatewayFixture::open(Path::new("E:/Workspace/Active/ULVO/vault")).is_err());
    let f=fixture("disabled");let reg=registry(&f);let g=GatewayResolver::with_system_path(&reg,"fixed-path".into());let flag=AtomicBool::new(false);
    let fingerprint=|c:Command|->Result<String,String>{Ok(format!("{:?}|{:?}|{:?}|{:?}",c.get_program(),c.get_args().collect::<Vec<_>>(),c.get_envs().collect::<Vec<_>>(),c.get_current_dir()))};
    let original=fingerprint(g.build_command("fixture-tool",&["arg".into()]).unwrap()).unwrap();
    let (disabled,e)=g.with_acquisition(AcquisitionMode::Disabled,None,"fixture-tool",&["arg".into()],&control(&flag),fingerprint).unwrap();
    assert_eq!(original,disabled);assert!(!e.acquired&&!e.private_copy);assert_eq!(std::fs::read_dir(f.coordinator.root()).unwrap().count(),1);
    let (normal,_)=execute(&f,AcquisitionMode::Disabled).unwrap();let (observed,e)=execute(&f,AcquisitionMode::Observe).unwrap();
    assert_eq!(normal.stdout,observed.stdout);assert_eq!(normal.status.code(),observed.status.code());assert!(e.shadow.is_some());
    assert_eq!(std::fs::read_dir(f.coordinator.root()).unwrap().count(),1);
}
#[test]fn concurrent_gateway_requests_execute_private_copies_and_release_leases(){
    for n in [1,2,10]{let f=Arc::new(fixture(&format!("concurrent-{n}")));let barrier=Arc::new(Barrier::new(n));let mut jobs=Vec::new();
        for _ in 0..n{let f=f.clone();let b=barrier.clone();jobs.push(thread::spawn(move||{b.wait();let (output,e)=execute(&f,AcquisitionMode::IsolatedCoordinated).unwrap();
            assert!(output.status.success());assert!(String::from_utf8_lossy(&output.stdout).contains("fixture-runtime-ok"));assert!(e.private_copy&&!e.physical_sharing_permitted);e}));}
        let results:Vec<_>=jobs.into_iter().map(|j|j.join().unwrap()).collect();assert_eq!(results.iter().filter(|e|e.acquired).count(),1);
        let state=record(&f);assert_eq!(state["canonical"]["active_leases"],serde_json::json!([]));assert_eq!(state["leased_processes"],serde_json::json!([]));
        assert_eq!(state["canonical"]["registered_consumers"].as_array().unwrap().len(),n);
    }
}
#[test]fn observe_binds_eligibility_to_the_selected_execution_identity(){
    let f=fixture("observe-proposal");let unrelated=fixture("unrelated-command");let reg=registry(&unrelated);let flag=AtomicBool::new(false);
    let (output,e)=GatewayResolver::new(&reg).with_acquisition(AcquisitionMode::Observe,Some(&f),"fixture-tool",&[],&control(&flag),|mut c|c.output().map_err(|e|e.to_string())).unwrap();
    assert!(output.status.success());assert!(!e.eligible);assert_eq!(e.rejection,Some(IntegrationError::Integrity));
    assert_eq!(std::fs::read_dir(f.coordinator.root()).unwrap().count(),1);
    let mut changed=f.manifest.wanted.clone();changed.abi=Abi::Msvc;let mut reg=MemoryVaultRegistry::new();reg.register(changed).unwrap();
    let (_,e)=GatewayResolver::new(&reg).with_acquisition(AcquisitionMode::Observe,Some(&f),"fixture-tool",&[],&control(&flag),|mut c|c.output().map_err(|e|e.to_string())).unwrap();
    assert!(!e.eligible);assert_eq!(e.rejection,Some(IntegrationError::Compatibility(DecisionClass::Incompatible)));
    assert_eq!(e.compatibility,DecisionClass::Incompatible);
}
#[test]fn incompatible_and_missing_native_evidence_fail_closed(){
    for kind in ["abi","metadata","trust","mutable","hash","compiler","tree"]{
        let mut f=fixture(kind);
        match kind{"abi"=>f.manifest.observed.as_mut().unwrap().abi=Abi::Msvc,"metadata"=>f.manifest.observed=None,
            "trust"=>f.manifest.observed.as_mut().unwrap().provenance=None,"mutable"=>f.manifest.wanted.storage_profile.as_mut().unwrap().is_immutable=false,
            "hash"=>f.manifest.observed.as_mut().unwrap().provenance.as_mut().unwrap().expected_sha256=Some("a".repeat(64)),
            "compiler"=>f.manifest.observed_facts[2].1="msvc-other-config".into(),_=>f.manifest.profile=Profile::PythonWheel}
        assert!(execute(&f,AcquisitionMode::IsolatedCoordinated).is_err(),"{kind}");assert_eq!(std::fs::read_dir(f.coordinator.root()).unwrap().count(),1);
    }
}
#[test]fn incompatible_configuration_concurrent_with_valid_gateway_is_rejected(){
    let valid=Arc::new(fixture("concurrent-negative"));let mut bad=GatewayFixture::open(valid.root()).unwrap();
    bad.manifest.observed_facts[2].1="incompatible-compiler".into();let barrier=Arc::new(Barrier::new(2));
    thread::scope(|s|{let b=barrier.clone();let f=valid.clone();let good=s.spawn(move||{b.wait();execute(&f,AcquisitionMode::IsolatedCoordinated).unwrap()});
        let b=barrier.clone();let rejected=s.spawn(move||{b.wait();execute(&bad,AcquisitionMode::IsolatedCoordinated)});
        assert!(good.join().unwrap().0.status.success());assert!(matches!(rejected.join().unwrap(),Err(IntegrationError::Compatibility(DecisionClass::Incompatible))));});
    assert_eq!(record(&valid)["attempts"],1);assert_eq!(record(&valid)["canonical"]["registered_consumers"].as_array().unwrap().len(),1);
}
#[test]fn tampered_replaced_and_locked_sources_refused(){
    let f=fixture("tampered");std::fs::write(f.root().join("input.exe"),vec![0;bytes().len()]).unwrap();assert!(matches!(execute(&f,AcquisitionMode::IsolatedCoordinated),Err(IntegrationError::Integrity)));
    let f=fixture("replaced");let input=f.root().join("input.exe");std::fs::rename(&input,f.root().join("old.exe")).unwrap();std::fs::write(&input,bytes()).unwrap();
    assert!(matches!(execute(&f,AcquisitionMode::IsolatedCoordinated),Err(IntegrationError::Integrity)));
    let f=fixture("locked");use std::os::windows::fs::OpenOptionsExt;let _writer=OpenOptions::new().write(true).share_mode(7).open(f.root().join("input.exe")).unwrap();
    assert!(matches!(execute(&f,AcquisitionMode::IsolatedCoordinated),Err(IntegrationError::Integrity)));
}
#[test]fn cancellation_timeout_and_execution_failure_keep_lease_safety(){
    let f=fixture("wait");let (request,_)=f.evaluate().unwrap();let lock=EnvironmentFileLock::acquire(&f.coordinator.root().join(format!("{}.lock",request.key())),0).unwrap();
    let reg=registry(&f);let g=GatewayResolver::new(&reg);let flag=AtomicBool::new(false);let short=WaitControl {timeout:Duration::from_millis(15),cancelled:&flag};
    let result=g.with_acquisition(AcquisitionMode::IsolatedCoordinated,Some(&f),"fixture-tool",&[],&short,|_|->Result<(),String>{panic!("timed out waiter must not execute")});
    assert!(matches!(result,Err(IntegrationError::Acquisition(AcquisitionError::Timeout))));
    thread::scope(|s|{let waiter=s.spawn(||g.with_acquisition(AcquisitionMode::IsolatedCoordinated,Some(&f),"fixture-tool",&[],&control(&flag),|_|Ok(())));
        thread::sleep(Duration::from_millis(50));flag.store(true,Ordering::Release);assert!(matches!(waiter.join().unwrap(),Err(IntegrationError::Acquisition(AcquisitionError::Cancelled))));});drop(lock);
    flag.store(false,Ordering::Release);let result=g.with_acquisition(AcquisitionMode::IsolatedCoordinated,Some(&f),"fixture-tool",&[],&control(&flag),|_|Err::<(),_>("spawn failure".into()));
    assert!(matches!(result,Err(IntegrationError::Execution)));assert_eq!(record(&f)["canonical"]["active_leases"],serde_json::json!([]));
    let (output,_)=g.with_acquisition(AcquisitionMode::IsolatedCoordinated,Some(&f),"fixture-tool",&["--fail".into()],&control(&flag),|mut c|c.output().map_err(|e|e.to_string())).unwrap();assert_eq!(output.status.code(),Some(17));
}
#[test]fn active_leases_pins_and_mutable_consumer_are_isolated(){
    let f=fixture("lifecycle");let reg=registry(&f);let flag=AtomicBool::new(false);let (request,_)=f.evaluate().unwrap();
    GatewayResolver::new(&reg).with_acquisition(AcquisitionMode::IsolatedCoordinated,Some(&f),"fixture-tool",&[],&control(&flag),|mut c|{
        assert_eq!(record(&f)["canonical"]["active_leases"].as_array().unwrap().len(),1);
        f.coordinator.offline_pin(&request,true).unwrap();assert_eq!(f.coordinator.request_retirement(&request),Err(AcquisitionError::RetirementBlocked));
        c.status().map_err(|e|e.to_string())
    }).unwrap();
    assert_eq!(record(&f)["canonical"]["active_leases"],serde_json::json!([]));
    let copy=std::fs::read_dir(f.root()).unwrap().map(|e|e.unwrap().path()).find(|p|p.file_name().unwrap().to_string_lossy().starts_with("gateway-")).unwrap().join("run.exe");
    std::fs::write(copy,b"private mutation").unwrap();assert_eq!(sha256_hex(&std::fs::read(f.root().join("input.exe")).unwrap()),f.manifest.wanted.provenance.as_ref().unwrap().expected_sha256.clone().unwrap());
}
#[test]fn phase4_child(){
    let Ok(path)=std::env::var("ULVO_PHASE4_CHILD") else{return};let f=GatewayFixture::open(Path::new(&path)).unwrap();let reg=registry(&f);let flag=AtomicBool::new(false);
    GatewayResolver::new(&reg).with_acquisition(AcquisitionMode::IsolatedCoordinated,Some(&f),"fixture-tool",&[],&control(&flag),|_|->Result<(),String>{std::process::exit(74)}).unwrap();
}
#[test]fn cancellation_during_staging_verification_never_executes(){
    let mut data=bytes();data.resize(3*1024*1024,0);let f=GatewayFixture::create(&root("cancel-verify"),manifest(&data),&data).unwrap();
    let (request,_)=f.evaluate().unwrap();let stage=f.coordinator.root().join(format!("{}.source-1",request.key()));let flag=AtomicBool::new(false);
    thread::scope(|s|{let work=s.spawn(||{let reg=registry(&f);GatewayResolver::new(&reg).with_acquisition(AcquisitionMode::IsolatedCoordinated,Some(&f),"fixture-tool",&[],&control(&flag),|_|->Result<(),String>{panic!("cancelled verification must not execute")})});
        let deadline=Instant::now()+Duration::from_secs(15);while !stage.exists(){assert!(Instant::now()<deadline);thread::sleep(Duration::from_millis(2));}
        flag.store(true,Ordering::Release);assert!(matches!(work.join().unwrap(),Err(IntegrationError::Acquisition(AcquisitionError::Cancelled))));});
    assert_eq!(record(&f)["canonical"]["active_leases"],serde_json::json!([]));
    assert!(!std::fs::read_dir(f.root()).unwrap().any(|e|e.unwrap().file_name().to_string_lossy().starts_with("gateway-")));
}
#[test]fn stale_publication_external_alias_and_conflicting_journal_refused(){
    for case in ["existing","tampered","alias","consumer","owner"]{
        let f=fixture(case);let (request,_)=f.evaluate().unwrap();let publication=f.coordinator.root().join(format!("{}.bin",request.key()));
        if case=="existing"{std::fs::write(&publication,b"unowned publication").unwrap();}
        else{
            execute(&f,AcquisitionMode::IsolatedCoordinated).unwrap();
            match case {"tampered"=>std::fs::write(&publication,vec![0;bytes().len()]).unwrap(),"alias"=>std::fs::hard_link(&publication,f.root().join("external-alias.exe")).unwrap(),
                _=>{let mut data=record(&f);if case=="consumer"{data["canonical"]["active_leases"]=serde_json::json!(["unknown-token"]);}
                    else{data["owner"]=serde_json::json!({"pid":std::process::id(),"process_creation_time":null,"owner_token":"unknown","registered_at_unix":0});}
                    std::fs::write(f.coordinator.root().join(format!("{}.json",request.key())),serde_json::to_vec(&data).unwrap()).unwrap();}}
        }
        assert!(execute(&f,AcquisitionMode::IsolatedCoordinated).is_err(),"{case}");assert!(publication.exists());
        if case=="existing"{assert_eq!(std::fs::read(&publication).unwrap(),b"unowned publication");}
    }
}
#[test]fn existing_and_locked_private_destination_never_overwrite(){
    use std::os::windows::fs::OpenOptionsExt;
    for locked in [false,true]{
        let mut data=bytes();data.resize(1024*1024,0);let f=GatewayFixture::create(&root("destination-race"),manifest(&data),&data).unwrap();let flag=AtomicBool::new(false);
        thread::scope(|s|{
            let worker=s.spawn(||{let reg=registry(&f);GatewayResolver::new(&reg).with_acquisition(AcquisitionMode::IsolatedCoordinated,Some(&f),"fixture-tool",&[],&control(&flag),|_|->Result<(),String>{panic!("conflicting private destination must not execute")})});
            let deadline=Instant::now()+Duration::from_secs(15);
            let private=loop{
                let found=std::fs::read_dir(f.root()).unwrap().map(|e|e.unwrap().path()).find(|p|p.file_name().unwrap().to_string_lossy().starts_with("gateway-")
                    && std::fs::read_dir(p).is_ok_and(|mut entries|entries.any(|e|e.is_ok_and(|e|e.file_name().to_string_lossy().starts_with(".stage-")))));
                if let Some(found)=found{break found;}assert!(Instant::now()<deadline,"private staging not observed");thread::sleep(Duration::from_millis(1));
            };
            let mut handle=OpenOptions::new().write(true).create_new(true).share_mode(0).open(private.join("run.exe")).unwrap();handle.write_all(b"retained-destination-sentinel").unwrap();handle.sync_all().unwrap();
            let held=if locked{Some(handle)}else{drop(handle);None};
            assert!(matches!(worker.join().unwrap(),Err(IntegrationError::Acquisition(AcquisitionError::IntegrityFailure))));drop(held);
            assert_eq!(std::fs::read(private.join("run.exe")).unwrap(),b"retained-destination-sentinel");
            assert!(!std::fs::read_dir(private).unwrap().any(|e|e.unwrap().file_name().to_string_lossy().starts_with(".stage-")));
        });assert_eq!(record(&f)["canonical"]["active_leases"],serde_json::json!([]));
    }
}
#[test]fn gateway_owner_interruption_and_exited_execution_recover(){
    let mut data=bytes();data.resize(7*1024*1024,0);let f=GatewayFixture::create(&root("interrupt"),manifest(&data),&data).unwrap();
    let (request,_)=f.evaluate().unwrap();let staging=f.coordinator.root().join(format!("{}.source-1",request.key()));
    let mut child=Command::new(std::env::current_exe().unwrap()).args(["--exact","gateway::coordination::tests::phase4_child","--nocapture"])
        .env("ULVO_PHASE4_CHILD",f.root()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(0x08000000).spawn().unwrap();
    let deadline=Instant::now()+Duration::from_secs(8);loop {
        // Do not open the live journal without its key lock: Windows replacement
        // can reject an open destination. Observe only owned staging presence.
        if staging.exists(){break;}
        if Instant::now()>=deadline||child.try_wait().unwrap().is_some(){
            let _=child.kill();let output=child.wait_with_output().unwrap();
            std::fs::write(base().join(format!("interrupt-child-{}.stdout",std::process::id())),&output.stdout).unwrap();std::fs::write(base().join(format!("interrupt-child-{}.stderr",std::process::id())),&output.stderr).unwrap();
            panic!("owner did not enter acquisition; expected key {}; files {:?}; child {:?}: {}",request.key(),std::fs::read_dir(f.coordinator.root()).unwrap().map(|e|e.unwrap().file_name()).collect::<Vec<_>>(),output.status.code(),String::from_utf8_lossy(&output.stderr));
        }thread::sleep(Duration::from_millis(2));
    }
    child.kill().unwrap();let output=child.wait_with_output().unwrap();assert!(!output.status.success());
    assert!(!f.coordinator.root().join(format!("{}.bin",request.key())).exists());
    let (output,e)=execute(&f,AcquisitionMode::IsolatedCoordinated).unwrap();assert!(output.status.success()&&e.acquired);assert_eq!(record(&f)["attempts"],2);
    let output=Command::new(std::env::current_exe().unwrap()).args(["--exact","gateway::coordination::tests::phase4_child","--nocapture"])
        .env("ULVO_PHASE4_CHILD",f.root()).creation_flags(0x08000000).output().unwrap();assert_eq!(output.status.code(),Some(74));
    f.coordinator.reconcile_exited(&request).unwrap();assert_eq!(record(&f)["canonical"]["active_leases"],serde_json::json!([]));
    let (_,e)=execute(&f,AcquisitionMode::IsolatedCoordinated).unwrap();assert!(!e.acquired);
}
