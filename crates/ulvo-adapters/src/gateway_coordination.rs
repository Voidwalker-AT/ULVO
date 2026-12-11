//! Explicit gateway integration, restricted to owned E: audit fixtures.
//! This is not native package provisioning, package-tree copying or live routing.
use super::{GatewayResolver,command_from_resolution};
use std::{fs::{File,OpenOptions},io::{Read,Write},path::{Path,PathBuf},process::Command,time::{Instant,SystemTime,UNIX_EPOCH}};
use serde::{Serialize,Deserialize};
use ulvo_core::{Resource,ResourceKind};
use crate::{FileSystemIdentity,bounded_read,query_file_identity_and_size,reject_links};
use crate::coordinated_acquisition::{AcquisitionRequest,AcquisitionError,FixtureCoordinator,WaitControl};
use crate::immutable_protection::{FixtureScope,ExpectedFile,ProtectionOutcome,protection_decision,MAX_FIXTURE_BYTES};
use crate::shadow_resolution::{self as canonical,ResourceRequest,Candidate,ContentIdentity,Representation,Profile,Facet,
    Availability,VerificationEvidence,Placement,DecisionClass,GatewayObservation};

pub const FIXTURE_OWNER:&str="ULVO_PHASE4_GATEWAY_FIXTURE";
pub const AUDIT_ROOT:&str="E:/Workspace/Audits/ULVO/Phase4GatewayIntegration";
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize,Default)]
#[serde(rename_all="SCREAMING_SNAKE_CASE")]
pub enum AcquisitionMode {#[default] Disabled,Observe,IsolatedCoordinated}
impl std::str::FromStr for AcquisitionMode {
    type Err=IntegrationError;
    fn from_str(s:&str)->Result<Self,Self::Err>{match s {"DISABLED"=>Ok(Self::Disabled),"OBSERVE"=>Ok(Self::Observe),
        "ISOLATED_COORDINATED"=>Ok(Self::IsolatedCoordinated),_=>Err(IntegrationError::UnknownMode)}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="SCREAMING_SNAKE_CASE")]
pub enum IntegrationError {UnknownMode,FixtureRequired,Boundary,Ownership,Metadata,Unsupported,Compatibility(DecisionClass),
    Integrity,Capacity,LegacyResolution,Execution,Acquisition(AcquisitionError)}
impl From<AcquisitionError> for IntegrationError{fn from(e:AcquisitionError)->Self{Self::Acquisition(e)}}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct FixtureManifest {
    pub schema:u32,pub wanted:Resource,pub observed:Option<Resource>,pub profile:Profile,
    pub wanted_facts:Vec<(Facet,String)>,pub observed_facts:Vec<(Facet,String)>,
    pub source_volume:u64,pub source_id:u64,pub source_length:u64,
    pub coordinator_volume:u64,pub coordinator_id:u64,
}
pub struct GatewayFixture {scope:FixtureScope,coordinator:FixtureCoordinator,manifest:FixtureManifest}
#[derive(Debug,Serialize)]
pub struct CoordinationEvidence {
    pub mode:AcquisitionMode,pub compatibility:DecisionClass,pub eligible:bool,pub acquired:bool,
    pub private_copy:bool,pub physical_sharing_permitted:bool,pub lock_wait_us:u64,
    pub source_verification_us:u64,pub published_verification_receipt_us:u64,pub destination_verification_us:u64,
    pub acquisition_pipeline_us:u64,pub private_copy_pipeline_us:u64,pub preparation_us:u64,
    pub rejection:Option<IntegrationError>,
    #[serde(skip)]pub shadow:Option<GatewayObservation>,
}
fn audit_root()->PathBuf{
    #[cfg(test)]
    {std::env::var_os("ULVO_PHASE4_AUDIT_ROOT").map(PathBuf::from).unwrap_or_else(||std::env::temp_dir().join("ulvo_phase4_gateway_integration"))}
    #[cfg(not(test))]
    {PathBuf::from(AUDIT_ROOT)}
}
fn bounded_root(root:&Path)->Result<PathBuf,IntegrationError>{
    if !cfg!(windows)||!root.is_absolute(){return Err(IntegrationError::Boundary);}
    reject_links(root).map_err(|_|IntegrationError::Boundary)?;
    let audit_base=audit_root();
    reject_links(&audit_base).map_err(|_|IntegrationError::Boundary)?;
    let audit=audit_base.canonicalize().map_err(|_|IntegrationError::Boundary)?;
    let parent=root.parent().ok_or(IntegrationError::Boundary)?.canonicalize().map_err(|_|IntegrationError::Boundary)?;
    if !parent.starts_with(&audit)||parent==audit||root.components().count()>24{return Err(IntegrationError::Boundary);}
    let leaf=root.file_name().and_then(|v|v.to_str()).ok_or(IntegrationError::Boundary)?;
    if leaf.is_empty()||leaf.len()>96||!leaf.bytes().all(|b|b.is_ascii_alphanumeric()||b"-_.".contains(&b)){return Err(IntegrationError::Boundary);}
    Ok(parent.join(leaf))
}
impl GatewayFixture {
    /// Trusted fixture-controller setup only; never accepts/adopts an existing root.
    /// The native descriptor is controller evidence, not a native cache signature.
    pub fn create(root:&Path,mut manifest:FixtureManifest,bytes:&[u8])->Result<Self,IntegrationError>{
        let root=bounded_root(root)?;
        if bytes.len() as u64>MAX_FIXTURE_BYTES{return Err(IntegrationError::Capacity);}
        let scope=FixtureScope::create(&root,FIXTURE_OWNER).map_err(|_|IntegrationError::Ownership)?;
        let mut source=OpenOptions::new().write(true).create_new(true).open(scope.root().join("input.exe")).map_err(|_|IntegrationError::Integrity)?;
        source.write_all(bytes).and_then(|_|source.sync_all()).map_err(|_|IntegrationError::Integrity)?;drop(source);
        let (id,size)=query_file_identity_and_size(&scope.root().join("input.exe")).map_err(|_|IntegrationError::Integrity)?;
        manifest.wanted.installation_path=Some(scope.root().join("input.exe").to_string_lossy().into_owned());
        if let Some(observed)=manifest.observed.as_mut(){observed.installation_path=manifest.wanted.installation_path.clone();}
        manifest.source_volume=id.volume_serial_number;manifest.source_id=id.file_index;manifest.source_length=size.logical_bytes;
        let coordinator=FixtureCoordinator::create(&scope.root().join("acquisition"),FIXTURE_OWNER)?;
        let (id,_)=query_file_identity_and_size(coordinator.root()).map_err(|_|IntegrationError::Ownership)?;
        manifest.coordinator_volume=id.volume_serial_number;manifest.coordinator_id=id.file_index;
        let data=serde_json::to_vec(&manifest).map_err(|_|IntegrationError::Metadata)?;
        if data.len()>65536{return Err(IntegrationError::Capacity);}
        let mut file=OpenOptions::new().write(true).create_new(true).open(scope.root().join("fixture.json")).map_err(|_|IntegrationError::Metadata)?;
        file.write_all(&data).and_then(|_|file.sync_all()).map_err(|_|IntegrationError::Metadata)?;
        Ok(Self {scope,coordinator,manifest})
    }
    pub fn open(root:&Path)->Result<Self,IntegrationError>{
        let root=bounded_root(root)?;
        let (id,_)=query_file_identity_and_size(&root).map_err(|_|IntegrationError::Ownership)?;
        let scope=FixtureScope::resume_fixture(&root,FIXTURE_OWNER,id).map_err(|_|IntegrationError::Ownership)?;
        let text=bounded_read(&scope.root().join("fixture.json")).map_err(|_|IntegrationError::Metadata)?;
        if text.len()>65536{return Err(IntegrationError::Capacity);}
        let manifest:FixtureManifest=serde_json::from_str(&text).map_err(|_|IntegrationError::Metadata)?;
        if manifest.schema!=1||manifest.source_length>MAX_FIXTURE_BYTES||manifest.wanted_facts.len()>16||manifest.observed_facts.len()>16{return Err(IntegrationError::Metadata);}
        let coordinator=FixtureCoordinator::resume(&scope.root().join("acquisition"),FIXTURE_OWNER,FileSystemIdentity {
            volume_serial_number:manifest.coordinator_volume,file_index:manifest.coordinator_id})?;
        Ok(Self {scope,coordinator,manifest})
    }
    pub fn root(&self)->&Path{self.scope.root()}
    pub fn manifest(&self)->&FixtureManifest{&self.manifest}
    fn bind_selection(&self,selected:&Resource,program:&Path)->Result<FileSystemIdentity,IntegrationError>{
        let m=&self.manifest;
        if selected.resource_id!=m.wanted.resource_id{return Err(IntegrationError::Ownership);}
        let (id,_)=query_file_identity_and_size(program).map_err(|_|IntegrationError::Integrity)?;
        if id!=(FileSystemIdentity {volume_serial_number:m.source_volume,file_index:m.source_id}){return Err(IntegrationError::Integrity);}
        let facts:Vec<_>=m.wanted_facts.iter().map(|(k,v)|(*k,v.as_str())).collect();
        let have:Vec<_>=m.observed_facts.iter().map(|(k,v)|(*k,v.as_str())).collect();
        let expected=m.wanted.provenance.as_ref().and_then(|p|p.expected_sha256.as_deref()).ok_or(IntegrationError::Metadata)?;
        let actual=selected.provenance.as_ref().and_then(|p|p.expected_sha256.as_deref()).ok_or(IntegrationError::Metadata)?;
        let request=ResourceRequest {query:&m.wanted.name,required:Some(&m.wanted),exact_id:None,profile:m.profile,facts:&facts,
            content:Some(ContentIdentity {representation:Representation::Executable,sha256:expected})};
        let decision=canonical::resolve_compatibility(&request,[Candidate {resource:selected,facts:&have,
            content:Some(ContentIdentity {representation:Representation::Executable,sha256:actual}),availability:Availability::Observed,
            verification:VerificationEvidence::Current,placement:Placement::CopyRequired,in_use:Some(false)}]);
        if decision.class!=DecisionClass::CompatibleReuseCandidate{return Err(IntegrationError::Compatibility(decision.class));}Ok(id)
    }
    fn evaluate(&self)->Result<(AcquisitionRequest,DecisionClass),IntegrationError>{
        let m=&self.manifest;
        // Only a regular executable with fixture-controller provenance is qualified.
        // Native wheel/package trees and manager operations are typed unsupported.
        if m.profile!=Profile::Executable||m.wanted.resource_kind!=ResourceKind::Executable
            ||m.wanted.provenance.as_ref().is_none_or(|p|p.source_type!="phase4-offline-fixture") {return Err(IntegrationError::Unsupported);}
        let hash=m.wanted.provenance.as_ref().and_then(|p|p.expected_sha256.as_deref()).ok_or(IntegrationError::Metadata)?;
        let facts:Vec<_>=m.wanted_facts.iter().map(|(k,v)|(*k,v.as_str())).collect();
        let have_facts:Vec<_>=m.observed_facts.iter().map(|(k,v)|(*k,v.as_str())).collect();
        if facts.len()>16||have_facts.len()>16||facts.iter().chain(&have_facts).any(|(_,v)|v.len()>256){return Err(IntegrationError::Capacity);}
        let observed=m.observed.as_ref().ok_or(IntegrationError::Metadata)?;
        let have_hash=observed.provenance.as_ref().and_then(|p|p.expected_sha256.as_deref()).ok_or(IntegrationError::Metadata)?;
        let request=ResourceRequest {query:&m.wanted.name,required:Some(&m.wanted),exact_id:None,profile:m.profile,facts:&facts,
            content:Some(ContentIdentity {representation:Representation::Executable,sha256:hash})};
        let decision=canonical::resolve_compatibility(&request,[Candidate {resource:observed,facts:&have_facts,
            content:Some(ContentIdentity {representation:Representation::Executable,sha256:have_hash}),
            availability:Availability::Observed,verification:VerificationEvidence::Current,placement:Placement::CopyRequired,in_use:Some(false)}]);
        if decision.class!=DecisionClass::CompatibleReuseCandidate{return Err(IntegrationError::Compatibility(decision.class));}
        if observed.provenance.as_ref().is_none_or(|p|p.source_type!="phase4-offline-fixture") {return Err(IntegrationError::Ownership);}
        let policy=protection_decision(&m.wanted,decision.class,true,true,Ok(()),Some(false),true);
        if policy.outcome!=ProtectionOutcome::CopyRequired{return Err(IntegrationError::Compatibility(DecisionClass::UnknownCompatibility));}
        Ok((AcquisitionRequest::new(&request,m.source_length,true,true)?,decision.class))
    }
}
impl GatewayResolver<'_> {
    /// Reuses the existing gateway; caller executes the prepared command while
    /// the canonical lease and private executable verification handle are held.
    pub fn with_acquisition<T>(&self,mode:AcquisitionMode,fixture:Option<&GatewayFixture>,query:&str,args:&[String],
        control:&WaitControl<'_>,execute:impl FnOnce(Command)->Result<T,String>)->Result<(T,CoordinationEvidence),IntegrationError>{
        let started=Instant::now();
        let mut evidence=CoordinationEvidence {mode,compatibility:DecisionClass::UnknownCompatibility,eligible:false,acquired:false,
            private_copy:false,physical_sharing_permitted:false,lock_wait_us:0,source_verification_us:0,published_verification_receipt_us:0,
            destination_verification_us:0,acquisition_pipeline_us:0,private_copy_pipeline_us:0,preparation_us:0,rejection:None,shadow:None};
        if mode!=AcquisitionMode::IsolatedCoordinated {
            let command=if mode==AcquisitionMode::Observe {
                let (command,shadow)=self.build_command_with_shadow(query,args);evidence.shadow=Some(shadow);
                if let Some(f)=fixture {match f.evaluate(){
                    Ok((_,class))=>{
                        let binding=self.resolve_resource_deterministic(query).map_err(|_|IntegrationError::LegacyResolution).and_then(|r|
                            command.as_ref().map_err(|_|IntegrationError::LegacyResolution).and_then(|c|f.bind_selection(r,Path::new(c.get_program()))));
                        if let Err(error)=binding{if let IntegrationError::Compatibility(class)=error{evidence.compatibility=class;}evidence.rejection=Some(error);}else{
                        let hash=f.manifest.wanted.provenance.as_ref().unwrap().expected_sha256.as_ref().unwrap();
                        let expected=ExpectedFile {content:ContentIdentity {representation:Representation::Executable,sha256:hash},
                            identity:FileSystemIdentity {volume_serial_number:f.manifest.source_volume,file_index:f.manifest.source_id},length:f.manifest.source_length,links:1};
                        match f.scope.verify("input.exe",&expected){Ok(verified)=>{evidence.compatibility=class;evidence.eligible=true;evidence.source_verification_us=verified.observation().duration_micros;},
                            Err(_)=>evidence.rejection=Some(IntegrationError::Integrity)}
                        }
                    },Err(error)=>{if let IntegrationError::Compatibility(class)=error{evidence.compatibility=class;}evidence.rejection=Some(error);}
                }}else{evidence.rejection=Some(IntegrationError::FixtureRequired);}
                command
            }else{self.build_command(query,args)}.map_err(|_|IntegrationError::LegacyResolution)?;
            evidence.preparation_us=started.elapsed().as_micros() as u64;
            return Ok((execute(command).map_err(|_|IntegrationError::Execution)?,evidence));
        }
        let fixture=fixture.ok_or(IntegrationError::FixtureRequired)?;
        fixture.scope.check().map_err(|_|IntegrationError::Ownership)?;
        let (request,class)=fixture.evaluate()?;evidence.compatibility=class;evidence.eligible=true;
        let mut legacy=self.resolve_tool(query).map_err(|_|IntegrationError::LegacyResolution)?;
        // The requested registered execution must be the fixture's exact input,
        // not another native executable selected by a fuzzy name.
        let selected=fixture.bind_selection(self.resolve_resource_deterministic(query).map_err(|_|IntegrationError::LegacyResolution)?,&legacy.executable_path)?;
        let hash=fixture.manifest.wanted.provenance.as_ref().unwrap().expected_sha256.as_ref().unwrap();
        let expected=ExpectedFile {content:ContentIdentity {representation:Representation::Executable,sha256:hash},
            identity:selected,length:fixture.manifest.source_length,links:1};
        let source=fixture.scope.verify("input.exe",&expected).map_err(|_|IntegrationError::Integrity)?;
        evidence.source_verification_us=source.observation().duration_micros;
        let consumer=format!("gateway-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|IntegrationError::Execution)?.as_nanos());
        let acquisition_started=Instant::now();
        let mut acquired=fixture.coordinator.acquire(&request,&consumer,control,|_|{
            let mut bytes=Vec::new();File::open(fixture.root().join("input.exe")).map_err(|_|AcquisitionError::Io)?
                .take(MAX_FIXTURE_BYTES+1).read_to_end(&mut bytes).map_err(|_|AcquisitionError::Io)?;Ok(bytes)
        })?;
        evidence.acquisition_pipeline_us=acquisition_started.elapsed().as_micros() as u64;
        let result=(||{
            if control.cancelled.load(std::sync::atomic::Ordering::Acquire){return Err(IntegrationError::Acquisition(AcquisitionError::Cancelled));}
            let entries=std::fs::read_dir(fixture.root()).map_err(|_|IntegrationError::Capacity)?.take(129).collect::<Result<Vec<_>,_>>().map_err(|_|IntegrationError::Ownership)?;
            if entries.len()>128{return Err(IntegrationError::Capacity);}
            let destination=FixtureScope::create(&fixture.root().join(&consumer),FIXTURE_OWNER).map_err(|_|IntegrationError::Ownership)?;
            let copy_started=Instant::now();let copied=acquired.copy_private(&destination,"run.exe")?;
            evidence.private_copy_pipeline_us=copy_started.elapsed().as_micros() as u64;
            if copied.file_id==acquired.receipt().verification.file_id||copied.links!=1{return Err(IntegrationError::Integrity);}
            let expected=ExpectedFile {content:ContentIdentity {representation:Representation::Executable,sha256:hash},
                identity:FileSystemIdentity {volume_serial_number:copied.volume,file_index:copied.file_id},length:copied.length,links:1};
            let _verified=destination.verify("run.exe",&expected).map_err(|_|IntegrationError::Integrity)?;
            evidence.destination_verification_us=_verified.observation().duration_micros;
            if control.cancelled.load(std::sync::atomic::Ordering::Acquire){return Err(IntegrationError::Acquisition(AcquisitionError::Cancelled));}
            evidence.acquired=acquired.receipt().performed_acquisition;evidence.private_copy=true;
            evidence.lock_wait_us=acquired.receipt().coordination_micros;
            evidence.published_verification_receipt_us=acquired.receipt().verification.duration_micros;
            legacy.executable_path=ulvo_core::strip_unc_prefix(&destination.root().join("run.exe"));
            evidence.preparation_us=started.elapsed().as_micros() as u64;
            execute(command_from_resolution(legacy,args)).map_err(|_|IntegrationError::Execution)
        })();
        // Also release on execution/spawn/copy errors; references remain for audit.
        acquired.finish()?;drop(source);result.map(|value|(value,evidence))
    }
}

#[cfg(all(test,windows))]
#[path="gateway_coordination_tests.rs"]mod tests;
