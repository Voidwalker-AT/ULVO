//! Conservative policy and bounded, explicitly owned fixture qualification.
//! No gateway, native-store maintenance, registry or provisioning caller.
use std::{fs::{File, OpenOptions}, io::{Read, Seek, SeekFrom, Write}, path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering}, time::Instant};
use serde::{Serialize, Deserialize};
use ulvo_core::{Ownership, Resource};
use crate::{FileSystemIdentity, FileSizeInfo, reject_links, sha256_hex};
use crate::shadow_resolution::{ContentIdentity, DecisionClass, Representation};

pub const MAX_FIXTURE_BYTES:u64=8*1024*1024;
static NEXT:AtomicU64=AtomicU64::new(1);

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="SCREAMING_SNAKE_CASE")]
pub enum ImmutabilityState {Unverified,VerifiedImmutable,ShareEligible,PrivateCopyRequired,
    TamperSuspected,TamperConfirmed,Invalidated,Unknown}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="SCREAMING_SNAKE_CASE")]
pub enum ProtectionOutcome {ShareAllowed,CopyRequired,SourceUntrusted,ResourceIncompatible,
    ResourceUnavailable,ProtectionUnknown}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum ProtectionReason {NativeOwnerUnknown,ProvenanceUnknown,IntegrityUnknown,IntegrityMismatch,
    IdentityChanged,LinksChanged,WriterOrAccessConflict,Missing,Unsupported,CompatibilityUnknown,
    CompatibilityMismatch,MutableState,WriterKnown,IsolationUnqualified,PrivateCopyIsolation,
    OwnershipChanged,MetadataChanged,InvalidTransition,CrossVolume,DestinationExists,Interrupted,IoFailure}

#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct ProtectionDecision {
    pub outcome:ProtectionOutcome,pub state:ImmutabilityState,pub reasons:Vec<ProtectionReason>,
    pub physical_sharing_permitted:bool,pub execution_authorized:bool,
    #[serde(skip)]
    admitted_hash:Option<String>,
}

/// Authority and compatibility remain the caller's established evidence. A
/// registry Verified bit or a caller's hash is not independent provenance.
pub fn protection_decision(resource:&Resource, compatibility:DecisionClass,
    native_owner_verified:bool,trusted_provenance:bool, integrity:Result<(),ProtectionReason>, active_writer:Option<bool>,
    mutation_known:bool)->ProtectionDecision {
    use ProtectionOutcome::*;use ProtectionReason::*;use ImmutabilityState::*;
    let mut reasons=Vec::new();
    let owner=native_owner_verified && matches!(resource.ownership,Ownership::Managed|Ownership::External)
        && resource.manager.as_deref().is_some_and(|m|matches!(m,"uv"|"cargo"));
    let trusted_provenance=trusted_provenance && resource.provenance.as_ref().and_then(|p|p.expected_sha256.as_ref())
        .is_some_and(|h|h.len()==64 && h.bytes().all(|b|b.is_ascii_hexdigit()));
    let (outcome,state)=if compatibility==DecisionClass::NotFound {
        reasons.push(Missing);(ResourceUnavailable,Unknown)
    }else if compatibility==DecisionClass::Incompatible {
        reasons.push(CompatibilityMismatch);(ResourceIncompatible,Invalidated)
    }else if !owner || !trusted_provenance {
        if !owner{reasons.push(NativeOwnerUnknown);}if !trusted_provenance{reasons.push(ProvenanceUnknown);}
        (SourceUntrusted,Unverified)
    }else if let Err(reason)=integrity {
        reasons.push(reason);
        match reason {
            Missing=>(ResourceUnavailable,Invalidated),
            IntegrityMismatch|IdentityChanged|LinksChanged=>(SourceUntrusted,TamperConfirmed),
            _=>(ProtectionUnknown,TamperSuspected),
        }
    }else if active_writer==Some(true) {
        reasons.push(WriterKnown);(ProtectionUnknown,TamperSuspected)
    }else{
        if !matches!(compatibility,DecisionClass::ExactCompatible|DecisionClass::CompatibleReuseCandidate){reasons.push(CompatibilityUnknown);}
        if !mutation_known || resource.storage_profile.as_ref().is_none_or(|p|!p.is_immutable){reasons.push(MutableState);}
        if active_writer.is_none(){reasons.push(WriterOrAccessConflict);}
        // No cross-consumer write-isolation mechanism has been qualified for
        // these native NTFS stores. Attributes/ACL claims never upgrade this.
        reasons.push(IsolationUnqualified);reasons.push(PrivateCopyIsolation);
        (CopyRequired,PrivateCopyRequired)
    };
    let admitted_hash=if outcome==CopyRequired {
        resource.provenance.as_ref().and_then(|p|p.expected_sha256.as_ref())
            .filter(|h|h.len()==64 && h.bytes().all(|b|b.is_ascii_hexdigit())).map(|h|h.to_ascii_lowercase())
    }else{None};
    ProtectionDecision {outcome,state,reasons,physical_sharing_permitted:false,execution_authorized:false,admitted_hash}
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum IntegrityEvent {VerifySemanticPayload,RequirePrivateCopy,Suspect,Confirm,Invalidate,Reacquire}
/// State bookkeeping is not a capability, sharing authorization or repair.
pub fn transition(state:ImmutabilityState,event:IntegrityEvent)->Result<ImmutabilityState,ProtectionReason> {
    use ImmutabilityState::*;use IntegrityEvent::*;
    match (state,event) {
        (Unverified|Unknown,VerifySemanticPayload)=>Ok(VerifiedImmutable),
        (VerifiedImmutable|Unverified|Unknown,RequirePrivateCopy)=>Ok(PrivateCopyRequired),
        (Unverified|VerifiedImmutable|PrivateCopyRequired,Suspect)=>Ok(TamperSuspected),
        (Unverified|VerifiedImmutable|PrivateCopyRequired|TamperSuspected,Confirm)=>Ok(TamperConfirmed),
        (TamperSuspected|TamperConfirmed|VerifiedImmutable|PrivateCopyRequired,Invalidate)=>Ok(Invalidated),
        (Invalidated,Reacquire)=>Ok(Unverified),
        _=>Err(ProtectionReason::InvalidTransition),
    }
}

pub struct ExpectedFile<'a> {
    pub content:ContentIdentity<'a>,pub identity:FileSystemIdentity,
    pub length:u64,pub links:u32,
}

/// No paths, content or credentials enter automatic diagnostics.
#[derive(Clone,Debug,Serialize)]
pub struct IntegrityObservation {
    pub length:u64,pub volume:u64,pub file_id:u64,pub links:u32,
    pub allocated_bytes:Option<u64>,pub sha256:String,pub duration_micros:u64,
}

pub struct FixtureScope {root:PathBuf,owner:String,dir:File,identity:FileSystemIdentity}
pub struct VerifiedFile<'a> {scope:&'a FixtureScope,file:File,name:String,expected_hash:String,
    identity:FileSystemIdentity,size:FileSizeInfo,readonly:bool,observation:IntegrityObservation}
impl VerifiedFile<'_> {pub fn observation(&self)->&IntegrityObservation{&self.observation}}

fn leaf(name:&str)->Result<(),ProtectionReason> {
    let upper=name.split('.').next().unwrap_or("").to_ascii_uppercase();
    if name.is_empty() || name=="." || name==".." || name.ends_with('.') || name.len()>120
        || !name.bytes().all(|c|c.is_ascii_alphanumeric()||b"-_.".contains(&c))
        || ["CON","PRN","AUX","NUL"].contains(&upper.as_str())
        || (upper.len()==4 && (upper.starts_with("COM")||upper.starts_with("LPT")) && upper.as_bytes()[3].is_ascii_digit())
    {return Err(ProtectionReason::Unsupported);}Ok(())
}
fn io_error(error:std::io::Error)->ProtectionReason {
    if error.kind()==std::io::ErrorKind::NotFound {ProtectionReason::Missing}
    else if matches!(error.raw_os_error(),Some(5|32|33)){ProtectionReason::WriterOrAccessConflict}
    else {ProtectionReason::IoFailure}
}

impl FixtureScope {
    /// Explicit new owned scope only. Existing directories cannot be adopted.
    /// Namespace ancestors must be trusted; this is not a hostile-host sandbox.
    pub fn create(root:&Path,owner:&str)->Result<Self,ProtectionReason> {
        if !cfg!(windows){return Err(ProtectionReason::Unsupported);}
        if !root.is_absolute() || owner.is_empty() || owner.len()>256{return Err(ProtectionReason::Unsupported);}
        reject_links(root).map_err(|_|ProtectionReason::Unsupported)?;
        std::fs::create_dir(root).map_err(io_error)?;
        // Pin and inspect the new directory without following a last-component
        // reparse point before canonicalization or any owner-marker write.
        let dir=native::open_directory(root)?;
        let (identity,size)=native::information(&dir)?;
        if size.is_reparse{return Err(ProtectionReason::Unsupported);}
        reject_links(root).map_err(|_|ProtectionReason::Unsupported)?;
        let root=root.canonicalize().map_err(io_error)?;
        if crate::query_file_identity_and_size(&root).map_err(|_|ProtectionReason::OwnershipChanged)?.0!=identity {
            return Err(ProtectionReason::OwnershipChanged);
        }
        let mut marker=OpenOptions::new().write(true).create_new(true).open(root.join(".phase2-owner")).map_err(io_error)?;
        marker.write_all(owner.as_bytes()).and_then(|_|marker.sync_all()).map_err(io_error)?;drop(marker);
        Ok(Self {root,owner:owner.into(),dir,identity})
    }
    pub fn root(&self)->&Path{&self.root}
    /// Crate-internal continuation of a controller-owned fixture, never a
    /// native-store adoption API. The trusted controller retains the original
    /// directory identity across process interruption.
    pub(crate) fn resume_fixture(root:&Path,owner:&str,expected:FileSystemIdentity)->Result<Self,ProtectionReason>{
        if !cfg!(windows) || owner.is_empty() || owner.len()>256{return Err(ProtectionReason::Unsupported);}
        reject_links(root).map_err(|_|ProtectionReason::Unsupported)?;
        let dir=native::open_directory(root)?;let (identity,size)=native::information(&dir)?;
        if identity!=expected || size.is_reparse{return Err(ProtectionReason::OwnershipChanged);}
        let root=root.canonicalize().map_err(io_error)?;
        let scope=Self {root,owner:owner.into(),dir,identity};scope.check()?;Ok(scope)
    }
    pub(crate) fn check(&self)->Result<(),ProtectionReason> {
        if native::information(&self.dir)?.0!=self.identity{return Err(ProtectionReason::OwnershipChanged);}
        reject_links(&self.root).map_err(|_|ProtectionReason::OwnershipChanged)?;
        let current=crate::query_file_identity_and_size(&self.root).map_err(|_|ProtectionReason::OwnershipChanged)?.0;
        if current!=self.identity{return Err(ProtectionReason::OwnershipChanged);}
        let marker=self.root.join(".phase2-owner");reject_links(&marker).map_err(|_|ProtectionReason::OwnershipChanged)?;
        let mut file=native::open_read(&marker).map_err(|_|ProtectionReason::OwnershipChanged)?;
        if native::information(&file)?.1.is_reparse{return Err(ProtectionReason::OwnershipChanged);}
        let mut bytes=Vec::new();Read::by_ref(&mut file).take(257).read_to_end(&mut bytes).map_err(|_|ProtectionReason::OwnershipChanged)?;
        if bytes!=self.owner.as_bytes(){return Err(ProtectionReason::OwnershipChanged);}Ok(())
    }
    pub fn verify<'a>(&'a self,name:&str,expected:&ExpectedFile<'_>)->Result<VerifiedFile<'a>,ProtectionReason> {
        leaf(name)?;self.check()?;
        if expected.length>MAX_FIXTURE_BYTES || expected.content.sha256.len()!=64
            || !expected.content.sha256.bytes().all(|b|b.is_ascii_hexdigit())
            || !matches!(expected.content.representation,Representation::Archive|Representation::Executable)
        {return Err(ProtectionReason::Unsupported);}
        let path=self.root.join(name);reject_links(&path).map_err(|_|ProtectionReason::Unsupported)?;
        let mut file=native::open_read(&path)?;
        let (id,size)=native::information(&file)?;
        if id!=expected.identity{return Err(ProtectionReason::IdentityChanged);}
        if size.link_count!=expected.links{return Err(ProtectionReason::LinksChanged);}
        if size.logical_bytes!=expected.length{return Err(ProtectionReason::IntegrityMismatch);}
        let observation=verify_handle(&mut file,expected.content.sha256,id,size)?;
        let readonly=file.metadata().map_err(io_error)?.permissions().readonly();
        Ok(VerifiedFile {scope:self,file,name:name.into(),expected_hash:expected.content.sha256.to_ascii_lowercase(),identity:id,size,readonly,observation})
    }
}

fn verify_handle(file:&mut File,expected:&str,id:FileSystemIdentity,size:FileSizeInfo)->Result<IntegrityObservation,ProtectionReason> {
    let started=Instant::now();
    let (before,initial)=native::information(file)?;
    if before!=id{return Err(ProtectionReason::IdentityChanged);}
    if initial!=size{return Err(ProtectionReason::LinksChanged);}
    if size.logical_bytes>MAX_FIXTURE_BYTES || size.is_reparse || size.is_sparse || size.is_compressed{return Err(ProtectionReason::Unsupported);}
    file.seek(SeekFrom::Start(0)).map_err(io_error)?;
    let mut bytes=Vec::new();Read::by_ref(file).take(MAX_FIXTURE_BYTES+1).read_to_end(&mut bytes).map_err(io_error)?;
    let hash=sha256_hex(&bytes);
    if bytes.len() as u64!=size.logical_bytes || !hash.eq_ignore_ascii_case(expected){return Err(ProtectionReason::IntegrityMismatch);}
    if native::information(file)?!=(id,size){return Err(ProtectionReason::WriterOrAccessConflict);}
    Ok(IntegrityObservation {length:size.logical_bytes,volume:id.volume_serial_number,file_id:id.file_index,
        links:size.link_count,allocated_bytes:size.allocated_bytes,sha256:hash,duration_micros:started.elapsed().as_micros() as u64})
}

pub fn same_volume(source:FileSystemIdentity,destination:FileSystemIdentity)->Result<(),ProtectionReason> {
    if source.volume_serial_number!=destination.volume_serial_number{Err(ProtectionReason::CrossVolume)}else{Ok(())}
}

/// Private staged file remains held exclusively until a no-replace handle
/// rename publishes it. Failure retains no public destination. Crashes may
/// leave a private .stage file; this module never prunes or repairs it.
pub fn copy_fixture(source:&mut VerifiedFile<'_>,destination:&FixtureScope,name:&str,
    decision:&ProtectionDecision)->Result<IntegrityObservation,ProtectionReason> {
    copy_impl(source,destination,name,decision,|_|Ok(()))
}
fn copy_impl(source:&mut VerifiedFile<'_>,destination:&FixtureScope,name:&str,
    decision:&ProtectionDecision,after_staging:impl FnOnce(&Path)->Result<(),ProtectionReason>)->Result<IntegrityObservation,ProtectionReason> {
    if decision.outcome!=ProtectionOutcome::CopyRequired || decision.physical_sharing_permitted
        || decision.admitted_hash.as_deref()!=Some(source.expected_hash.as_str()) {return Err(ProtectionReason::Unsupported);}
    leaf(name)?;source.scope.check()?;destination.check()?;same_volume(source.identity,destination.identity)?;
    if destination.root.join(name).exists(){return Err(ProtectionReason::DestinationExists);}
    verify_handle(&mut source.file,&source.expected_hash,source.identity,source.size)?;
    let stage_name=format!(".stage-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed));
    let path=destination.root.join(&stage_name);
    let mut staged=native::create_private(&path)?;
    let result=(||{
        source.file.seek(SeekFrom::Start(0)).map_err(io_error)?;
        let copied=std::io::copy(&mut Read::by_ref(&mut source.file).take(MAX_FIXTURE_BYTES+1),&mut staged).map_err(io_error)?;
        if copied!=source.size.logical_bytes{return Err(ProtectionReason::IntegrityMismatch);}
        staged.sync_all().map_err(io_error)?;
        let (id,size)=native::information(&staged)?;
        if id==source.identity || size.link_count!=1{return Err(ProtectionReason::IdentityChanged);}
        let verified=verify_handle(&mut staged,&source.expected_hash,id,size)?;
        after_staging(&path)?;
        verify_handle(&mut source.file,&source.expected_hash,source.identity,source.size)?;
        // Verify the registered path still names the same held source.
        if crate::query_file_identity_and_size(&source.scope.root.join(&source.name)).map_err(|_|ProtectionReason::Missing)?.0!=source.identity {
            return Err(ProtectionReason::IdentityChanged);
        }
        source.scope.check()?;destination.check()?;
        let permissions=source.file.metadata().map_err(io_error)?.permissions();
        if permissions.readonly()!=source.readonly{return Err(ProtectionReason::MetadataChanged);}
        staged.set_permissions(permissions).map_err(io_error)?;
        native::publish(&staged,&destination.root.join(name))?;
        Ok(verified)
    })();
    if result.is_err(){native::discard(&staged);}
    result
}

#[cfg(windows)]
mod native {
    use super::*;use std::{ffi::c_void,os::windows::{fs::OpenOptionsExt,io::AsRawHandle,ffi::OsStrExt}};
    // FILETIME has DWORD alignment, not the u64 alignment above.
    #[repr(C)]struct HandleInfo {attrs:u32,times:[u32;6],volume:u32,high:u32,low:u32,links:u32,id_high:u32,id_low:u32}
    #[repr(C)]struct Standard {allocation:i64,eof:i64,links:u32,pending:u8,directory:u8}
    #[repr(C)]struct Rename {replace:u32,root:*mut c_void,length:u32,name:[u16;1]}
    const _:()={assert!(std::mem::size_of::<HandleInfo>()==52);assert!(std::mem::offset_of!(HandleInfo,volume)==28);};
    // Existing path API uses a locally scoped, layout-identical information
    // structure. The pointer ABI is identical; layout is asserted above.
    #[allow(clashing_extern_declarations)]
    #[link(name="kernel32")]extern "system" {
        fn GetFileInformationByHandle(h:*mut c_void,info:*mut HandleInfo)->i32;
        fn GetFileInformationByHandleEx(h:*mut c_void,class:i32,info:*mut c_void,size:u32)->i32;
        fn SetFileInformationByHandle(h:*mut c_void,class:i32,info:*mut c_void,size:u32)->i32;
    }
    pub(super) fn open_directory(p:&Path)->Result<File,ProtectionReason>{
        OpenOptions::new().read(true).access_mode(0x80).share_mode(1).custom_flags(0x02200000).open(p).map_err(io_error)
    }
    pub(super) fn open_read(p:&Path)->Result<File,ProtectionReason>{
        OpenOptions::new().read(true).share_mode(1).custom_flags(0x00200000).open(p).map_err(io_error)
    }
    pub(super) fn create_private(p:&Path)->Result<File,ProtectionReason>{
        OpenOptions::new().read(true).write(true).access_mode(0xc0010000).share_mode(0).create_new(true).custom_flags(0x00200000).open(p).map_err(io_error)
    }
    pub(super) fn information(f:&File)->Result<(FileSystemIdentity,FileSizeInfo),ProtectionReason>{
        let mut i:HandleInfo=unsafe{std::mem::zeroed()};let mut s:Standard=unsafe{std::mem::zeroed()};
        if unsafe{GetFileInformationByHandle(f.as_raw_handle(),&mut i)}==0
            || unsafe{GetFileInformationByHandleEx(f.as_raw_handle(),1,&mut s as *mut _ as *mut _,std::mem::size_of::<Standard>() as u32)}==0
        {return Err(io_error(std::io::Error::last_os_error()));}
        Ok((FileSystemIdentity {volume_serial_number:i.volume as u64,file_index:((i.id_high as u64)<<32)|i.id_low as u64},
            FileSizeInfo {logical_bytes:((i.high as u64)<<32)|i.low as u64,allocated_bytes:(s.allocation>=0).then_some(s.allocation as u64),
                link_count:i.links,is_sparse:i.attrs&0x200!=0,is_compressed:i.attrs&0x800!=0,is_reparse:i.attrs&0x400!=0}))
    }
    pub(super) fn publish(f:&File,path:&Path)->Result<(),ProtectionReason>{
        // Host qualification rejects relative RootDirectory with ERROR_INVALID_PARAMETER.
        // Use a canonical owned root, a validated single leaf and NULL root.
        // The source remains handle-bound and held exclusively across rename.
        let wide:Vec<_>=path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let offset=std::mem::offset_of!(Rename,name);let size=offset+wide.len()*2;
        let mut words=vec![0usize;size.div_ceil(std::mem::size_of::<usize>())];
        let ptr=words.as_mut_ptr() as *mut Rename;
        unsafe {(*ptr).replace=0;(*ptr).root=std::ptr::null_mut();(*ptr).length=((wide.len()-1)*2) as u32;
            std::ptr::copy_nonoverlapping(wide.as_ptr(),(ptr as *mut u8).add(offset) as *mut u16,wide.len());}
        if unsafe{SetFileInformationByHandle(f.as_raw_handle(),3,ptr as *mut _,size as u32)}==0 {
            let e=std::io::Error::last_os_error();
            #[cfg(test)]eprintln!("fixture publication Win32 error {:?}",e.raw_os_error());
            return Err(if matches!(e.raw_os_error(),Some(80|183)){ProtectionReason::DestinationExists}else{io_error(e)});
        }Ok(())
    }
    pub(super) fn discard(f:&File){let mut yes=1u32;unsafe{SetFileInformationByHandle(f.as_raw_handle(),4,&mut yes as *mut _ as *mut _,4);}}
}
#[cfg(all(test,windows))]
#[path="immutable_protection_tests.rs"]
mod tests;
#[cfg(not(windows))]
mod native {
    use super::*;
    pub(super) fn open_directory(_: &Path)->Result<File,ProtectionReason>{Err(ProtectionReason::Unsupported)}
    pub(super) fn open_read(_: &Path)->Result<File,ProtectionReason>{Err(ProtectionReason::Unsupported)}
    pub(super) fn create_private(_: &Path)->Result<File,ProtectionReason>{Err(ProtectionReason::Unsupported)}
    pub(super) fn information(_: &File)->Result<(FileSystemIdentity,FileSizeInfo),ProtectionReason>{Err(ProtectionReason::Unsupported)}
    pub(super) fn publish(_: &File,_: &Path)->Result<(),ProtectionReason>{Err(ProtectionReason::Unsupported)}
    pub(super) fn discard(_: &File){}
}
