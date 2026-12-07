use std::path::{Path, PathBuf};
use ulvo_adapters::{
    shadow_resolution::{
        resolve_compatibility, Availability, Candidate, ContentIdentity, DecisionClass, Facet,
        LegacyComparison, Opportunity, Placement, Profile, Reason, Representation, ResourceRequest,
        VerificationEvidence,
    },
    GatewayResolver,
};
use ulvo_core::{
    Abi, Architecture, Backend, Ecosystem, MemoryVaultRegistry, Ownership, Platform, Provenance,
    Resource, ResourceKind, UnifiedResourceRecord, VaultRegistry, VerificationStatus,
};

fn resource(eco: Ecosystem, name: &str, manager: &str) -> Resource {
    let mut r = Resource::new(
        ResourceKind::Executable, eco, name, Some("1.2.3".into()), Platform::Windows,
        Architecture::X86_64, Backend::Windows, Abi::Gnu, None, Some(manager.into()),
        Ownership::Managed, VerificationStatus::Verified,
        Some(Provenance {
            source_type: "fixture".into(), canonical_url: None, expected_sha256: None,
            actual_sha256: None, manifest_path: None, notes: None,
        }), vec![],
    );
    r.storage_profile = Some(UnifiedResourceRecord::new(name, manager, true));
    r
}

const BASE: [(Facet, &str); 2] = [
    (Facet::TrustScope, "fixture-owner"),
    (Facet::PackageIdentity, "locked-coordinate"),
];

fn decide(
    expected: &Resource, actual: &Resource, profile: Profile,
    required: &[(Facet, &str)], observed: &[(Facet, &str)],
    content: (Option<ContentIdentity<'_>>, Option<ContentIdentity<'_>>),
) -> (DecisionClass, Vec<Reason>) {
    let request = ResourceRequest {
        query: &expected.name, required: Some(expected), exact_id: None,
        profile, facts: required, content: content.0,
    };
    let result = resolve_compatibility(&request, [Candidate {
        resource: actual, facts: observed, content: content.1,
        availability: Availability::Observed, placement: Placement::NativeImport, in_use: None,
        verification: VerificationEvidence::Current,
    }]);
    let item = result.candidates.into_iter().next().unwrap();
    assert!(!item.physical_sharing_permitted && !item.consumer_authorized);
    (result.class, item.reasons)
}

#[test]
fn identity_dimensions_and_unknown_evidence() {
    let expected = resource(Ecosystem::Rust, "rustc", "rustup");
    let compare = |actual: &Resource| decide(&expected, actual, Profile::Executable, &BASE, &BASE, (None, None));
    assert_eq!(compare(&expected).0, DecisionClass::CompatibleReuseCandidate);
    let mut observed = expected.clone();
    observed.architecture = Architecture::Aarch64;
    assert!(compare(&observed).1.contains(&Reason::Architecture));
    observed.architecture = Architecture::X86_64;
    observed.abi = Abi::Msvc;
    assert_eq!(compare(&observed), (DecisionClass::Incompatible, vec![Reason::Abi]));
    observed.abi = Abi::Gnu;
    observed.version = Some("1.3.0".into());
    assert!(compare(&observed).1.contains(&Reason::Version));
    observed.version = Some(" unknown ".into());
    assert_eq!(compare(&observed), (DecisionClass::UnknownCompatibility, vec![Reason::Version]));
    observed.version = expected.version.clone();
    observed.verification_status = VerificationStatus::Missing;
    assert!(compare(&observed).1.contains(&Reason::Verification));
    observed.verification_status = VerificationStatus::Verified;
    observed.manager = None;
    assert_eq!(compare(&observed).0, DecisionClass::UnknownCompatibility);
}

#[test]
fn content_is_representation_scoped_and_not_ownership() {
    let expected = resource(Ecosystem::Python, "wheel", "uv");
    let different_owner = resource(Ecosystem::Python, "wheel", "pip");
    let a = "a".repeat(64);
    let b = "b".repeat(64);
    let want = ContentIdentity { representation: Representation::Archive, sha256: &a };
    let other = ContentIdentity { representation: Representation::Archive, sha256: &b };
    let tree = ContentIdentity { representation: Representation::TreeManifest, sha256: &a };
    let check = |r, h| decide(&expected, r, Profile::Executable, &BASE, &BASE, (Some(want), Some(h)));
    assert!(check(&different_owner, want).1.contains(&Reason::NativeOwner));
    assert_eq!(check(&expected, other), (DecisionClass::Incompatible, vec![Reason::ContentIdentity]));
    assert_eq!(check(&expected, tree), (DecisionClass::UnknownCompatibility, vec![Reason::ContentIdentity]));
}

#[test]
fn an_explicit_id_needs_current_identity_even_at_the_same_path() {
    let record = resource(Ecosystem::Rust, "rustc", "rustup");
    let digest = "a".repeat(64);
    let content = ContentIdentity { representation: Representation::Executable, sha256: &digest };
    let request = ResourceRequest {
        query: record.resource_id.as_str(), required: Some(&record),
        exact_id: Some(record.resource_id.as_str()), profile: Profile::Executable,
        facts: &BASE, content: Some(content),
    };
    let classify = |verification, observed| resolve_compatibility(&request, [Candidate {
        resource: &record, facts: &BASE, content: observed, availability: Availability::Observed,
        placement: Placement::Unknown, in_use: None, verification,
    }]);
    let missing = classify(VerificationEvidence::Recorded, None);
    assert_eq!(missing.class, DecisionClass::UnknownCompatibility);
    assert!(!missing.evidence_complete);
    assert_eq!(missing.candidates[0].availability, Availability::Observed);
    assert_eq!(missing.candidates[0].opportunity, Opportunity::Unknown);
    assert_eq!(classify(VerificationEvidence::Current, Some(content)).class, DecisionClass::ExactCompatible);
    let replaced = "b".repeat(64);
    let replacement = ContentIdentity { sha256: &replaced, ..content };
    assert_eq!(classify(VerificationEvidence::Current, Some(replacement)).class, DecisionClass::Incompatible);
}

#[test]
fn ecosystem_specific_facts_fail_closed() {
    use Facet::*;
    let cases: &[(Ecosystem, Profile, &[(Facet, &str)])] = &[
        (Ecosystem::Rust, Profile::RustBuild, &[
            (RustHost, "x86_64-pc-windows-gnu"), (RustTarget, "x86_64-pc-windows-gnu"),
            (CompilerConfiguration, "config-1"),
        ]),
        (Ecosystem::Python, Profile::PythonWheel, &[
            (PythonInterpreter, "cpython-3.11"), (WheelTag, "cp311-cp311-win_amd64"), (NativeStoreScope, "uv-a"),
        ]),
        (Ecosystem::Python, Profile::PythonCudaWheel, &[
            (PythonInterpreter, "cpython-3.11"), (WheelTag, "cp311-cp311-win_amd64"),
            (CudaVariant, "cu124"), (NativeStoreScope, "uv-a"),
        ]),
        (Ecosystem::NodeJs, Profile::NodeAddon, &[(NodeModuleAbi, "node-127"), (NativeStoreScope, "npm-a")]),
        (Ecosystem::Cpp, Profile::Msys2Compiler, &[(MsysSubsystem, "ucrt64"), (CompilerConfiguration, "config-1")]),
        (Ecosystem::Java, Profile::JavaRuntime, &[(JavaMajor, "21")]),
        (Ecosystem::DotNet, Profile::DotNetRuntime, &[(DotNetTargetFramework, "net8.0")]),
    ];
    for (eco, profile, specifics) in cases {
        let mut expected = resource(eco.clone(), "fixture", "manager");
        expected.resource_kind = match profile {
            Profile::PythonWheel | Profile::PythonCudaWheel | Profile::NodeAddon => ResourceKind::SharedLibrary,
            Profile::Msys2Compiler => ResourceKind::Compiler,
            Profile::JavaRuntime | Profile::DotNetRuntime => ResourceKind::LanguageRuntime,
            _ => ResourceKind::Executable,
        };
        if *profile == Profile::Msys2Compiler {
            expected.backend = Backend::Msys2;
        }
        let mut required = BASE.to_vec();
        required.extend_from_slice(specifics);
        let run = |observed: &[(Facet, &str)]| {
            decide(&expected, &expected, *profile, &required, observed, (None, None))
        };
        assert_eq!(run(&required).0, DecisionClass::CompatibleReuseCandidate, "{profile:?}");
        assert_eq!(run(&BASE).0, DecisionClass::UnknownCompatibility, "{profile:?}");
        for (index, (facet, _)) in required.iter().enumerate().skip(BASE.len()) {
            let mut mismatch = required.clone();
            mismatch[index].1 = "different";
            assert_eq!(run(&mismatch), (DecisionClass::Incompatible, vec![Reason::DifferentFacet(*facet)]));
        }
    }
}

#[test]
fn profile_domains_names_and_recorded_presence_are_not_optimistic_matches() {
    let mut library = resource(Ecosystem::Python, "extension", "uv");
    library.resource_kind = ResourceKind::SharedLibrary;
    let result = decide(&library, &library, Profile::Executable, &BASE, &BASE, (None, None));
    assert_eq!(result.0, DecisionClass::UnknownCompatibility);
    assert!(result.1.contains(&Reason::WorkloadProfile));

    let rust = resource(Ecosystem::Rust, "java", "rustup");
    let mut facts = BASE.to_vec();
    facts.push((Facet::JavaMajor, "21"));
    assert!(decide(&rust, &rust, Profile::JavaRuntime, &facts, &facts, (None, None))
        .1.contains(&Reason::WorkloadProfile));

    let mut linux = resource(Ecosystem::Generic("fixture".into()), "Tool", "owner");
    linux.platform = Platform::Linux;
    linux.backend = Backend::Wsl;
    let request = ResourceRequest {
        query: "tool", required: None, exact_id: None, profile: Profile::Executable,
        facts: &[], content: None,
    };
    let observe = |resource| Candidate {
        resource, facts: &[], content: None, availability: Availability::Observed,
        placement: Placement::Unknown, in_use: None, verification: VerificationEvidence::Recorded,
    };
    assert_eq!(resolve_compatibility(&request, [observe(&linux)]).class, DecisionClass::NotFound);

    let expected = resource(Ecosystem::NodeJs, "node", "node");
    let mut different = expected.clone();
    different.version = Some("2.0.0".into());
    assert!(decide(&expected, &different, Profile::Executable, &BASE, &BASE, (None, None))
        .1.contains(&Reason::Version));
    let exact_request = ResourceRequest {
        query: expected.resource_id.as_str(), required: Some(&expected),
        exact_id: Some(expected.resource_id.as_str()), profile: Profile::Executable,
        facts: &BASE, content: None,
    };
    let unavailable = Candidate {
        resource: &expected, facts: &BASE, content: None, availability: Availability::Unavailable,
        placement: Placement::Unknown, in_use: None, verification: VerificationEvidence::Current,
    };
    assert_eq!(resolve_compatibility(&exact_request, [unavailable]).class, DecisionClass::Incompatible);
}

#[test]
fn mutable_and_conflicting_resources_are_not_reuse_candidates() {
    let expected = resource(Ecosystem::Python, "torch", "uv");
    let mut actual = expected.clone();
    let request = ResourceRequest {
        query: "torch", required: Some(&expected), exact_id: None,
        profile: Profile::Executable, facts: &BASE, content: None,
    };
    actual.storage_profile.as_mut().unwrap().is_immutable = false;
    let make = |resource| Candidate {
        resource, facts: &BASE, content: None, availability: Availability::Observed,
        placement: Placement::IndependentAllocations, in_use: None,
        verification: VerificationEvidence::Current,
    };
    let result = resolve_compatibility(&request, [make(&actual)]);
    assert_eq!(result.class, DecisionClass::Incompatible);
    assert_eq!(result.candidates[0].opportunity, Opportunity::MutableIsolationRequired);
    assert_eq!(result.candidates[0].currently_in_use, None);
    let mut other = expected.clone();
    other.resource_id.0.push_str("-different-locator");
    let ambiguous = resolve_compatibility(&request, [make(&expected), make(&other)]);
    assert_eq!(ambiguous.class, DecisionClass::Ambiguous);
    let mut conflicted = other.clone();
    conflicted.verification_status = VerificationStatus::Conflicted;
    let conflict = resolve_compatibility(&request, [make(&conflicted)]);
    assert_eq!(conflict.class, DecisionClass::Incompatible);
}

#[test]
fn bounded_report_does_not_hide_ambiguity() {
    let expected = resource(Ecosystem::Rust, "cargo", "rustup");
    let records: Vec<_> = (0..32).map(|i| {
        let mut r = expected.clone();
        r.resource_id.0.push_str(&format!("-{i}"));
        r
    }).collect();
    let request = ResourceRequest {
        query: "cargo", required: Some(&expected), exact_id: None,
        profile: Profile::Executable, facts: &BASE, content: None,
    };
    let result = resolve_compatibility(&request, records.iter().map(|r| Candidate {
        resource: r, facts: &BASE, content: None, availability: Availability::Observed,
        placement: Placement::Unknown, in_use: None,
        verification: VerificationEvidence::Current,
    }));
    assert_eq!(result.class, DecisionClass::Ambiguous);
    assert_eq!(result.candidate_count, 32);
    assert_eq!(result.omitted_candidates, 20);
}

fn gateway_fixture() -> (MemoryVaultRegistry, String, PathBuf) {
    let mut r = resource(Ecosystem::Rust, "rustc", "rustup");
    let exe = std::env::current_exe().unwrap();
    r.installation_path = Some(ulvo_core::strip_unc_prefix(&exe).to_string_lossy().into_owned());
    r.provenance.as_mut().unwrap().notes = Some("fixture-secret-should-not-appear".into());
    let id = r.resource_id.0.clone();
    let mut registry = MemoryVaultRegistry::new();
    registry.register(r).unwrap();
    (registry, id, exe)
}

#[test]
fn shadow_observes_without_modifying_command_or_exporting_inputs() {
    let (registry, id, exe) = gateway_fixture();
    let resolver = GatewayResolver::with_system_path(&registry, String::new());
    let args = ["fixture-private-argument".to_string()];
    let legacy = resolver.build_command(&id, &args).unwrap();
    let (command, observation) = resolver.build_command_with_shadow(&id, &args);
    let command = command.unwrap();
    assert_eq!(legacy.get_program(), command.get_program());
    assert_eq!(legacy.get_args().collect::<Vec<_>>(), command.get_args().collect::<Vec<_>>());
    assert_eq!(legacy.get_envs().collect::<Vec<_>>(), command.get_envs().collect::<Vec<_>>());
    assert_eq!(observation.decision.class, DecisionClass::UnknownCompatibility);
    assert_eq!(observation.comparison, LegacyComparison::Inconclusive);
    let candidate = &observation.decision.candidates[0];
    assert_eq!(candidate.availability, Availability::Observed);
    assert!(candidate.reasons.contains(&Reason::Verification));
    assert_eq!(candidate.opportunity, Opportunity::Unknown);
    let json = serde_json::to_string(&observation).unwrap();
    assert!(!json.contains(&id));
    assert!(!json.contains("fixture-private-argument") && !json.contains("fixture-secret"));
    assert!(!json.contains(Path::new(&exe).file_name().unwrap().to_str().unwrap()));
    let (ok, incomplete) = resolver.build_command_with_shadow("rustc", &args);
    assert!(ok.is_ok());
    assert_eq!(incomplete.decision.class, DecisionClass::UnknownCompatibility);
    let (failure, absent) = resolver.build_command_with_shadow("nonexistent-shadow-tool", &args);
    assert_eq!(failure.unwrap_err(), resolver.build_command("nonexistent-shadow-tool", &args).unwrap_err());
    assert_eq!(absent.decision.class, DecisionClass::NotFound);
}

#[test]
fn immutable_fixture_bytes_and_allocation_are_observed_before_matching() {
    use std::{fs, time::{SystemTime, UNIX_EPOCH}};
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("ulvo_shadow_bytes_{}_{nonce}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let first = root.join("canonical.bin");
    let second = root.join("independent.bin");
    let data = fs::read(std::env::current_exe().unwrap()).unwrap();
    fs::write(&first, &data).unwrap();
    fs::write(&second, &data).unwrap();
    let expected_hash = ulvo_adapters::sha256_hex(&fs::read(&first).unwrap());
    let observed_hash = ulvo_adapters::sha256_hex(&fs::read(&second).unwrap());
    let (first_id, _) = ulvo_adapters::query_file_identity_and_size(&first).unwrap();
    let (second_id, _) = ulvo_adapters::query_file_identity_and_size(&second).unwrap();
    assert_eq!(first_id.volume_serial_number, second_id.volume_serial_number);
    assert_ne!(first_id.file_index, second_id.file_index);
    let mut expected = resource(Ecosystem::Generic("fixture".into()), "immutable-payload", "ulvo");
    expected.installation_path = Some(first.to_string_lossy().into_owned());
    let mut observed = expected.clone();
    observed.installation_path = Some(second.to_string_lossy().into_owned());
    observed.resource_id.0.push_str("-independent");
    let wanted = ContentIdentity { representation: Representation::Executable, sha256: &expected_hash };
    let request = ResourceRequest {
        query: "immutable-payload", required: Some(&expected), exact_id: None,
        profile: Profile::Executable, facts: &BASE, content: Some(wanted),
    };
    let make = |content| Candidate {
        resource: &observed, facts: &BASE, content: Some(content),
        availability: Availability::Observed, placement: Placement::IndependentAllocations,
        in_use: None, verification: VerificationEvidence::Current,
    };
    let result = resolve_compatibility(&request, [make(ContentIdentity {
        representation: Representation::Executable, sha256: &observed_hash,
    })]);
    assert_eq!(result.class, DecisionClass::CompatibleReuseCandidate);
    assert!(result.evidence_complete);
    assert_eq!(result.candidates[0].opportunity, Opportunity::CompatibleButIndependentlyAllocated);
    assert!(!result.candidates[0].physical_sharing_permitted);
    println!("immutable_fixture_decision={}", serde_json::to_string(&result).unwrap());

    let mut changed_data = data;
    *changed_data.last_mut().unwrap() ^= 1;
    fs::write(&second, changed_data).unwrap();
    let changed = ulvo_adapters::sha256_hex(&fs::read(&second).unwrap());
    let changed_decision = resolve_compatibility(&request, [make(ContentIdentity {
        representation: Representation::Executable, sha256: &changed,
    })]);
    assert_eq!(changed_decision.class, DecisionClass::Incompatible);
    // Remove only the exact test-created paths. Never follow an unknown tree.
    fs::remove_file(first).unwrap();
    fs::remove_file(second).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
#[ignore = "run explicitly for paired shadow overhead measurements"]
fn paired_gateway_overhead() {
    use std::{hint::black_box, time::Instant};
    let (registry, id, _) = gateway_fixture();
    let resolver = GatewayResolver::with_system_path(&registry, String::new());
    let args = ["--version".to_string()];
    for _ in 0..32 {
        let _ = black_box(resolver.build_command_with_shadow(&id, &args).0.unwrap());
    }
    let trial = |shadow| {
        let start = Instant::now();
        for _ in 0..128 {
            let cmd = if shadow {
                resolver.build_command_with_shadow(&id, &args).0
            } else {
                resolver.build_command(&id, &args)
            };
            let _ = black_box(cmd.unwrap());
        }
        start.elapsed().as_nanos()
    };
    for i in 0..9 {
        let (legacy, shadow) = if i % 2 == 0 {
            (trial(false), trial(true))
        } else {
            let shadow = trial(true);
            (trial(false), shadow)
        };
        println!("trial={},iterations=128,legacy_ns={legacy},shadow_ns={shadow}", i + 1);
    }
}
