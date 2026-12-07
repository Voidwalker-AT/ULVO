use super::*;
use ulvo_core::{Abi,Architecture,Backend,Ecosystem,Platform,Provenance,ResourceKind,UnifiedResourceRecord,VerificationStatus};
use std::os::windows::{fs::OpenOptionsExt,process::CommandExt};

fn fixture(label:&str)->FixtureScope {
    let root=std::env::temp_dir().join(format!("ulvo-protection-{label}-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
    FixtureScope::create(&root,"ULVO_PHASE2_TEST").unwrap()
}
fn resource(hash:&str)->Resource {
    let mut r=Resource::new(ResourceKind::SharedLibrary,Ecosystem::Python,"disposable",Some("1".into()),
        Platform::Windows,Architecture::X86_64,Backend::Windows,Abi::None,None,Some("uv".into()),Ownership::Managed,
        VerificationStatus::Verified,Some(Provenance {source_type:"isolated-fixture-producer".into(),canonical_url:None,
            expected_sha256:Some(hash.into()),actual_sha256:None,manifest_path:None,notes:None}),vec![]);
    r.storage_profile=Some(UnifiedResourceRecord::new("fixture","uv",true));r
}
fn expected<'a>(path:&Path,hash:&'a str)->ExpectedFile<'a>{
    let (identity,size)=crate::query_file_identity_and_size(path).unwrap();
    ExpectedFile {content:ContentIdentity {representation:Representation::Archive,sha256:hash},identity,length:size.logical_bytes,links:size.link_count}
}
fn decision(hash:&str)->ProtectionDecision{
    protection_decision(&resource(hash),DecisionClass::CompatibleReuseCandidate,true,true,Ok(()),Some(false),true)
}
struct Mapping {handle:*mut std::ffi::c_void,view:*mut std::ffi::c_void}
#[link(name="kernel32")]extern "system" {
    fn CreateFileMappingW(file:*mut std::ffi::c_void,security:*mut std::ffi::c_void,protection:u32,high:u32,low:u32,name:*const u16)->*mut std::ffi::c_void;
    fn MapViewOfFile(mapping:*mut std::ffi::c_void,access:u32,high:u32,low:u32,length:usize)->*mut std::ffi::c_void;
    fn FlushViewOfFile(view:*const std::ffi::c_void,length:usize)->i32;
    fn UnmapViewOfFile(view:*const std::ffi::c_void)->i32;
    fn CloseHandle(handle:*mut std::ffi::c_void)->i32;
}
impl Mapping {
    fn new(path:&Path)->Self {
        use std::os::windows::io::AsRawHandle;
        let file=OpenOptions::new().read(true).write(true).share_mode(7).open(path).unwrap();
        let handle=unsafe{CreateFileMappingW(file.as_raw_handle(),std::ptr::null_mut(),4,0,0,std::ptr::null())};assert!(!handle.is_null());
        let view=unsafe{MapViewOfFile(handle,2,0,0,0)};assert!(!view.is_null());drop(file);Self {handle,view}
    }
    fn mutate(&self){unsafe{*(self.view as *mut u8)=99;assert_ne!(FlushViewOfFile(self.view,1),0);}}
}
impl Drop for Mapping {fn drop(&mut self){unsafe{UnmapViewOfFile(self.view);CloseHandle(self.handle);}}}
fn mapped_writer_case(scope:&FixtureScope)->serde_json::Value {
    let p=scope.root().join("mapped.bin");std::fs::write(&p,vec![42;4096]).unwrap();let hash=sha256_hex(&vec![42;4096]);let e=expected(&p,&hash);let mapping=Mapping::new(&p);
    match scope.verify("mapped.bin",&e) {
        Err(ProtectionReason::WriterOrAccessConflict)=>serde_json::json!({"outcome":"mapped writer refused at open"}),
        Ok(mut source)=>{
            let result=copy_impl(&mut source,scope,"mapped-public.bin",&decision(&hash),|_|{mapping.mutate();Ok(())});
            assert_eq!(result.unwrap_err(),ProtectionReason::IntegrityMismatch);assert!(!scope.root().join("mapped-public.bin").exists());
            serde_json::json!({"outcome":"pre-existing mapped write detected during source revalidation","public_destination_present":false})
        }
        Err(error)=>panic!("unexpected mapping verification error {error:?}"),
    }
}
#[test]fn preexisting_writable_mapping_cannot_publish_unverified_copy(){let f=fixture("mapping");mapped_writer_case(&f);}
#[test]fn destination_race_fails_without_overwrite(){
    let f=fixture("race");let p=f.root().join("source.bin");std::fs::write(&p,b"data").unwrap();let hash=sha256_hex(b"data");let e=expected(&p,&hash);let mut source=f.verify("source.bin",&e).unwrap();
    let result=copy_impl(&mut source,&f,"public.bin",&decision(&hash),|_|{std::fs::write(f.root().join("public.bin"),b"earlier owner").unwrap();Ok(())});
    assert_eq!(result.unwrap_err(),ProtectionReason::DestinationExists);assert_eq!(std::fs::read(f.root().join("public.bin")).unwrap(),b"earlier owner");
}
#[test]fn read_only_copy_preserves_required_attribute(){
    let f=fixture("readonly");let p=f.root().join("source.bin");std::fs::write(&p,b"data").unwrap();let mut perms=std::fs::metadata(&p).unwrap().permissions();perms.set_readonly(true);std::fs::set_permissions(&p,perms).unwrap();
    let hash=sha256_hex(b"data");let e=expected(&p,&hash);let mut source=f.verify("source.bin",&e).unwrap();copy_fixture(&mut source,&f,"private.bin",&decision(&hash)).unwrap();
    assert!(std::fs::metadata(f.root().join("private.bin")).unwrap().permissions().readonly());
    let changed=copy_impl(&mut source,&f,"metadata-race.bin",&decision(&hash),|_|{
        let mut flags=std::fs::metadata(&p).unwrap().permissions();flags.set_readonly(false);
        std::fs::set_permissions(&p,flags).map_err(|_|ProtectionReason::Interrupted)
    });
    assert!(matches!(changed,Err(ProtectionReason::MetadataChanged|ProtectionReason::Interrupted)));
    assert!(!f.root().join("metadata-race.bin").exists());
    drop(source);let mut perms=std::fs::metadata(&p).unwrap().permissions();perms.set_readonly(false);std::fs::set_permissions(&p,perms).unwrap();
    let p=f.root().join("private.bin");let mut perms=std::fs::metadata(&p).unwrap().permissions();perms.set_readonly(false);std::fs::set_permissions(&p,perms).unwrap();
}
#[test]fn policy_never_promotes_hash_attributes_or_identity_to_sharing(){
    let hash=sha256_hex(b"trusted payload");let mut r=resource(&hash);
    for compatibility in [DecisionClass::ExactCompatible,DecisionClass::CompatibleReuseCandidate,DecisionClass::UnknownCompatibility,DecisionClass::Ambiguous] {
        for writers in [Some(false),Some(true),None] {
            let d=protection_decision(&r,compatibility,true,true,Ok(()),writers,true);
            assert!(!d.physical_sharing_permitted && !d.execution_authorized);
            assert_ne!(d.outcome,ProtectionOutcome::ShareAllowed);
        }
    }
    assert_eq!(protection_decision(&r,DecisionClass::Incompatible,true,true,Ok(()),Some(false),true).outcome,ProtectionOutcome::ResourceIncompatible);
    assert_eq!(protection_decision(&r,DecisionClass::NotFound,true,true,Ok(()),Some(false),true).outcome,ProtectionOutcome::ResourceUnavailable);
    assert_eq!(protection_decision(&r,DecisionClass::UnknownCompatibility,true,false,Ok(()),None,false).outcome,ProtectionOutcome::SourceUntrusted);
    r.ownership=Ownership::Unknown;
    assert_eq!(protection_decision(&r,DecisionClass::ExactCompatible,false,true,Ok(()),Some(false),true).outcome,ProtectionOutcome::SourceUntrusted);
}
#[test]fn state_transitions_require_fresh_acquisition_after_invalidation(){
    use ImmutabilityState::*;use IntegrityEvent::*;
    assert_eq!(transition(Unverified,VerifySemanticPayload),Ok(VerifiedImmutable));
    assert_eq!(transition(VerifiedImmutable,RequirePrivateCopy),Ok(PrivateCopyRequired));
    assert_eq!(transition(VerifiedImmutable,Suspect),Ok(TamperSuspected));
    assert_eq!(transition(TamperSuspected,Confirm),Ok(TamperConfirmed));
    assert_eq!(transition(TamperConfirmed,Invalidate),Ok(Invalidated));
    assert!(transition(Invalidated,VerifySemanticPayload).is_err());
    assert_eq!(transition(Invalidated,Reacquire),Ok(Unverified));
    assert!(transition(Unverified,Confirm).is_ok());
    assert!(transition(ShareEligible,VerifySemanticPayload).is_err());
}
#[test]fn unknown_untrusted_or_deserialized_decision_cannot_copy(){
    let f=fixture("unknown");let p=f.root().join("source.bin");std::fs::write(&p,b"data").unwrap();let hash=sha256_hex(b"data");
    let expected=expected(&p,&hash);let mut verified=f.verify("source.bin",&expected).unwrap();
    let bad=protection_decision(&resource(&hash),DecisionClass::ExactCompatible,true,false,Ok(()),Some(false),true);
    assert!(copy_fixture(&mut verified,&f,"not-published.bin",&bad).is_err());
    let decoded:ProtectionDecision=serde_json::from_str(&serde_json::to_string(&decision(&hash)).unwrap()).unwrap();
    assert!(copy_fixture(&mut verified,&f,"not-published.bin",&decoded).is_err());
    assert!(!f.root().join("not-published.bin").exists());
}
#[test]fn private_copy_is_verified_independent_and_does_not_overwrite(){
    let f=fixture("copy");let p=f.root().join("source.bin");std::fs::write(&p,b"trusted content").unwrap();let hash=sha256_hex(b"trusted content");
    let e=expected(&p,&hash);let mut verified=f.verify("source.bin",&e).unwrap();
    let copied=copy_fixture(&mut verified,&f,"consumer.bin",&decision(&hash)).unwrap();
    assert_ne!(copied.file_id,e.identity.file_index);assert_eq!(copied.sha256,hash);assert_eq!(copied.links,1);
    std::fs::write(f.root().join("consumer.bin"),b"private mutation").unwrap();
    assert_eq!(std::fs::read(&p).unwrap(),b"trusted content");
    assert_eq!(copy_fixture(&mut verified,&f,"consumer.bin",&decision(&hash)).unwrap_err(),ProtectionReason::DestinationExists);
    assert_eq!(std::fs::read(f.root().join("consumer.bin")).unwrap(),b"private mutation");
}
#[test]fn hardlink_alias_writes_are_detected_without_repair(){
    let f=fixture("alias");let p=f.root().join("source.bin");std::fs::write(&p,b"original").unwrap();
    std::fs::hard_link(&p,f.root().join("alias1.bin")).unwrap();std::fs::hard_link(&p,f.root().join("alias2.bin")).unwrap();
    let hash=sha256_hex(b"original");let e=expected(&p,&hash);
    std::fs::write(f.root().join("alias1.bin"),b"modified").unwrap();
    assert_eq!(std::fs::read(f.root().join("alias2.bin")).unwrap(),b"modified");
    assert!(matches!(f.verify("source.bin",&e),Err(ProtectionReason::IntegrityMismatch)));
    assert_eq!(std::fs::read(&p).unwrap(),b"modified");
}
#[test]fn replacement_missing_length_and_links_invalidate_evidence(){
    let f=fixture("replacement");let p=f.root().join("source.bin");std::fs::write(&p,b"same").unwrap();let hash=sha256_hex(b"same");let e=expected(&p,&hash);
    std::fs::rename(&p,f.root().join("old.bin")).unwrap();std::fs::write(&p,b"same").unwrap();
    assert!(matches!(f.verify("source.bin",&e),Err(ProtectionReason::IdentityChanged)));
    let e=expected(&p,&hash);std::fs::hard_link(&p,f.root().join("new-alias.bin")).unwrap();
    assert!(matches!(f.verify("source.bin",&e),Err(ProtectionReason::LinksChanged)));
    let e=expected(&p,&hash);std::fs::write(&p,b"longer").unwrap();
    assert!(matches!(f.verify("source.bin",&e),Err(ProtectionReason::IntegrityMismatch)));
    assert!(matches!(f.verify("missing.bin",&e),Err(ProtectionReason::Missing)));
}
#[test]fn existing_writer_refused_and_guard_denies_write_and_replacement(){
    let f=fixture("writer");let p=f.root().join("source.bin");std::fs::write(&p,b"data").unwrap();let hash=sha256_hex(b"data");let e=expected(&p,&hash);
    let writer=OpenOptions::new().write(true).share_mode(7).open(&p).unwrap();
    assert!(matches!(f.verify("source.bin",&e),Err(ProtectionReason::WriterOrAccessConflict)));drop(writer);
    let _guard=f.verify("source.bin",&e).unwrap();
    assert!(OpenOptions::new().write(true).open(&p).is_err());
    assert!(std::fs::rename(&p,f.root().join("renamed.bin")).is_err());
}
#[test]fn interrupted_staging_never_publishes_partial_output(){
    let f=fixture("interrupted");let p=f.root().join("source.bin");std::fs::write(&p,b"data").unwrap();let hash=sha256_hex(b"data");let e=expected(&p,&hash);
    let mut source=f.verify("source.bin",&e).unwrap();
    assert_eq!(copy_impl(&mut source,&f,"public.bin",&decision(&hash),|_|Err(ProtectionReason::Interrupted)).unwrap_err(),ProtectionReason::Interrupted);
    assert!(!f.root().join("public.bin").exists());
    assert!(!std::fs::read_dir(f.root()).unwrap().any(|e|e.unwrap().file_name().to_string_lossy().starts_with(".stage-")));
}
#[test]fn traversal_reparse_and_foreign_owner_refused(){
    let f=fixture("boundary");let p=f.root().join("source.bin");std::fs::write(&p,b"data").unwrap();let hash=sha256_hex(b"data");let e=expected(&p,&hash);
    for name in ["../escape","C:/escape","alias:stream","source.bin.","NUL","a/b"]{assert!(f.verify(name,&e).is_err());}
    std::fs::write(f.root().join(".phase2-owner"),b"different owner").unwrap();
    assert!(matches!(f.verify("source.bin",&e),Err(ProtectionReason::OwnershipChanged)));
    std::fs::write(f.root().join(".phase2-owner"),vec![42;1024*1024]).unwrap();
    assert!(matches!(f.verify("source.bin",&e),Err(ProtectionReason::OwnershipChanged)));
}
#[test]fn cross_volume_check_is_explicit_and_conservative(){
    let a=FileSystemIdentity {volume_serial_number:1,file_index:2};let b=FileSystemIdentity {volume_serial_number:2,file_index:2};
    assert_eq!(same_volume(a,b),Err(ProtectionReason::CrossVolume));assert!(same_volume(a,a).is_ok());
}

#[test]fn phase2_fixture_child(){
    if let Some(path)=std::env::var_os("ULVO_PHASE2_INTERRUPT_CHILD") {
        let scope=FixtureScope::create(Path::new(&path),"ULVO_PHASE2_CHILD").unwrap();
        let p=scope.root().join("source.bin");let data=vec![42;128*1024];std::fs::write(&p,&data).unwrap();
        let hash=sha256_hex(&data);let e=expected(&p,&hash);let mut source=scope.verify("source.bin",&e).unwrap();
        let _=copy_impl(&mut source,&scope,"public.bin",&decision(&hash),|_|std::process::exit(77));
        panic!("interruption hook was not reached");
    }
    if std::env::var_os("ULVO_PHASE2_EXECUTE_CHILD").is_some(){println!("phase2-private-executable-ok");}
}

#[test]#[ignore="explicit owned E: qualification; raw evidence emitted separately"]
fn adversarial_ntfs_qualification(){
    let stage=PathBuf::from(std::env::var_os("ULVO_PHASE2_ROOT").expect("owned audit root"));
    assert_eq!(std::fs::read_to_string(stage.join("OWNER")).unwrap(),"ULVO_PHASE2__work_8b19ef62c5574a159612428ea877afd3");
    let root=stage.join(format!("qualification-fixtures-{}",std::process::id()));assert!(!root.exists());std::fs::create_dir(&root).unwrap();
    let prior=stage.join("PHASE2_ADVERSARIAL_FIXTURE_RESULTS.json");
    if prior.exists(){std::fs::copy(&prior,stage.join(format!("PHASE2_ADVERSARIAL_FIXTURE_RESULTS.before-{}.json",std::process::id()))).unwrap();}
    let mut rows=Vec::new();
    let mapping_scope=FixtureScope::create(&root.join("mapped-writer"),"ULVO_PHASE2_MAPPING").unwrap();
    let mapped=mapped_writer_case(&mapping_scope);
    for trial in 1..=5 {
        let scope=FixtureScope::create(&root.join(format!("trial-{trial}")),"ULVO_PHASE2_QUALIFIED_FIXTURE").unwrap();
        let data:Vec<u8>=(0..128*1024).map(|i|(i%251) as u8).collect();let hash=sha256_hex(&data);
        let p=scope.root().join("source.bin");std::fs::write(&p,&data).unwrap();
        let started=Instant::now();std::fs::hard_link(&p,scope.root().join("alias1.bin")).unwrap();let hardlink_us=started.elapsed().as_micros();
        std::fs::hard_link(&p,scope.root().join("alias2.bin")).unwrap();
        let e=expected(&p,&hash);let mut verified=scope.verify("source.bin",&e).unwrap();let verification_us=verified.observation().duration_micros;
        let started=Instant::now();let copied=copy_fixture(&mut verified,&scope,"consumer.bin",&decision(&hash)).unwrap();let copy_us=started.elapsed().as_micros();
        drop(verified);std::fs::write(scope.root().join("consumer.bin"),vec![13;data.len()]).unwrap();assert_eq!(std::fs::read(&p).unwrap(),data);
        std::fs::write(scope.root().join("alias1.bin"),vec![17;data.len()]).unwrap();assert_eq!(std::fs::read(scope.root().join("alias2.bin")).unwrap(),vec![17;data.len()]);
        let started=Instant::now();let tamper=scope.verify("source.bin",&e).err().unwrap();let detection_us=started.elapsed().as_micros();assert_eq!(tamper,ProtectionReason::IntegrityMismatch);
        let files:Vec<_>=["source.bin","alias1.bin","alias2.bin","consumer.bin"].iter().map(|name|{
            let (id,size)=crate::query_file_identity_and_size(&scope.root().join(name)).unwrap();
            serde_json::json!({"name":name,"volume":id.volume_serial_number,"file_id":id.file_index,"links":size.link_count,"logical":size.logical_bytes,"allocated":size.allocated_bytes})
        }).collect();
        rows.push(serde_json::json!({"trial":trial,"hardlink_materialization_us":hardlink_us,"verified_copy_us":copy_us,"initial_verification_us":verification_us,"tamper_detection_us":detection_us,"tamper":tamper,"copy":copied,"files":files}));
    }
    // Actual process exit after staging, before publication.
    let child_dir=root.join("interrupted-process");let exe=std::env::current_exe().unwrap();
    let args=["--exact","immutable_protection::tests::phase2_fixture_child","--nocapture"];
    let output=std::process::Command::new(&exe).args(args).env("ULVO_PHASE2_INTERRUPT_CHILD",&child_dir).creation_flags(0x08000000).output().unwrap();
    assert_eq!(output.status.code(),Some(77));assert!(!child_dir.join("public.bin").exists());
    std::fs::write(stage.join("interrupted-child.stdout"),&output.stdout).unwrap();std::fs::write(stage.join("interrupted-child.stderr"),&output.stderr).unwrap();
    let interrupted:Vec<_>=std::fs::read_dir(&child_dir).unwrap().map(|e|e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(interrupted.iter().any(|n|n.starts_with(".stage-")));
    // A tiny disposable executable keeps the test inside the 8 MiB bound even
    // when the workspace test harness grows. Use the existing managed rustc.
    let scope=FixtureScope::create(&root.join("executable"),"ULVO_PHASE2_EXECUTABLE").unwrap();
    let program=scope.root().join("program.rs");std::fs::write(&program,"fn main(){println!(\"phase2-private-executable-ok\");}\n").unwrap();
    let compiler=PathBuf::from(std::env::var_os("RUSTC").unwrap());let produced=scope.root().join("producer.exe");
    let compiler_args=vec![ulvo_core::strip_unc_prefix(&program).display().to_string(),"--edition=2021".into(),"-Cdebuginfo=0".into(),"-o".into(),ulvo_core::strip_unc_prefix(&produced).display().to_string()];
    let compilation=std::process::Command::new(&compiler).args(&compiler_args).creation_flags(0x08000000).output().unwrap();
    std::fs::write(stage.join("fixture-compilation.stdout"),&compilation.stdout).unwrap();std::fs::write(stage.join("fixture-compilation.stderr"),&compilation.stderr).unwrap();
    assert!(compilation.status.success());
    let p=produced;let bytes=std::fs::read(&p).unwrap();let hash=sha256_hex(&bytes);let e=expected(&p,&hash);
    let mut source=scope.verify("producer.exe",&e).unwrap();copy_fixture(&mut source,&scope,"consumer.exe",&decision(&hash)).unwrap();drop(source);
    let executable=scope.root().join("consumer.exe");let output=std::process::Command::new(&executable).creation_flags(0x08000000).output().unwrap();
    assert!(output.status.success());assert!(String::from_utf8_lossy(&output.stdout).contains("phase2-private-executable-ok"));
    std::fs::write(stage.join("private-executable.stdout"),&output.stdout).unwrap();std::fs::write(stage.join("private-executable.stderr"),&output.stderr).unwrap();
    let junction_scope=FixtureScope::create(&root.join("junction-check"),"ULVO_PHASE2_JUNCTION_CHECK").unwrap();
    let target=root.join("junction-target");std::fs::create_dir(&target).unwrap();
    let junction=junction_scope.root().join("redirect");
    let command=PathBuf::from(std::env::var_os("ULVO_PHASE2_PWSH").unwrap());
    let script=format!("New-Item -ItemType Junction -Path '{}' -Target '{}' | Out-Null",junction.display().to_string().replace('\'',"''"),target.display().to_string().replace('\'',"''"));
    let junction_args=vec!["-NoProfile".to_string(),"-NonInteractive".into(),"-Command".into(),script];
    let created=std::process::Command::new(&command).args(&junction_args).creation_flags(0x08000000).output().unwrap();
    assert!(created.status.success());let id=crate::query_file_identity_and_size(&target).unwrap().0;
    let fake=ExpectedFile {content:ContentIdentity {representation:Representation::Archive,sha256:&hash},identity:id,length:0,links:1};
    assert!(matches!(junction_scope.verify("redirect",&fake),Err(ProtectionReason::Unsupported)));
    std::fs::write(stage.join("junction-command.stdout"),&created.stdout).unwrap();std::fs::write(stage.join("junction-command.stderr"),&created.stderr).unwrap();
    #[repr(C)]struct Counters {size:u32,faults:u32,values:[usize;9]}
    #[link(name="kernel32")]extern "system" {fn GetCurrentProcess()->*mut std::ffi::c_void;fn K32GetProcessMemoryInfo(process:*mut std::ffi::c_void,counters:*mut Counters,size:u32)->i32;}
    let mut counters:Counters=unsafe{std::mem::zeroed()};counters.size=std::mem::size_of::<Counters>() as u32;
    let memory_ok=unsafe{K32GetProcessMemoryInfo(GetCurrentProcess(),&mut counters,counters.size)}!=0;
    let report=serde_json::json!({"trials":rows,"memory":{"measured":memory_ok,"process_peak_working_set_bytes":counters.values[0],"process_private_bytes":counters.values[8],"boundary":"entire qualification test process including executable-copy check; not a per-copy allocation delta"},"mapped_writer":mapped,"junction":{"executable":command,"arguments":junction_args,"exit_code":created.status.code(),"integrity_result":"unsupported reparse path refused"},"interrupted_process":{"executable":exe,"arguments":args,"exit_code":77,"remaining_private_entries":interrupted,"public_destination_present":false},
        "executable_verification":{"executable":executable,"arguments":[],"exit_code":output.status.code(),"source_sha256":hash,"compiler":compiler,"compiler_arguments":compiler_args,"compiler_exit_code":compilation.status.code()},"boundary":"owned E: synthetic payloads; private-copy policy only; no production write isolation claim"});
    std::fs::write(stage.join("PHASE2_ADVERSARIAL_FIXTURE_RESULTS.json"),serde_json::to_vec_pretty(&report).unwrap()).unwrap();
}
