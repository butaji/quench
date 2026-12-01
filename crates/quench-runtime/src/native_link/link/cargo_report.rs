use super::*;

/// What a Cargo support report names, gathered as it is read.
#[derive(Default)]
struct ReportParts {
    host: Option<PathBuf>,
    runtime: Option<PathBuf>,
    engine: Option<PathBuf>,
    layers: Option<PathBuf>,
    alloc: Option<PathBuf>,
    native_paths: BTreeSet<PathBuf>,
    optimization: Option<String>,
    completed: bool,
    host_semantic_exports: bool,
}

impl NativeSupport {
    pub fn from_cargo_report(
        report: &str,
        host_crate: &str,
        support: NativeImageSupport,
    ) -> Result<Self, String> {
        let parts = read_report(report, host_crate, support)?;
        let host = parts
            .host
            .ok_or_else(|| format!("Cargo report has no {host_crate} support library"))?;
        let rust_lto = requires_rust_lto(&host)?;
        Ok(Self {
            host,
            host_crate: host_crate.to_owned(),
            support,
            rust_lto,
            host_semantic_exports: parts.host_semantic_exports,
            runtime: parts
                .runtime
                .ok_or("Cargo report has no runtime support library")?,
            engine: parts.engine,
            layers: parts.layers,
            alloc: parts.alloc,
            native_paths: parts.native_paths,
            optimization: parts
                .optimization
                .ok_or("Cargo report has no support optimization level")?,
            executable_link_args: &[],
        })
    }
}

/// Reads the Cargo support report's records into the artifacts it names.
fn read_report(
    report: &str,
    host_crate: &str,
    support: NativeImageSupport,
) -> Result<ReportParts, String> {
    let mut parts = ReportParts::default();
    for line in report.lines() {
        let artifact: Value = serde_json::from_str(line).map_err(|error| error.to_string())?;
        match artifact["reason"].as_str() {
            Some("compiler-artifact") => {
                compiler_artifact(&mut parts, &artifact, host_crate, support)?;
            }
            Some("build-finished") => build_finished(&mut parts, &artifact)?,
            Some("build-script-executed") => build_script_paths(&mut parts, &artifact)?,
            _ => {}
        }
    }
    if !parts.completed {
        return Err("Cargo support report is incomplete".into());
    }
    Ok(parts)
}

/// Reads a compiler artifact: a layer library, or a support library of the host or the runtime.
fn compiler_artifact(
    parts: &mut ReportParts,
    artifact: &Value,
    host_crate: &str,
    support: NativeImageSupport,
) -> Result<(), String> {
    let name = artifact["target"]["name"]
        .as_str()
        .ok_or("Cargo artifact has no target name")?;
    let features = artifact["features"]
        .as_array()
        .ok_or("Cargo artifact has no feature list")?;
    // The runtime always depends on Cranelift (AOT code generation is unconditional, and
    // Cargo unifies its architecture features across the workspace), so a static image's
    // support may carry the code generator in its rlibs; the link's symbol audit
    // (`audit`, `BACKEND_COMPILER_SYMBOLS`) checks that none of it reaches the image.
    let _ = features;
    // A dynamic-source image links the standard build's artifacts (default features:
    // `bundled-sources`, `jit`); a static image's support excludes both, and its link's
    // symbol audit checks that the compiler is dropped.
    if let Some(library) = layer_library(artifact, name)? {
        match name {
            "quench_runtime_engine" => parts.engine = Some(library),
            "quench_layers" => parts.layers = Some(library),
            _ => parts.alloc = Some(library),
        }
    }
    if name == host_crate || name == "quench_runtime" {
        support_artifact(parts, artifact, name, features, host_crate, support)?;
    }
    Ok(())
}

/// Records the host's or the runtime's support library, once.
fn support_artifact(
    parts: &mut ReportParts,
    artifact: &Value,
    name: &str,
    features: &[Value],
    host_crate: &str,
    support: NativeImageSupport,
) -> Result<(), String> {
    check_support_features(name, features, support)?;
    let file = support_rlib(artifact, name)?;
    if name == host_crate {
        parts.host_semantic_exports = features.iter().any(|feature| feature == NATIVE_SDK_FEATURE);
        if parts.host.replace(file).is_some() {
            return Err("ambiguous host support artifacts".into());
        }
        parts.optimization = Some(
            artifact["profile"]["opt_level"]
                .as_str()
                .ok_or("Cargo artifact has no optimization level")?
                .to_owned(),
        );
    } else if parts.runtime.replace(file).is_some() {
        return Err("ambiguous runtime support artifacts".into());
    }
    Ok(())
}

/// Whether a support artifact's features fit the support it is built for.
fn check_support_features(
    name: &str,
    features: &[Value],
    support: NativeImageSupport,
) -> Result<(), String> {
    if !features.iter().any(|feature| feature == "native-execution")
        || (!support.allows_dynamic_source()
            && features
                .iter()
                .any(|feature| matches!(feature.as_str(), Some("aot" | "bundled-sources" | "jit"))))
    {
        return Err(format!("{name} is not valid {support:?} native support"));
    }
    if support.allows_dynamic_source() && !features.iter().any(|feature| feature == "jit") {
        return Err(format!("{name} has no JIT support for dynamic source"));
    }
    Ok(())
}

/// The support artifact's rlib, as its exact dependency path.
fn support_rlib(artifact: &Value, name: &str) -> Result<PathBuf, String> {
    let files = artifact["filenames"]
        .as_array()
        .ok_or("Cargo artifact has no files")?;
    let file = files
        .iter()
        .filter_map(Value::as_str)
        .find(|file| {
            Path::new(file)
                .extension()
                .is_some_and(|extension| extension == "rlib")
        })
        .ok_or_else(|| format!("Cargo did not emit {name}'s rlib"))?;
    exact_dependency(Path::new(file), name, files)
}

/// Reads the build finished record: the build must have succeeded.
fn build_finished(parts: &mut ReportParts, artifact: &Value) -> Result<(), String> {
    if artifact["success"] != true {
        return Err("support build did not complete successfully".into());
    }
    parts.completed = true;
    Ok(())
}

/// Collects a build script's native search paths.
fn build_script_paths(parts: &mut ReportParts, artifact: &Value) -> Result<(), String> {
    for path in artifact["linked_paths"]
        .as_array()
        .ok_or("Cargo build script has no native search paths")?
    {
        parts.native_paths.insert(PathBuf::from(
            path.as_str().ok_or("invalid Cargo native search path")?,
        ));
    }
    Ok(())
}
