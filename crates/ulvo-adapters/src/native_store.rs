use std::{collections::BTreeMap, path::{Path, PathBuf}, time::{Duration, Instant}};
use serde::{Deserialize, Serialize};
use ulvo_core::{Abi, Ecosystem, Resource, ResourceKind, VerificationStatus};
use crate::{binary_architecture, bounded_read, reject_links, run_bounded_in_directory, sha256_hex};
use crate::shadow_resolution::{
    resolve_compatibility, Availability, Candidate, Facet, Placement, Profile,
    ResolutionDecision, ResourceRequest, VerificationEvidence,
};

const PROBE_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NativeManager { Uv, Cargo }

/// Diagnostic projection contains no path, configuration value, URL or argument.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NativeSummary {
    pub manager: NativeManager,
    pub configuration_observed: bool,
    pub runtime_observed: bool,
    pub complete_build_inputs: bool,
    pub duration_micros: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PythonIdentity {
    pub implementation: String,
    pub version: String,
    pub python_tag: String,
    pub abi: String,
    pub platform: String,
    pub executable: PathBuf,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UvSnapshot {
    pub executable: PathBuf,
    pub version: String,
    pub effective_cache: PathBuf,
    pub python: Option<PythonIdentity>,
    pub duration_micros: u64,
}

fn tool(path: &Path, name: &str) -> Result<PathBuf, String> {
    reject_links(path)?;
    let path = path.canonicalize().map_err(|_| "native executable unavailable")?;
    if path.file_stem().and_then(|s| s.to_str()) != Some(name)
        || binary_architecture(&path)? != std::env::consts::ARCH
    {
        return Err("native executable identity or host architecture unavailable".into());
    }
    Ok(ulvo_core::strip_unc_prefix(&path))
}

fn pairs(env: &BTreeMap<String, String>) -> Vec<(&str, &str)> {
    env.iter().map(|(k,v)| (k.as_str(), v.as_str())).collect()
}

fn probe(path: &Path, args: &[String], env: &BTreeMap<String,String>, cwd: &Path) -> Result<String,String> {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    run_bounded_in_directory(path, &args, &pairs(env), Some(cwd), PROBE_TIMEOUT)
}

fn one_line(text: String) -> Result<String,String> {
    let mut lines = text.lines().filter(|s| !s.trim().is_empty());
    let line = lines.next().ok_or("empty native observation")?;
    if lines.next().is_some() { return Err("ambiguous native observation".into()); }
    Ok(line.trim().to_string())
}

/// Uses uv's cache-dir command to apply native configuration precedence. Only
/// routing options are forwarded; install/run arguments are never executed.
pub fn discover_uv(
    uv: &Path, python: Option<&Path>, cwd: &Path, arguments: &[String],
    process_env: &BTreeMap<String,String>,
) -> Result<UvSnapshot,String> {
    let started = Instant::now();
    let executable = tool(uv,"uv")?;
    if arguments.iter().take_while(|a|a.as_str()!="--").any(|a|a=="pip")
        && env_value(process_env,"UV_PROJECT").is_some()
    {
        return Err("uv pip project environment context is unqualified".into());
    }
    let mut env = process_env.clone();
    env.insert("UV_OFFLINE".into(),"true".into());
    env.insert("UV_PYTHON_DOWNLOADS".into(),"never".into());
    let version = one_line(probe(&executable, &["--version".into()], &env, cwd)?)?;
    let mut args = vec!["cache".into(),"dir".into(),"--offline".into(),"--no-progress".into()];
    let mut index = 0;
    while index < arguments.len() {
        let argument = &arguments[index];
        if argument == "--" { break; }
        let (flag, inline) = argument.split_once('=').map_or((argument.as_str(),None),|(a,b)|(a,Some(b)));
        match flag {
            "--no-cache" | "-n" => return Err("temporary uv cache has no stable ownership root".into()),
            "--no-config" => args.push(flag.into()),
            "--cache-dir" | "--config-file" | "--directory" | "--project" => {
                // uv pip ignores --project; a cache-dir subcommand may have a
                // different configuration discovery context. Do not substitute
                // one context for the other without native proof.
                if flag=="--project" && arguments.iter().take_while(|a|a.as_str()!="--").any(|a|a=="pip") {
                    return Err("uv pip project configuration context is unqualified".into());
                }
                let value = if let Some(value) = inline { value } else {
                    index += 1;
                    arguments.get(index).ok_or("missing uv routing argument")?
                };
                args.extend([flag.into(),value.into()]);
            }
            _ => (),
        }
        index += 1;
    }
    if env_value(process_env,"UV_NO_CACHE").is_some_and(|v| v != "0" && v != "false") {
        return Err("temporary uv cache requested by environment".into());
    }
    let cache = PathBuf::from(one_line(probe(&executable,&args,&env,cwd)?)?);
    if !cache.is_absolute() { return Err("uv returned a relative cache root".into()); }
    reject_links(&cache)?;
    let python = python.map(|p| python_identity(p,cwd)).transpose()?;
    Ok(UvSnapshot {executable,version,effective_cache:cache,python,
        duration_micros:started.elapsed().as_micros() as u64})
}

pub fn python_identity(python: &Path, cwd: &Path) -> Result<PythonIdentity,String> {
    reject_links(python)?;
    binary_architecture(python)?;
    // -I ignores Python environment overrides, -S skips site hooks and -B
    // suppresses bytecode writes even inside the shared interpreter installation.
    let script = "import sys,sysconfig,json;v=sys.version_info;print(json.dumps(dict(implementation=sys.implementation.name,version='.'.join(map(str,v[:3])),python_tag=('cp' if sys.implementation.name=='cpython' else sys.implementation.name)+str(v.major)+str(v.minor),abi=('cp'+str(v.major)+str(v.minor)+('t' if sysconfig.get_config_var('Py_GIL_DISABLED') else '')+('d' if hasattr(sys,'gettotalrefcount') else '')),platform=sysconfig.get_platform().replace('-','_').replace('.','_'),executable=sys.executable)))";
    let output = run_bounded_in_directory(python,&["-I","-S","-B","-c",script],&[],Some(cwd),PROBE_TIMEOUT)?;
    let result: PythonIdentity = serde_json::from_str(output.trim()).map_err(|_| "invalid interpreter observation")?;
    if result.implementation != "cpython" { return Err("unqualified Python implementation".into()); }
    Ok(result)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WheelEvidence {
    pub name: String,
    pub version: String,
    pub tags: Vec<String>,
    pub editable: bool,
    pub installer: Option<String>,
    pub metadata_sha256: String,
    pub local_source_sha256: Option<String>,
}

pub fn read_wheel_metadata(dist_info: &Path) -> Result<WheelEvidence,String> {
    reject_links(dist_info)?;
    let metadata = bounded_read(&dist_info.join("METADATA"))?;
    let wheel = bounded_read(&dist_info.join("WHEEL"))?;
    let field = |name: &str| metadata.lines().find_map(|line| line.strip_prefix(name).map(str::trim)).map(str::to_owned);
    let tags: Vec<_> = wheel.lines().filter_map(|line| line.strip_prefix("Tag: ").map(str::to_owned)).take(65).collect();
    if tags.is_empty() || tags.len()>64 { return Err("wheel tag evidence unavailable".into()); }
    let direct_url = dist_info.join("direct_url.json");
    let mut editable = false;
    let mut local_source_sha256 = None;
    if direct_url.exists() {
        let value: serde_json::Value = serde_json::from_str(&bounded_read(&direct_url)?).map_err(|_| "invalid direct-url metadata")?;
        editable = value.pointer("/dir_info/editable").and_then(|v|v.as_bool()).unwrap_or(false)
            || value.get("dir_info").is_some();
        local_source_sha256 = value.pointer("/archive_info/hashes/sha256").and_then(|v|v.as_str())
            .filter(|s|s.len()==64 && s.bytes().all(|b|b.is_ascii_hexdigit())).map(str::to_owned);
    }
    let installer = dist_info.join("INSTALLER");
    let installer = if installer.is_file() {Some(bounded_read(&installer)?.trim().to_owned())} else {None};
    Ok(WheelEvidence {
        name:field("Name:").ok_or("package name unavailable")?,
        version:field("Version:").ok_or("package version unavailable")?,tags,editable,installer,
        metadata_sha256:sha256_hex(format!("{metadata}\n{wheel}").as_bytes()),local_source_sha256,
    })
}

/// Some(false) is a proven mismatch; None is an unsupported tag or ABI.
pub fn wheel_compatible(tag: &str, python: &PythonIdentity) -> Option<bool> {
    let parts:Vec<_>=tag.split('-').collect();
    if parts.len()!=3 { return None; }
    let py=parts[0].split('.').any(|t|t==python.python_tag || t=="py3");
    let abi=parts[1] == "none" || parts[1] == python.abi;
    // Stable ABI and foreign platform tags require a richer supported-tag set.
    if parts[1]=="abi3" || python.implementation!="cpython" { return None; }
    let platform=parts[2].split('.').any(|t|t=="any" || t==python.platform);
    Some(py && abi && platform)
}

fn wheel_record(resource: &Resource, wheel: &WheelEvidence) -> Resource {
    let mut resource=resource.clone();
    resource.ecosystem=Ecosystem::Python;
    resource.resource_kind=ResourceKind::SharedLibrary;
    resource.name=wheel.name.clone(); resource.version=Some(wheel.version.clone());
    resource.manager=wheel.installer.clone();
    resource.storage_profile=Some(ulvo_core::UnifiedResourceRecord::new(
        &wheel.name, wheel.installer.as_deref().unwrap_or("unknown"), !wheel.editable,
    ));
    resource
}

/// Interprets bounded native wheel metadata, then feeds the original canonical
/// matcher. Source archive trust must be supplied independently of metadata.
pub fn resolve_uv_wheel(
    requested: &Resource, candidate: &Resource, expected: &WheelEvidence, observed: &WheelEvidence,
    python: &PythonIdentity, trust_scope: Option<&str>,
) -> ResolutionDecision {
    let wanted=wheel_record(requested,expected);
    let mut have=wheel_record(candidate,observed);
    let expected_tag=expected.tags.iter().find(|t|wheel_compatible(t,python)==Some(true));
    let observed_tag=observed.tags.iter().find(|t|wheel_compatible(t,python)==Some(true));
    let expected_variant=expected.version.split_once('+').map(|(_,v)|v);
    let observed_variant=observed.version.split_once('+').map(|(_,v)|v);
    let gpu=expected.name.eq_ignore_ascii_case("torch") || expected_variant.is_some_and(|v|v.starts_with("cu"));
    let profile=if gpu {Profile::PythonCudaWheel}else{Profile::PythonWheel};
    let trust=trust_scope.unwrap_or("unknown");
    let store=trust_scope.unwrap_or("unknown");
    let coordinate=format!("{}=={}",expected.name,expected.version);
    let other_coordinate=format!("{}=={}",observed.name,observed.version);
    let wanted_facts=[
        (Facet::TrustScope,trust),(Facet::PackageIdentity,coordinate.as_str()),
        (Facet::PythonInterpreter,python.python_tag.as_str()),
        (Facet::WheelTag,expected_tag.map(String::as_str).unwrap_or("unknown")),
        (Facet::NativeStoreScope,store),
        (Facet::CudaVariant,if gpu {expected_variant.unwrap_or("unknown")}else{"cpu"}),
    ];
    let have_facts=[
        (Facet::TrustScope,trust),(Facet::PackageIdentity,other_coordinate.as_str()),
        (Facet::PythonInterpreter,python.python_tag.as_str()),
        (Facet::WheelTag,if observed_tag.is_some() {expected_tag.map(String::as_str).unwrap_or("unknown")}
            else if observed.tags.iter().all(|t|wheel_compatible(t,python)==Some(false)) {"incompatible"}else{"unknown"}),
        (Facet::NativeStoreScope,store),
        (Facet::CudaVariant,if gpu {observed_variant.unwrap_or("unknown")}else{"cpu"}),
    ];
    // Installed METADATA is evidence, not byte integrity or source authority.
    // A local wheel digest in direct_url is not itself a verified file hash.
    have.verification_status=VerificationStatus::Discovered;
    let request=ResourceRequest {query:&wanted.name,required:Some(&wanted),exact_id:None,
        profile,facts:&wanted_facts,content:None};
    resolve_compatibility(&request,[Candidate {
        resource:&have,facts:&have_facts,content:None,availability:Availability::Observed,
        verification:VerificationEvidence::Recorded,placement:Placement::Unknown,in_use:None,
    }])
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CargoSnapshot {
    pub cargo: PathBuf,
    pub cargo_version: String,
    pub rustc: PathBuf,
    pub rustc_version: String,
    pub host: String,
    pub requested_target: String,
    pub cargo_home: PathBuf,
    pub rustup_home: PathBuf,
    pub configured_toolchain: Option<String>,
    pub registry: PathBuf,
    pub git_cache: PathBuf,
    /// None means workspace layout has not been evaluated by Cargo. Do not
    /// guess cwd/target for a member of an enclosing workspace.
    pub target_directory: Option<PathBuf>,
    pub profile: String,
    pub features: Vec<String>,
    pub linker: Option<String>,
    pub configuration_sha256: String,
    pub unsupported_configuration: bool,
    pub duration_micros: u64,
}

fn env_value(env:&BTreeMap<String,String>,name:&str)->Option<String> {
    env.iter().rev().find(|(key,_)| if cfg!(windows){key.eq_ignore_ascii_case(name)}else{key.as_str()==name})
        .map(|(_,value)|value.clone()).or_else(||std::env::var(name).ok()).filter(|v|!v.is_empty())
}

fn absolute(value:&str,cwd:&Path)->PathBuf {
    let path=PathBuf::from(value);
    if path.is_absolute() {path}else{cwd.join(path)}
}

fn setting(config:&toml::Value,table:&str,key:&str)->Option<String> {
    config.get(table)?.get(key)?.as_str().map(str::to_owned)
}

pub fn discover_cargo(
    cargo:&Path,rustc:&Path,cwd:&Path,arguments:&[String],env:&BTreeMap<String,String>,
)->Result<CargoSnapshot,String> {
    let started=Instant::now();
    let mut ancestors:Vec<_>=cwd.ancestors().take(65).collect();
    if ancestors.len()>64 {return Err("Cargo configuration ancestry exceeds supported bound".into());}
    let cargo=tool(cargo,"cargo")?;let rustc=tool(rustc,"rustc")?;
    let cargo_version=one_line(probe(&cargo,&["-V".into()],env,cwd)?)?;
    let verbose=probe(&rustc,&["-vV".into()],env,cwd)?;
    let rustc_version=verbose.lines().find_map(|l|l.strip_prefix("release: ")).ok_or("missing rustc release")?.to_string();
    let host=verbose.lines().find_map(|l|l.strip_prefix("host: ")).ok_or("missing rustc host")?.to_string();
    let home=env_value(env,"USERPROFILE").or_else(||env_value(env,"HOME")).ok_or("home unavailable")?;
    let cargo_home=absolute(&env_value(env,"CARGO_HOME").unwrap_or(format!("{home}/.cargo")),cwd);
    let rustup_home=absolute(&env_value(env,"RUSTUP_HOME").unwrap_or(format!("{home}/.rustup")),cwd);
    let old=cargo_home.join("config");
    let mut files=vec![if old.is_file(){old}else{cargo_home.join("config.toml")}];
    ancestors.reverse();
    for parent in ancestors {
        let old=parent.join(".cargo/config");let modern=parent.join(".cargo/config.toml");
        files.push(if old.is_file() {old}else{modern});
    }
    let mut target=None;let mut target_dir=None;let mut linker=None;
    let mut linkers=BTreeMap::new();
    let mut fingerprint=verbose;
    let mut unsupported=false;
    for file in files {
        if !file.is_file(){continue;}
        let text=bounded_read(&file)?;
        fingerprint.push_str(&sha256_hex(text.as_bytes()));
        let config:toml::Value=toml::from_str(&text).map_err(|_|"invalid Cargo configuration")?;
        if config.get("include").is_some() || config.get("source").is_some()
            || config.get("registries").is_some() || config.get("env").is_some()
            || config.get("alias").is_some() {unsupported=true;}
        if config.get("build").and_then(|v|v.get("target")).is_some_and(|v|!v.is_str()) {unsupported=true;}
        if let Some(value)=setting(&config,"build","target"){target=Some(value);}
        if let Some(value)=setting(&config,"build","target-dir"){
            target_dir=Some(absolute(&value,file.parent().and_then(Path::parent).unwrap_or(cwd)));
        }
        if let Some(value)=setting(&config,"build","rustc"){
            if absolute(&value,cwd)!=rustc {unsupported=true;}
        }
        if let Some(table)=config.get("target") {
            // Selection below knows exact triples; cfg(...) table merging is unsupported.
            if table.as_table().is_some_and(|t|t.keys().any(|k|k.starts_with("cfg("))){unsupported=true;}
            if let Some(table)=table.as_table() {
                for (triple,options) in table {
                    if let Some(value)=options.get("linker").and_then(|v|v.as_str()) {
                        linkers.insert(triple.clone(),value.to_string());
                    }
                }
            }
        }
        fingerprint.push_str(&text);
    }
    let mut profile="dev".to_string();let mut features=Vec::new();let mut index=0;
    while index<arguments.len() {
        let arg=&arguments[index];if arg=="--"{
            // cargo rustc arguments affect compilation even though they follow
            // Cargo's option terminator. Record their exact vector, never run it.
            fingerprint.push_str(&serde_json::to_string(&arguments[index+1..]).unwrap());
            break;
        }
        if arg.starts_with('+') {unsupported=true;}
        if let Some(value)=arg.strip_prefix("-F").filter(|v|!v.is_empty()) {
            features.extend(value.split([',',' ']).filter(|s|!s.is_empty()).map(str::to_owned));index+=1;continue;
        }
        let (flag,inline)=arg.split_once('=').map_or((arg.as_str(),None),|(k,v)|(k,Some(v)));
        match flag {
            "--release" | "-r"=>profile="release".into(),
            "--all-features"=>features.push("*".into()),
            "--no-default-features"=>features.push("!default".into()),
            "--config"=>unsupported=true,
            "--target"|"--target-dir"|"--profile"|"--features"|"-F"|"--manifest-path"=> {
                let value=if let Some(v)=inline{v}else{index+=1;arguments.get(index).ok_or("missing Cargo argument")?};
                match flag {
                    "--target"=>target=Some(value.to_string()),
                    "--target-dir"=>target_dir=Some(absolute(value,cwd)),
                    "--profile"=>profile=value.to_string(),
                    "--features"|"-F"=>features.extend(value.split([',',' ']).filter(|s|!s.is_empty()).map(str::to_owned)),
                    "--manifest-path"=>unsupported=true,
                    _=>(),
                }
            }
            _=>(),
        }
        index+=1;
    }
    // CLI values must win over environment. Re-read CLI presence separately.
    let cli_has=|name:&str|arguments.iter().take_while(|a|a.as_str()!="--").any(|a|a==name || a.starts_with(&format!("{name}=")));
    if !cli_has("--target"){
        if let Some(v)=env_value(env,"CARGO_BUILD_TARGET"){target=Some(v);}
    }
    if !cli_has("--target-dir"){
        if let Some(v)=env_value(env,"CARGO_TARGET_DIR"){target_dir=Some(absolute(&v,cwd));}
    }
    let requested_target=target.unwrap_or(host.clone());
    if requested_target.ends_with(".json") || requested_target.contains(['/', '\\']) {unsupported=true;}
    if let Some(value)=linkers.remove(&requested_target){linker=Some(value);}
    let linker_key=format!("CARGO_TARGET_{}_LINKER",requested_target.to_ascii_uppercase().replace('-',"_"));
    if let Some(v)=env_value(env,&linker_key){linker=Some(v);}
    if env_value(env,"RUSTC").is_some_and(|v|absolute(&v,cwd)!=rustc)
        || env_value(env,"RUSTC_WRAPPER").is_some() || env_value(env,"RUSTC_WORKSPACE_WRAPPER").is_some()
    {unsupported=true;}
    // This is a configuration fingerprint, not a complete Cargo artifact key:
    // manifests, lockfiles, build scripts, environment and source inputs remain
    // unknown until Cargo itself evaluates the build.
    for key in ["RUSTFLAGS","CARGO_ENCODED_RUSTFLAGS","CARGO_BUILD_RUSTFLAGS","RUSTC","RUSTUP_TOOLCHAIN"] {
        fingerprint.push_str(key);fingerprint.push_str(&env_value(env,key).unwrap_or_default());
    }
    let mut compiler_env:BTreeMap<String,String>=std::env::vars().chain(env.iter().map(|(k,v)|(k.clone(),v.clone())))
        .filter(|(key,_)|key.to_ascii_uppercase().starts_with("CARGO_TARGET_") || key.to_ascii_uppercase().starts_with("CARGO_PROFILE_"))
        .map(|(key,value)|(if cfg!(windows){key.to_ascii_uppercase()}else{key},value)).collect();
    for key in ["CC","CXX","AR","CFLAGS","CXXFLAGS","LDFLAGS"] {
        if let Some(value)=env_value(env,key){compiler_env.insert(key.into(),value);}
    }
    fingerprint.push_str(&serde_json::to_string(&compiler_env).unwrap());
    features.sort();features.dedup();
    fingerprint.push_str(&format!("{requested_target}|{profile}|{features:?}|{linker:?}"));
    Ok(CargoSnapshot {cargo,cargo_version,rustc,rustc_version,host,requested_target,
        registry:cargo_home.join("registry"),git_cache:cargo_home.join("git"),
        cargo_home,rustup_home,configured_toolchain:env_value(env,"RUSTUP_TOOLCHAIN"),
        target_directory:target_dir,profile,features,linker,
        configuration_sha256:sha256_hex(fingerprint.as_bytes()),unsupported_configuration:unsupported,
        duration_micros:started.elapsed().as_micros() as u64})
}

/// Gateway opt-in projection. The discovery results are passed through the
/// existing matcher; neither this result nor a version probe grants reuse.
pub(crate) fn observe_gateway(
    resource:&Resource, executable:&Path, vault:&Path, arguments:&[String],
    env:&BTreeMap<String,String>, cwd:&Path,
)->Option<(NativeSummary,ResolutionDecision)> {
    if resource.ownership!=ulvo_core::Ownership::Managed
        || resource.verification_status!=VerificationStatus::Verified
        || reject_links(vault).is_err() || reject_links(executable).is_err()
    {return None;}
    let root=vault.canonicalize().ok()?;
    let executable=executable.canonicalize().ok()?;
    if !executable.starts_with(root){return None;}
    let stem=executable.file_stem()?.to_str()?;
    if resource.ecosystem==Ecosystem::Rust && (stem=="cargo" || stem=="rustc") {
        let bin=executable.parent()?;
        let cargo=bin.join(if cfg!(windows){"cargo.exe"}else{"cargo"});
        let rustc=bin.join(if cfg!(windows){"rustc.exe"}else{"rustc"});
        let snapshot=discover_cargo(&cargo,&rustc,cwd,arguments,env).ok()?;
        let decision=resolve_cargo_build(resource,resource,&snapshot,&snapshot,None,None);
        Some((NativeSummary {manager:NativeManager::Cargo,configuration_observed:true,
            runtime_observed:true,complete_build_inputs:false,duration_micros:snapshot.duration_micros},decision))
    } else if resource.ecosystem==Ecosystem::Python && stem=="uv" {
        let snapshot=discover_uv(&executable,None,cwd,arguments,env).ok()?;
        let mut store=resource.clone();store.resource_kind=ResourceKind::PackageStore;
        store.version=Some(snapshot.version.clone());store.manager=Some("uv".into());
        store.verification_status=VerificationStatus::Discovered;
        let scope=snapshot.effective_cache.to_string_lossy();
        let facts=[(Facet::NativeStoreScope,scope.as_ref())];
        let request=ResourceRequest {query:&store.name,required:Some(&store),exact_id:None,
            profile:Profile::NativeStore,facts:&facts,content:None};
        let decision=resolve_compatibility(&request,[Candidate {resource:&store,facts:&facts,content:None,
            availability:Availability::Observed,verification:VerificationEvidence::Recorded,
            placement:Placement::Unknown,in_use:None}]);
        Some((NativeSummary {manager:NativeManager::Uv,configuration_observed:true,
            runtime_observed:false,complete_build_inputs:false,duration_micros:snapshot.duration_micros},decision))
    }else{None}
}

pub fn resolve_cargo_build(
    requested:&Resource,candidate:&Resource,expected:&CargoSnapshot,observed:&CargoSnapshot,
    expected_inputs:Option<&str>,observed_inputs:Option<&str>,
)->ResolutionDecision {
    let target_abi=|target:&str| if target.ends_with("-gnu"){Abi::Gnu}else if target.ends_with("-msvc"){Abi::Msvc}else{Abi::Unknown("native".into())};
    let mut wanted=requested.clone();let mut have=candidate.clone();
    for (r,s) in [(&mut wanted,expected),(&mut have,observed)] {
        r.ecosystem=Ecosystem::Rust;r.resource_kind=ResourceKind::Compiler;r.name="rustc".into();
        r.version=Some(s.rustc_version.clone());r.abi=target_abi(&s.requested_target);
        r.manager=Some("cargo".into());
    }
    let scope=|s:&CargoSnapshot|s.cargo_home.to_string_lossy().into_owned();
    let a_scope=scope(expected);let b_scope=scope(observed);
    let config=|s:&CargoSnapshot|if s.unsupported_configuration || s.linker.is_none(){"unknown".to_string()}else{
        sha256_hex(serde_json::to_string(&(&s.configuration_sha256,&s.profile,&s.features,&s.linker,&s.rustc_version)).unwrap().as_bytes())
    };
    let a_config=config(expected);let b_config=config(observed);
    let a=[(Facet::TrustScope,a_scope.as_str()),(Facet::PackageIdentity,expected_inputs.unwrap_or("unknown")),
        (Facet::RustHost,expected.host.as_str()),(Facet::RustTarget,expected.requested_target.as_str()),
        (Facet::CompilerConfiguration,a_config.as_str())];
    let b=[(Facet::TrustScope,b_scope.as_str()),(Facet::PackageIdentity,observed_inputs.unwrap_or("unknown")),
        (Facet::RustHost,observed.host.as_str()),(Facet::RustTarget,observed.requested_target.as_str()),
        (Facet::CompilerConfiguration,b_config.as_str())];
    let request=ResourceRequest {query:"rustc",required:Some(&wanted),exact_id:None,
        profile:Profile::RustBuild,facts:&a,content:None};
    // A successful version probe is runtime evidence. It cannot authenticate an
    // immutable compiled output or its build inputs.
    have.verification_status=VerificationStatus::Discovered;
    resolve_compatibility(&request,[Candidate {resource:&have,facts:&b,content:None,
        availability:Availability::Observed,verification:VerificationEvidence::Recorded,
        placement:Placement::Unknown,in_use:None}])
}
