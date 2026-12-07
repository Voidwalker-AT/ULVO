use serde::{Deserialize, Serialize};
use ulvo_core::{Abi, Architecture, Ecosystem, Ownership, Platform, Resource, ResourceKind, VerificationStatus};

const REPORT_LIMIT: usize = 12;

/// Workload-specific requirements come from the caller, never an executable's
/// filename or an unstructured discovery note.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    Executable,
    RustBuild,
    PythonInterpreter,
    PythonWheel,
    PythonCudaWheel,
    NodeAddon,
    NativeStore,
    Msys2Compiler,
    JavaRuntime,
    DotNetRuntime,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Facet {
    PackageIdentity,
    RustHost,
    RustTarget,
    CompilerConfiguration,
    PythonInterpreter,
    WheelTag,
    CudaVariant,
    NodeModuleAbi,
    NativeStoreScope,
    MsysSubsystem,
    JavaMajor,
    DotNetTargetFramework,
    TrustScope,
}

impl Profile {
    fn applies_to(self, resource: &Resource) -> bool {
        use Ecosystem::*;
        use ResourceKind::*;
        match self {
            Self::Executable => matches!(resource.resource_kind,
                Executable | Compiler | LanguageRuntime | PackageManager),
            Self::RustBuild => resource.ecosystem == Rust && matches!(resource.resource_kind,
                Compiler | Executable | Toolchain),
            Self::PythonInterpreter => resource.ecosystem == Python
                && matches!(resource.resource_kind, LanguageRuntime | Executable),
            Self::PythonWheel | Self::PythonCudaWheel => resource.ecosystem == Python
                && resource.resource_kind == SharedLibrary,
            Self::NodeAddon => resource.ecosystem == NodeJs && resource.resource_kind == SharedLibrary,
            Self::NativeStore => resource.resource_kind == PackageStore,
            Self::Msys2Compiler => resource.ecosystem == Cpp
                && resource.backend == ulvo_core::Backend::Msys2 && resource.resource_kind == Compiler,
            Self::JavaRuntime => resource.ecosystem == Java
                && matches!(resource.resource_kind, LanguageRuntime | Sdk),
            Self::DotNetRuntime => resource.ecosystem == DotNet
                && matches!(resource.resource_kind, LanguageRuntime | Sdk),
        }
    }

    fn required(self) -> &'static [Facet] {
        use Facet::*;
        match self {
            Self::Executable => &[],
            Self::RustBuild => &[RustHost, RustTarget, CompilerConfiguration],
            Self::PythonInterpreter => &[PythonInterpreter],
            Self::PythonWheel => &[PythonInterpreter, WheelTag, NativeStoreScope],
            Self::PythonCudaWheel => &[PythonInterpreter, WheelTag, CudaVariant, NativeStoreScope],
            Self::NodeAddon => &[NodeModuleAbi, NativeStoreScope],
            Self::NativeStore => &[NativeStoreScope],
            Self::Msys2Compiler => &[MsysSubsystem, CompilerConfiguration],
            Self::JavaRuntime => &[JavaMajor],
            Self::DotNetRuntime => &[DotNetTargetFramework],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Representation {
    Archive,
    Executable,
    TreeManifest,
}

/// A SHA-256 observation of the specified representation, provided by its
/// authority. Registry provenance can describe a different representation.
#[derive(Clone, Copy, Debug)]
pub struct ContentIdentity<'a> {
    pub representation: Representation,
    pub sha256: &'a str,
}

impl ContentIdentity<'_> {
    fn valid(self) -> bool {
        self.sha256.len() == 64 && self.sha256.bytes().all(|b| b.is_ascii_hexdigit())
    }
}

pub struct ResourceRequest<'a> {
    pub query: &'a str,
    /// Caller-supplied constraints, or the referenced record for an explicit
    /// ResourceId request. A legacy selection does not fill these fields.
    pub required: Option<&'a Resource>,
    pub exact_id: Option<&'a str>,
    pub profile: Profile,
    pub facts: &'a [(Facet, &'a str)],
    pub content: Option<ContentIdentity<'a>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Observed,
    Unavailable,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Placement {
    Unknown,
    SameFile,
    IndependentAllocations,
    NativeImport,
    CopyRequired,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VerificationEvidence {
    Recorded,
    Current,
}

pub struct Candidate<'a> {
    pub resource: &'a Resource,
    pub facts: &'a [(Facet, &'a str)],
    pub content: Option<ContentIdentity<'a>>,
    pub availability: Availability,
    /// Current identity evidence must come from the owning observation, not
    /// merely from path presence or a historically Verified registry row.
    pub verification: VerificationEvidence,
    /// Recorded observation only. ULVO cannot infer this from a pathname.
    pub placement: Placement,
    pub in_use: Option<bool>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DecisionClass {
    ExactCompatible,
    CompatibleReuseCandidate,
    Incompatible,
    UnknownCompatibility,
    NotFound,
    Ambiguous,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Opportunity {
    AlreadyReused,
    CompatibleButIndependentlyAllocated,
    NativeManagerReuseAvailable,
    CopyRequired,
    MutableIsolationRequired,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    RequestUnderSpecified,
    LogicalIdentity,
    Version,
    Architecture,
    Platform,
    Backend,
    Abi,
    NativeOwner,
    Ownership,
    Availability,
    Verification,
    Provenance,
    Mutability,
    WorkloadProfile,
    ContentIdentity,
    MissingFacet(Facet),
    DifferentFacet(Facet),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CandidateDecision {
    pub ordinal: usize,
    pub exact_id: bool,
    pub class: DecisionClass,
    #[serde(default)]
    pub evidence_complete: bool,
    pub reasons: Vec<Reason>,
    pub ownership_established: bool,
    pub availability: Availability,
    pub currently_in_use: Option<bool>,
    pub physical_sharing_permitted: bool,
    pub consumer_authorized: bool,
    pub opportunity: Opportunity,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResolutionDecision {
    pub class: DecisionClass,
    pub profile: Profile,
    pub has_explicit_requirements: bool,
    pub requested_dimensions: Vec<Reason>,
    pub requested_facets: Vec<Facet>,
    pub candidate_count: usize,
    pub compatible_count: usize,
    pub unknown_count: usize,
    #[serde(default)]
    pub evidence_complete: bool,
    pub candidates: Vec<CandidateDecision>,
    pub omitted_candidates: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegacyComparison {
    Agree,
    Disagree,
    Inconclusive,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GatewayObservation {
    pub ecosystem: Option<EcosystemLabel>,
    pub legacy_resolved: bool,
    pub comparison: LegacyComparison,
    pub duration_micros: u64,
    pub decision: ResolutionDecision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native: Option<crate::native_store::NativeSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_decision: Option<ResolutionDecision>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvironmentEvidence {
    Insufficient,
    OwnershipMismatch,
    SpecificationMismatch,
    ExecutableUnavailable,
    SameProjectSpecification,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EnvironmentObservation {
    pub ecosystem: EcosystemLabel,
    pub legacy_reuses_environment: bool,
    pub comparison: LegacyComparison,
    pub duration_micros: u64,
    pub decision: DecisionClass,
    pub evidence: EnvironmentEvidence,
    #[serde(default)]
    pub evidence_complete: bool,
    pub candidate_count: usize,
    pub opportunity: Opportunity,
}

impl EnvironmentObservation {
    pub fn from_check(legacy_reuses_environment: bool, evidence: EnvironmentEvidence, duration_micros: u64) -> Self {
        let rejected = matches!(evidence, EnvironmentEvidence::OwnershipMismatch
            | EnvironmentEvidence::SpecificationMismatch | EnvironmentEvidence::ExecutableUnavailable);
        Self {
            ecosystem: EcosystemLabel::Python,
            legacy_reuses_environment,
            comparison: match (legacy_reuses_environment, rejected) {
                (true, true) => LegacyComparison::Disagree,
                (false, true) => LegacyComparison::Agree,
                _ => LegacyComparison::Inconclusive,
            },
            duration_micros,
            // Matching saved specs are evidence of the same project request,
            // but don't verify interpreter bytes or the installed wheel ABI.
            decision: if rejected { DecisionClass::Incompatible } else { DecisionClass::UnknownCompatibility },
            evidence,
            evidence_complete: false,
            candidate_count: usize::from(evidence != EnvironmentEvidence::Insufficient),
            opportunity: if legacy_reuses_environment && evidence == EnvironmentEvidence::SameProjectSpecification {
                Opportunity::AlreadyReused
            } else {
                Opportunity::MutableIsolationRequired
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EcosystemLabel {
    Rust, Python, NodeJs, Go, Java, Ruby, DotNet, Cpp, Generic,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "surface", content = "observation", rename_all = "snake_case")]
pub enum ShadowDiagnostic {
    Gateway(GatewayObservation),
    Environment(EnvironmentObservation),
}

pub(crate) fn ecosystem_label(ecosystem: &Ecosystem) -> EcosystemLabel {
    match ecosystem {
        Ecosystem::Rust => EcosystemLabel::Rust,
        Ecosystem::Python => EcosystemLabel::Python,
        Ecosystem::NodeJs => EcosystemLabel::NodeJs,
        Ecosystem::Go => EcosystemLabel::Go,
        Ecosystem::Java => EcosystemLabel::Java,
        Ecosystem::Ruby => EcosystemLabel::Ruby,
        Ecosystem::DotNet => EcosystemLabel::DotNet,
        Ecosystem::Cpp => EcosystemLabel::Cpp,
        Ecosystem::Generic(_) => EcosystemLabel::Generic,
    }
}

fn recorded(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"))
}

fn origin(resource: &Resource) -> Option<&str> {
    resource.provenance.as_ref().and_then(|p| recorded(Some(&p.source_type)))
}

fn is_mutable(resource: &Resource) -> bool {
    resource.resource_kind == ResourceKind::Environment
        || resource.storage_profile.as_ref().is_some_and(|p| !p.is_immutable)
}

fn same_name(resource: &Resource, name: &str) -> bool {
    if resource.platform == Platform::Windows {
        resource.name.eq_ignore_ascii_case(name)
    } else {
        resource.name == name
    }
}

fn fact<'a>(facts: &[(Facet, &'a str)], key: Facet) -> Option<&'a str> {
    let mut values = facts.iter().filter(|(facet, _)| *facet == key);
    let (_, value) = values.next()?;
    if values.next().is_some() {
        return None;
    }
    recorded(Some(value))
}

fn compare<T: PartialEq>(
    expected: Option<T>, observed: Option<T>, reason: Reason,
    missing: &mut Vec<Reason>, mismatched: &mut Vec<Reason>,
) {
    match (expected, observed) {
        (Some(expected), Some(observed)) if expected != observed => mismatched.push(reason),
        (Some(_), Some(_)) => (),
        _ => missing.push(reason),
    }
}

fn evaluate(
    request: &ResourceRequest<'_>, candidate: Candidate<'_>, ordinal: usize,
) -> CandidateDecision {
    let r = candidate.resource;
    let exact_id = request.exact_id == Some(r.resource_id.as_str());
    let manager = recorded(r.manager.as_deref());
    let owner_known = manager.is_some() && matches!(r.ownership, Ownership::Managed | Ownership::External);
    let mutable = is_mutable(r) || request.required.is_some_and(is_mutable);
    let immutable = !mutable && r.storage_profile.as_ref().is_some_and(|p|
        recorded(Some(&p.manager_ownership)) == manager && manager.is_some() && p.is_immutable
    );
    let availability = candidate.availability;
    let mut missing = Vec::new();
    let mut mismatched = Vec::new();
    if !request.profile.applies_to(r)
        || request.required.is_some_and(|expected| !request.profile.applies_to(expected))
    {
        missing.push(Reason::WorkloadProfile);
    }
    if let Some(expected) = request.required {
        if r.resource_kind != expected.resource_kind || r.ecosystem != expected.ecosystem
            || !same_name(r, &expected.name)
        {
            mismatched.push(Reason::LogicalIdentity);
        }
        compare(recorded(expected.version.as_deref()), recorded(r.version.as_deref()),
            Reason::Version, &mut missing, &mut mismatched);
        compare((!matches!(expected.architecture, Architecture::Unknown(_))).then_some(&expected.architecture),
            (!matches!(r.architecture, Architecture::Unknown(_))).then_some(&r.architecture),
            Reason::Architecture, &mut missing, &mut mismatched);
        compare((!matches!(expected.platform, Platform::Unknown(_))).then_some(&expected.platform),
            (!matches!(r.platform, Platform::Unknown(_))).then_some(&r.platform),
            Reason::Platform, &mut missing, &mut mismatched);
        compare((!matches!(expected.abi, Abi::Unknown(_))).then_some(&expected.abi),
            (!matches!(r.abi, Abi::Unknown(_))).then_some(&r.abi),
            Reason::Abi, &mut missing, &mut mismatched);
        compare(Some(&expected.backend), Some(&r.backend), Reason::Backend, &mut missing, &mut mismatched);
        compare(recorded(expected.manager.as_deref()), manager, Reason::NativeOwner, &mut missing, &mut mismatched);
        compare(matches!(expected.ownership, Ownership::Managed | Ownership::External).then_some(&expected.ownership),
            owner_known.then_some(&r.ownership), Reason::Ownership, &mut missing, &mut mismatched);
        compare(origin(expected), origin(r), Reason::Provenance, &mut missing, &mut mismatched);
    } else {
        missing.push(Reason::RequestUnderSpecified);
    }
    match r.verification_status {
        VerificationStatus::Verified if candidate.verification == VerificationEvidence::Current => (),
        VerificationStatus::Modified | VerificationStatus::Conflicted => mismatched.push(Reason::Verification),
        _ => missing.push(Reason::Verification),
    }
    match availability {
        Availability::Observed => (),
        Availability::Unavailable => mismatched.push(Reason::Availability),
        Availability::Unknown => missing.push(Reason::Availability),
    }
    if !exact_id {
        if mutable {
            mismatched.push(Reason::Mutability);
        } else if !immutable {
            missing.push(Reason::Mutability);
        }
    }
    let required = request.profile.required().iter().copied()
        .chain((!exact_id).then_some(Facet::TrustScope))
        .chain((!exact_id).then_some(Facet::PackageIdentity))
        .chain(request.facts.iter().map(|(facet, _)| *facet));
    for facet in required {
        if missing.contains(&Reason::MissingFacet(facet)) || mismatched.contains(&Reason::DifferentFacet(facet)) {
            continue;
        }
        match (fact(request.facts, facet), fact(candidate.facts, facet)) {
            (Some(a), Some(b)) if a != b => mismatched.push(Reason::DifferentFacet(facet)),
            (Some(_), Some(_)) => (),
            _ => missing.push(Reason::MissingFacet(facet)),
        }
    }
    if let Some(wanted) = request.content {
        match candidate.content {
            Some(have) if wanted.valid() && have.valid() && have.representation == wanted.representation => {
                if !have.sha256.eq_ignore_ascii_case(wanted.sha256) {
                    mismatched.push(Reason::ContentIdentity);
                }
            }
            _ => missing.push(Reason::ContentIdentity),
        }
    }
    let class = if !mismatched.is_empty() {
        DecisionClass::Incompatible
    } else if !missing.is_empty() {
        DecisionClass::UnknownCompatibility
    } else if exact_id {
        DecisionClass::ExactCompatible
    } else {
        DecisionClass::CompatibleReuseCandidate
    };
    let opportunity = if mutable {
        Opportunity::MutableIsolationRequired
    } else if matches!(class, DecisionClass::ExactCompatible | DecisionClass::CompatibleReuseCandidate) {
        match candidate.placement {
            Placement::SameFile => Opportunity::AlreadyReused,
            Placement::IndependentAllocations => Opportunity::CompatibleButIndependentlyAllocated,
            Placement::NativeImport => Opportunity::NativeManagerReuseAvailable,
            Placement::CopyRequired => Opportunity::CopyRequired,
            Placement::Unknown => Opportunity::Unknown,
        }
    } else {
        Opportunity::Unknown
    };
    let evidence_complete = missing.is_empty();
    mismatched.extend(missing);
    CandidateDecision {
        ordinal, exact_id, class, evidence_complete, reasons: mismatched,
        ownership_established: owner_known && candidate.verification == VerificationEvidence::Current,
        availability, currently_in_use: candidate.in_use, physical_sharing_permitted: false,
        consumer_authorized: false, opportunity,
    }
}

/// Compares only supplied observations. The result carries no paths, tool
/// arguments, registry identifiers, credential-bearing provenance, or hashes.
pub fn resolve_compatibility<'a>(
    request: &ResourceRequest<'_>, candidates: impl IntoIterator<Item = Candidate<'a>>,
) -> ResolutionDecision {
    let mut requested_dimensions = vec![Reason::LogicalIdentity];
    if let Some(r) = request.required {
        requested_dimensions.extend([Reason::Backend, Reason::Ownership]);
        if recorded(r.version.as_deref()).is_some() { requested_dimensions.push(Reason::Version); }
        if !matches!(r.architecture, Architecture::Unknown(_)) { requested_dimensions.push(Reason::Architecture); }
        if !matches!(r.platform, Platform::Unknown(_)) { requested_dimensions.push(Reason::Platform); }
        if !matches!(r.abi, Abi::Unknown(_)) { requested_dimensions.push(Reason::Abi); }
        if recorded(r.manager.as_deref()).is_some() { requested_dimensions.push(Reason::NativeOwner); }
        if origin(r).is_some() { requested_dimensions.push(Reason::Provenance); }
    }
    if request.content.is_some() { requested_dimensions.push(Reason::ContentIdentity); }
    let mut requested_facets = request.profile.required().to_vec();
    for &(facet, _) in request.facts {
        if !requested_facets.contains(&facet) { requested_facets.push(facet); }
    }
    let mut result = ResolutionDecision {
        class: DecisionClass::NotFound, profile: request.profile,
        has_explicit_requirements: request.required.is_some(),
        requested_dimensions, requested_facets,
        candidate_count: 0, compatible_count: 0, unknown_count: 0,
        evidence_complete: true,
        candidates: Vec::new(), omitted_candidates: 0,
    };
    let name = request.required.map(|r| r.name.as_str()).unwrap_or(request.query).trim();
    let mut exact = false;
    for candidate in candidates {
        if request.exact_id != Some(candidate.resource.resource_id.as_str())
            && (name.is_empty() || !same_name(candidate.resource, name))
        {
            continue;
        }
        result.candidate_count += 1;
        let decision = evaluate(request, candidate, result.candidate_count);
        result.evidence_complete &= decision.evidence_complete;
        match decision.class {
            DecisionClass::ExactCompatible => {
                exact = true;
                result.compatible_count += 1;
            }
            DecisionClass::CompatibleReuseCandidate => result.compatible_count += 1,
            DecisionClass::UnknownCompatibility => result.unknown_count += 1,
            _ => (),
        }
        if result.candidates.len() < REPORT_LIMIT {
            result.candidates.push(decision);
        } else {
            result.omitted_candidates += 1;
        }
    }
    result.class = match (exact, result.compatible_count, result.unknown_count, result.candidate_count) {
        (true, _, _, _) => DecisionClass::ExactCompatible,
        (_, 2.., _, _) => DecisionClass::Ambiguous,
        (_, 1, _, _) => DecisionClass::CompatibleReuseCandidate,
        (_, _, 1.., _) => DecisionClass::UnknownCompatibility,
        (_, _, _, 0) => DecisionClass::NotFound,
        _ => DecisionClass::Incompatible,
    };
    result.evidence_complete &= result.candidate_count > 0;
    result
}
