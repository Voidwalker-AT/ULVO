//! Per-key acquisition qualification in explicitly owned fixtures only.
//! Native managers retain their locks/stores. No production caller or live GC.
use std::{collections::{BTreeMap,BTreeSet},fs::OpenOptions,io::Write,path::Path,
    sync::atomic::{AtomicBool,Ordering},thread,time::{Duration,Instant}};
use serde::{Serialize,Deserialize};
use ulvo_core::{CanonicalResourceRecord,LeasedProcess,OfflineRetentionRequirement,
    PhysicalFileIdentity,ProcessLiveness,ReclamationPolicy,Resource};
use crate::{EnvironmentFileLock,FileSystemIdentity,bounded_read,sha256_hex,write_atomic,
    check_process_liveness,get_process_creation_time,query_file_identity_and_size};
use crate::immutable_protection::{self as protection,ExpectedFile,FixtureScope,IntegrityObservation,VerifiedFile};
use crate::shadow_resolution::{self as canonical,Availability,Candidate,ContentIdentity,DecisionClass,Facet,
    Placement,Representation,ResourceRequest,VerificationEvidence};

const MAX_RECORD:usize=65536;
const MAX_KEYS:usize=16;
const MAX_CONSUMERS:usize=64;
const MAX_ATTEMPTS:u32=3;

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="SCREAMING_SNAKE_CASE")]
pub enum AcquisitionState {Absent,Reserved,Acquiring,Verifying,Published,Invalidated,RecoveryRequired,Retired}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="SCREAMING_SNAKE_CASE")]
pub enum AcquisitionError {UnknownIdentity,UntrustedSource,Incompatible,Cancelled,Timeout,Capacity,
    OwnershipUnknown,Conflict,RecoveryRequired,Invalidated,ProducerFailed,IntegrityFailure,RetirementBlocked,Retired,Io}

/// Opaque request admission; serialized metadata is never sufficient to create
/// this authority. Physical paths/FileIDs are deliberately absent from the key.
#[derive(Clone)]
pub struct AcquisitionRequest {key:String,resource:Resource,length:u64,hash:String}
impl AcquisitionRequest {
    pub fn new(request:&ResourceRequest<'_>,length:u64,native_owner_verified:bool,provenance_trusted:bool)->Result<Self,AcquisitionError>{
        let r=request.required.ok_or(AcquisitionError::UnknownIdentity)?;
        let content=request.content.ok_or(AcquisitionError::UnknownIdentity)?;
        if length>protection::MAX_FIXTURE_BYTES || !matches!(content.representation,Representation::Archive|Representation::Executable){return Err(AcquisitionError::UnknownIdentity);}
        if !native_owner_verified || !provenance_trusted{return Err(AcquisitionError::UntrustedSource);}
        let policy=protection::protection_decision(r,DecisionClass::CompatibleReuseCandidate,true,true,Ok(()),Some(false),true);
        if policy.outcome!=protection::ProtectionOutcome::CopyRequired{return Err(AcquisitionError::UntrustedSource);}
        let profile=r.storage_profile.as_ref().ok_or(AcquisitionError::UnknownIdentity)?;
        if !profile.is_immutable || r.manager.as_deref()!=Some(profile.manager_ownership.as_str()){return Err(AcquisitionError::Incompatible);}
        if r.provenance.as_ref().and_then(|p|p.expected_sha256.as_deref()).is_none_or(|h|!h.eq_ignore_ascii_case(content.sha256)) {return Err(AcquisitionError::UntrustedSource);}
        let check=ResourceRequest {query:&r.name,required:Some(r),exact_id:None,profile:request.profile,facts:request.facts,content:Some(content)};
        let decision=canonical::resolve_compatibility(&check,[Candidate {resource:r,facts:request.facts,content:Some(content),
            availability:Availability::Observed,verification:VerificationEvidence::Current,placement:Placement::Unknown,in_use:None}]);
        if decision.class!=DecisionClass::CompatibleReuseCandidate{return Err(AcquisitionError::UnknownIdentity);}
        let mut facts=BTreeMap::new();
        if request.facts.len()>16{return Err(AcquisitionError::Capacity);}
        for (facet,value) in request.facts {
            if value.len()>256 || facts.insert(serde_json::to_string(facet).unwrap(),value.trim()).is_some(){return Err(AcquisitionError::UnknownIdentity);}
        }
        // Scope and source provenance participate, while diagnostic timestamps,
        // installation path, local file identity, consumer and lease do not.
        let provenance=r.provenance.as_ref().ok_or(AcquisitionError::UntrustedSource)?;
        let name=if r.platform==ulvo_core::Platform::Windows{r.name.to_ascii_lowercase()}else{r.name.clone()};
        let version=r.version.as_deref().map(str::trim);
        let key_data=serde_json::json!(["ulvo-acquisition-v1",r.resource_kind,r.ecosystem,name,version,
            r.architecture,r.abi,r.platform,r.backend,r.manager,r.ownership,provenance.source_type.trim(),
            provenance.canonical_url,profile.is_immutable,request.profile,facts,
            format!("{:?}",content.representation),content.sha256.to_ascii_lowercase(),length]);
        if key_data.to_string().len()>16384{return Err(AcquisitionError::Capacity);}
        let mut resource=r.clone();resource.name=name;resource.version=version.map(str::to_owned);
        if let Some(provenance)=resource.provenance.as_mut(){provenance.source_type=provenance.source_type.trim().to_string();}
        Ok(Self {key:sha256_hex(key_data.to_string().as_bytes()),resource,length,hash:content.sha256.to_ascii_lowercase()})
    }
    pub fn key(&self)->&str{&self.key}
    fn payload(&self)->String{format!("{}.bin",self.key)}
}

#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct AcquisitionRecord {
    pub schema:u32,pub key:String,pub length:u64,pub state:AcquisitionState,pub attempts:u32,
    pub canonical:CanonicalResourceRecord,pub owner:Option<LeasedProcess>,
    pub leased_processes:Vec<LeasedProcess>,pub pending_retirement:bool,
}
impl AcquisitionRecord {
    fn absent(r:&AcquisitionRequest)->Self{
        let mut canonical=CanonicalResourceRecord::new(format!("acq-v1:{}",r.key),r.resource.manager.as_deref().unwrap(),r.resource.backend.clone(),
            r.resource.architecture.clone(),r.resource.abi.clone());
        canonical.version=r.resource.version.clone();canonical.content_hash=Some(r.hash.clone());
        canonical.offline_retention=OfflineRetentionRequirement::Disposable;canonical.reclamation_policy=ReclamationPolicy::LeaseGuarded;
        Self {schema:1,key:r.key.clone(),length:r.length,state:AcquisitionState::Absent,attempts:0,canonical,
            owner:None,leased_processes:Vec::new(),pending_retirement:false}
    }
}
pub struct WaitControl<'a> {pub timeout:Duration,pub cancelled:&'a AtomicBool}
impl WaitControl<'_> {
    fn check(&self,start:Instant)->Result<(),AcquisitionError>{
        if self.cancelled.load(Ordering::Acquire){Err(AcquisitionError::Cancelled)}
        else if start.elapsed()>=self.timeout.min(Duration::from_secs(60)){Err(AcquisitionError::Timeout)}else{Ok(())}
    }
}
pub struct FixtureCoordinator {scope:FixtureScope}
#[derive(Clone,Debug,Serialize)]
pub struct AcquisitionReceipt {pub key:String,pub performed_acquisition:bool,pub attempt:u32,pub coordination_micros:u64,
    pub verification:IntegrityObservation,pub physical_sharing_permitted:bool}
pub struct Acquired<'a> {coordinator:&'a FixtureCoordinator,request:&'a AcquisitionRequest,consumer:String,
    source:Option<VerifiedFile<'a>>,receipt:AcquisitionReceipt,finished:bool}
impl Acquired<'_> {
    pub fn receipt(&self)->&AcquisitionReceipt{&self.receipt}
    pub fn copy_private(&mut self,destination:&FixtureScope,name:&str)->Result<IntegrityObservation,AcquisitionError>{
        let decision=protection::protection_decision(&self.request.resource,DecisionClass::CompatibleReuseCandidate,true,true,Ok(()),Some(false),true);
        protection::copy_fixture(self.source.as_mut().ok_or(AcquisitionError::Invalidated)?,destination,name,&decision).map_err(|_|AcquisitionError::IntegrityFailure)
    }
    pub fn finish(mut self)->Result<(),AcquisitionError>{
        self.source.take();let result=self.coordinator.release(self.request,&self.consumer);self.finished=result.is_ok();result
    }
}
impl Drop for Acquired<'_> {
    fn drop(&mut self){self.source.take();if !self.finished{let _=self.coordinator.release(self.request,&self.consumer);}}
}
fn label(name:&str)->Result<(),AcquisitionError>{
    if name.is_empty()||name.len()>64||!name.bytes().all(|b|b.is_ascii_alphanumeric()||b"-_.".contains(&b)){Err(AcquisitionError::UnknownIdentity)}else{Ok(())}
}
fn liveness(p:&LeasedProcess)->ProcessLiveness {
    if p.pid==0||p.process_creation_time.is_none_or(|time|time==0){ProcessLiveness::Unknown}else{check_process_liveness(p.pid,p.process_creation_time)}
}
impl FixtureCoordinator {
    pub fn create(root:&Path,owner:&str)->Result<Self,AcquisitionError>{
        Ok(Self {scope:FixtureScope::create(root,owner).map_err(|_|AcquisitionError::OwnershipUnknown)?})
    }
    pub fn resume(root:&Path,owner:&str,identity:FileSystemIdentity)->Result<Self,AcquisitionError>{
        Ok(Self {scope:FixtureScope::resume_fixture(root,owner,identity).map_err(|_|AcquisitionError::OwnershipUnknown)?})
    }
    pub fn root(&self)->&Path{self.scope.root()}
    fn lock(&self,r:&AcquisitionRequest,c:&WaitControl<'_>)->Result<EnvironmentFileLock,AcquisitionError>{
        let start=Instant::now();let path=self.root().join(format!("{}.lock",r.key));
        // Brief admission serialization bounds durable new-key slots, including
        // lock files. Acquisition/verification work remains per-resource.
        if !path.exists(){
            let admission=self.root().join(".admission.lock");
            loop {
                c.check(start)?;self.scope.check().map_err(|_|AcquisitionError::OwnershipUnknown)?;
                crate::reject_links(&admission).map_err(|_|AcquisitionError::OwnershipUnknown)?;
                match EnvironmentFileLock::acquire(&admission,0){
                    Ok(_admission)=>{
                        if !path.exists(){
                            let entries:Vec<_>=std::fs::read_dir(self.root()).map_err(|_|AcquisitionError::Io)?.take(257).collect();
                            if entries.len()>256||entries.iter().any(|e|e.is_err()){return Err(AcquisitionError::Capacity);}
                            let keys=entries.iter().filter(|e|{let name=e.as_ref().unwrap().file_name();let name=name.to_string_lossy();name.len()==69&&name.ends_with(".lock")}).count();
                            if keys>=MAX_KEYS{return Err(AcquisitionError::Capacity);}
                            OpenOptions::new().write(true).create_new(true).open(&path).map_err(|_|AcquisitionError::Io)?.sync_all().map_err(|_|AcquisitionError::Io)?;
                        }break;
                    },
                    Err(e) if e.starts_with("timeout acquiring")=>thread::sleep(Duration::from_millis(5)),
                    Err(_)=>return Err(AcquisitionError::Io),
                }
            }
        }
        loop{
            c.check(start)?;self.scope.check().map_err(|_|AcquisitionError::OwnershipUnknown)?;
            crate::reject_links(&path).map_err(|_|AcquisitionError::OwnershipUnknown)?;
            match EnvironmentFileLock::acquire(&path,0){
                Ok(lock)=>{c.check(start)?;return Ok(lock)},
                Err(e) if e.starts_with("timeout acquiring")=>thread::sleep(Duration::from_millis(5)),
                Err(_)=>return Err(AcquisitionError::Io),
            }
        }
    }
    fn read(&self,r:&AcquisitionRequest)->Result<AcquisitionRecord,AcquisitionError>{
        let path=self.root().join(format!("{}.json",r.key));
        if !path.exists(){return Ok(AcquisitionRecord::absent(r));}
        let text=bounded_read(&path).map_err(|_|AcquisitionError::RecoveryRequired)?;
        if text.len()>MAX_RECORD{return Err(AcquisitionError::Capacity);}
        let data:AcquisitionRecord=serde_json::from_str(&text).map_err(|_|AcquisitionError::RecoveryRequired)?;
        let expected=AcquisitionRecord::absent(r).canonical;
        if data.schema!=1||data.key!=r.key||data.length!=r.length||data.canonical.content_hash.as_deref()!=Some(r.hash.as_str())
            || data.canonical.resource_id!=format!("acq-v1:{}",r.key)
            || data.canonical.manager_ownership!=expected.manager_ownership||data.canonical.backend!=expected.backend
            || data.canonical.architecture!=expected.architecture||data.canonical.abi!=expected.abi||data.canonical.version!=expected.version
        {return Err(AcquisitionError::Conflict);}
        if data.canonical.registered_consumers.len()>MAX_CONSUMERS||data.leased_processes.len()>MAX_CONSUMERS||data.attempts>MAX_ATTEMPTS{return Err(AcquisitionError::Capacity);}
        let consumers:BTreeSet<_>=data.canonical.registered_consumers.iter().collect();
        let active:BTreeSet<_>=data.canonical.active_leases.iter().collect();
        let leases:BTreeSet<_>=data.leased_processes.iter().map(|p|&p.owner_token).collect();
        if consumers.len()!=data.canonical.registered_consumers.len()||active.len()!=data.canonical.active_leases.len()
            || leases.len()!=data.leased_processes.len()||active!=leases||!active.is_subset(&consumers)
            || consumers.iter().any(|name|label(name).is_err()) {return Err(AcquisitionError::Conflict);}
        if data.canonical.physical_identity.as_ref().is_some_and(|p|p.logical_bytes!=r.length||p.hardlink_count!=1){return Err(AcquisitionError::Conflict);}
        Ok(data)
    }
    fn save(&self,r:&AcquisitionRequest,record:&AcquisitionRecord)->Result<(),AcquisitionError>{
        self.scope.check().map_err(|_|AcquisitionError::OwnershipUnknown)?;
        // Fail closed rather than accumulating failed atomic-write debris
        // indefinitely. In-flight operations are additionally bounded by the
        // sixteen durable key slots; no automatic pruning occurs here.
        let entries:Vec<_>=std::fs::read_dir(self.root()).map_err(|_|AcquisitionError::Io)?.take(257).collect();
        if entries.len()>256||entries.iter().any(|e|e.is_err()){return Err(AcquisitionError::Capacity);}
        let bytes=serde_json::to_vec(record).map_err(|_|AcquisitionError::Io)?;
        if bytes.len()>MAX_RECORD{return Err(AcquisitionError::Capacity);}
        if !self.root().join(format!("{}.lock",r.key)).exists(){return Err(AcquisitionError::OwnershipUnknown);}
        write_atomic(&self.root().join(format!("{}.json",r.key)),&bytes).map_err(|error|{
            #[cfg(test)] eprintln!("fixture metadata publication failed: {error}");
            #[cfg(not(test))] let _=error;
            AcquisitionError::RecoveryRequired
        })
    }
    fn inspect<'a>(&'a self,r:&AcquisitionRequest,record:&AcquisitionRecord)->Result<VerifiedFile<'a>,AcquisitionError>{
        let physical=record.canonical.physical_identity.as_ref().ok_or(AcquisitionError::RecoveryRequired)?;
        let expected=ExpectedFile {content:ContentIdentity {representation:Representation::Archive,sha256:&r.hash},length:r.length,
            identity:FileSystemIdentity {volume_serial_number:physical.volume_serial,file_index:physical.file_index},links:1};
        self.scope.verify(&r.payload(),&expected).map_err(|_|AcquisitionError::IntegrityFailure)
    }
    fn adopt_orphan(&self,r:&AcquisitionRequest,record:&mut AcquisitionRecord)->Result<(),AcquisitionError>{
        let path=self.root().join(r.payload());let (id,size)=query_file_identity_and_size(&path).map_err(|_|AcquisitionError::RecoveryRequired)?;
        let expected=ExpectedFile {content:ContentIdentity {representation:Representation::Archive,sha256:&r.hash},identity:id,length:r.length,links:1};
        let verified=self.scope.verify(&r.payload(),&expected).map_err(|_|AcquisitionError::IntegrityFailure)?;
        record.canonical.physical_identity=Some(PhysicalFileIdentity {volume_serial:id.volume_serial_number,file_index:id.file_index,
            hardlink_count:size.link_count,physical_allocated_bytes:verified.observation().allocated_bytes.unwrap_or(0),logical_bytes:r.length});
        record.owner=None;record.state=AcquisitionState::Published;self.save(r,record)
    }
    pub fn acquire<'a>(&'a self,r:&'a AcquisitionRequest,consumer:&str,control:&WaitControl<'_>,
        producer:impl FnOnce(u32)->Result<Vec<u8>,AcquisitionError>)->Result<Acquired<'a>,AcquisitionError>{
        self.acquire_inner(r,consumer,control,producer,||{})
    }
    fn acquire_inner<'a>(&'a self,r:&'a AcquisitionRequest,consumer:&str,control:&WaitControl<'_>,
        producer:impl FnOnce(u32)->Result<Vec<u8>,AcquisitionError>,after_publish:impl FnOnce())->Result<Acquired<'a>,AcquisitionError>{
        label(consumer)?;let started=Instant::now();let _lock=self.lock(r,control)?;let wait_us=started.elapsed().as_micros() as u64;
        let mut record=self.read(r)?;let mut performed=false;
        if record.pending_retirement||record.state==AcquisitionState::Retired{return Err(AcquisitionError::Retired);}
        if record.state==AcquisitionState::Invalidated{return Err(AcquisitionError::Invalidated);}
        if record.owner.as_ref().is_some_and(|owner|liveness(owner)!=ProcessLiveness::Terminated){return Err(AcquisitionError::RecoveryRequired);}
        if record.state!=AcquisitionState::Published {
            let has_payload=self.root().join(r.payload()).exists();
            if has_payload {
                if record.state!=AcquisitionState::Verifying||record.owner.is_none(){return Err(AcquisitionError::OwnershipUnknown);}
                if self.adopt_orphan(r,&mut record).is_err(){record.state=AcquisitionState::Invalidated;self.save(r,&record)?;return Err(AcquisitionError::IntegrityFailure);}
            }else{
                let mut entries=std::fs::read_dir(self.root()).map_err(|_|AcquisitionError::Io)?;
                let names:Vec<_>=entries.by_ref().take(257).collect();
                if names.iter().any(|n|n.is_err()){return Err(AcquisitionError::RecoveryRequired);}
                if names.len()>256||(!self.root().join(format!("{}.json",r.key)).exists() && names.iter().filter(|n|n.as_ref().is_ok_and(|e|e.file_name().to_string_lossy().ends_with(".json"))).count()>=MAX_KEYS)
                    || record.attempts>=MAX_ATTEMPTS{return Err(AcquisitionError::Capacity);}
                let created=get_process_creation_time(std::process::id()).ok_or(AcquisitionError::OwnershipUnknown)?;
                record.state=AcquisitionState::Reserved;record.attempts+=1;
                record.owner=Some(LeasedProcess {pid:std::process::id(),process_creation_time:Some(created),owner_token:"fixture-acquisition".into(),registered_at_unix:0});
                self.save(r,&record)?;record.state=AcquisitionState::Acquiring;self.save(r,&record)?;
                let data=match producer(record.attempts){Ok(data)=>data,Err(error)=>{record.state=AcquisitionState::RecoveryRequired;record.owner=None;self.save(r,&record)?;return Err(error);}};
                if let Err(error)=control.check(started){record.state=AcquisitionState::RecoveryRequired;record.owner=None;self.save(r,&record)?;return Err(error);}
                if data.len() as u64!=r.length||!sha256_hex(&data).eq_ignore_ascii_case(&r.hash){record.state=AcquisitionState::Invalidated;record.owner=None;self.save(r,&record)?;return Err(AcquisitionError::IntegrityFailure);}
                let source_name=format!("{}.source-{}",r.key,record.attempts);let path=self.root().join(&source_name);
                let mut file=OpenOptions::new().write(true).create_new(true).open(&path).map_err(|_|AcquisitionError::RecoveryRequired)?;
                file.write_all(&data).and_then(|_|file.sync_all()).map_err(|_|AcquisitionError::RecoveryRequired)?;drop(file);
                let (id,_)=query_file_identity_and_size(&path).map_err(|_|AcquisitionError::RecoveryRequired)?;
                let expected=ExpectedFile {content:ContentIdentity {representation:Representation::Archive,sha256:&r.hash},identity:id,length:r.length,links:1};
                let mut source=self.scope.verify(&source_name,&expected).map_err(|_|AcquisitionError::IntegrityFailure)?;
                record.state=AcquisitionState::Verifying;self.save(r,&record)?;
                let decision=protection::protection_decision(&r.resource,DecisionClass::CompatibleReuseCandidate,true,true,Ok(()),Some(false),true);
                let published=protection::copy_fixture(&mut source,&self.scope,&r.payload(),&decision).map_err(|_|AcquisitionError::RecoveryRequired)?;
                after_publish();
                record.canonical.physical_identity=Some(PhysicalFileIdentity {volume_serial:published.volume,file_index:published.file_id,
                    hardlink_count:published.links,physical_allocated_bytes:published.allocated_bytes.unwrap_or(0),logical_bytes:published.length});
                record.owner=None;record.state=AcquisitionState::Published;self.save(r,&record)?;performed=true;
            }
        }
        let source=match self.inspect(r,&record){Ok(source)=>source,Err(error)=>{record.state=AcquisitionState::Invalidated;self.save(r,&record)?;return Err(error);}};
        if !record.canonical.registered_consumers.iter().any(|id|id==consumer){
            if record.canonical.registered_consumers.len()>=MAX_CONSUMERS{return Err(AcquisitionError::Capacity);}
            record.canonical.registered_consumers.push(consumer.into());
        }
        if record.canonical.active_leases.iter().any(|id|id==consumer){return Err(AcquisitionError::Conflict);}
        record.canonical.active_leases.push(consumer.into());
        record.leased_processes.push(LeasedProcess {pid:std::process::id(),process_creation_time:get_process_creation_time(std::process::id()),owner_token:consumer.into(),registered_at_unix:0});
        self.save(r,&record)?;
        let receipt=AcquisitionReceipt {key:r.key.clone(),performed_acquisition:performed,attempt:record.attempts,coordination_micros:wait_us,
            verification:source.observation().clone(),physical_sharing_permitted:false};
        Ok(Acquired {coordinator:self,request:r,consumer:consumer.into(),source:Some(source),receipt,finished:false})
    }
    fn control<'a>(flag:&'a AtomicBool)->WaitControl<'a>{WaitControl {timeout:Duration::from_secs(2),cancelled:flag}}
    fn release(&self,r:&AcquisitionRequest,consumer:&str)->Result<(),AcquisitionError>{
        let flag=AtomicBool::new(false);let _lock=self.lock(r,&Self::control(&flag))?;let mut data=self.read(r)?;
        data.canonical.active_leases.retain(|id|id!=consumer);data.leased_processes.retain(|p|p.owner_token!=consumer);self.save(r,&data)
    }
    pub fn unregister(&self,r:&AcquisitionRequest,consumer:&str)->Result<(),AcquisitionError>{
        let flag=AtomicBool::new(false);let _lock=self.lock(r,&Self::control(&flag))?;let mut data=self.read(r)?;
        if data.canonical.active_leases.iter().any(|id|id==consumer){return Err(AcquisitionError::RetirementBlocked);}
        data.canonical.registered_consumers.retain(|id|id!=consumer);self.save(r,&data)
    }
    pub fn offline_pin(&self,r:&AcquisitionRequest,pinned:bool)->Result<(),AcquisitionError>{
        let flag=AtomicBool::new(false);let _lock=self.lock(r,&Self::control(&flag))?;let mut data=self.read(r)?;
        data.canonical.offline_retention=if pinned{OfflineRetentionRequirement::CriticalOffline}else{OfflineRetentionRequirement::Disposable};self.save(r,&data)
    }
    pub fn reconcile_exited(&self,r:&AcquisitionRequest)->Result<(),AcquisitionError>{
        let flag=AtomicBool::new(false);let _lock=self.lock(r,&Self::control(&flag))?;let mut data=self.read(r)?;
        let dead:Vec<_>=data.leased_processes.iter().filter(|p|liveness(p)==ProcessLiveness::Terminated).map(|p|p.owner_token.clone()).collect();
        data.leased_processes.retain(|p|!dead.contains(&p.owner_token));data.canonical.active_leases.retain(|id|!dead.contains(id));self.save(r,&data)
    }
    /// Logical retirement eligibility only. Does not unlink/reclaim any file.
    pub fn request_retirement(&self,r:&AcquisitionRequest)->Result<(),AcquisitionError>{
        let flag=AtomicBool::new(false);let _lock=self.lock(r,&Self::control(&flag))?;let mut data=self.read(r)?;
        data.pending_retirement=true;self.save(r,&data)?;
        if !data.canonical.registered_consumers.is_empty()||!data.canonical.active_leases.is_empty()||!data.leased_processes.is_empty()
            || data.canonical.offline_retention!=OfflineRetentionRequirement::Disposable||data.owner.is_some(){return Err(AcquisitionError::RetirementBlocked);}
        if data.state!=AcquisitionState::Published&&data.state!=AcquisitionState::Retired{return Err(AcquisitionError::RetirementBlocked);}
        match self.inspect(r,&data){Ok(_verified)=>(),Err(error)=>{data.state=AcquisitionState::Invalidated;self.save(r,&data)?;return Err(error);}}
        data.state=AcquisitionState::Retired;self.save(r,&data)
    }
}

#[cfg(all(test,windows))]
#[path="coordinated_acquisition_tests.rs"]mod tests;
