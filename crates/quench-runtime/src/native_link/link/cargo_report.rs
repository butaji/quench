use super::*;

impl NativeSupport {
    pub fn from_cargo_report(
        report: &str,
        host_crate: &str,
        support: NativeImageSupport,
    ) -> Result<Self, String> {
        let mut host = None;
        let mut runtime = None;
        let mut engine = None;
        let mut layers = None;
        let mut alloc = None;
        let mut native_paths = BTreeSet::new();
        let mut optimization = None;
        let mut completed = false;
        let mut host_semantic_exports = false;
        for line in report.lines() {
            let artifact: Value = serde_json::from_str(line).map_err(|error| error.to_string())?;
            match artifact["reason"].as_str() {
                Some("compiler-artifact") => {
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
                    if let Some(library) = layer_library(&artifact, name)? {
                        match name {
                            "quench_runtime_engine" => engine = Some(library),
                            "quench_layers" => layers = Some(library),
                            _ => alloc = Some(library),
                        }
                    }
                    if name == host_crate || name == "quench_runtime" {
                        if !features.iter().any(|feature| feature == "native-execution")
                            || (!support.allows_dynamic_source()
                                && features.iter().any(|feature| {
                                    matches!(
                                        feature.as_str(),
                                        Some("aot" | "bundled-sources" | "jit")
                                    )
                                }))
                        {
                            return Err(format!("{name} is not valid {support:?} native support"));
                        }
                        if support.allows_dynamic_source()
                            && !features.iter().any(|feature| feature == "jit")
                        {
                            return Err(format!("{name} has no JIT support for dynamic source"));
                        }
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
                        let file = exact_dependency(Path::new(file), name, files)?;
                        if name == host_crate {
                            host_semantic_exports =
                                features.iter().any(|feature| feature == NATIVE_SDK_FEATURE);
                            if host.replace(file).is_some() {
                                return Err("ambiguous host support artifacts".into());
                            }
                            optimization = Some(
                                artifact["profile"]["opt_level"]
                                    .as_str()
                                    .ok_or("Cargo artifact has no optimization level")?
                                    .to_owned(),
                            );
                        } else if runtime.replace(file).is_some() {
                            return Err("ambiguous runtime support artifacts".into());
                        }
                    }
                }
                Some("build-finished") => {
                    if artifact["success"] != true {
                        return Err("support build did not complete successfully".into());
                    }
                    completed = true;
                }
                Some("build-script-executed") => {
                    for path in artifact["linked_paths"]
                        .as_array()
                        .ok_or("Cargo build script has no native search paths")?
                    {
                        native_paths.insert(PathBuf::from(
                            path.as_str().ok_or("invalid Cargo native search path")?,
                        ));
                    }
                }
                _ => {}
            }
        }
        if !completed {
            return Err("Cargo support report is incomplete".into());
        }
        let host =
            host.ok_or_else(|| format!("Cargo report has no {host_crate} support library"))?;
        let rust_lto = requires_rust_lto(&host)?;
        Ok(Self {
            host,
            host_crate: host_crate.to_owned(),
            support,
            rust_lto,
            host_semantic_exports,
            runtime: runtime.ok_or("Cargo report has no runtime support library")?,
            engine,
            layers,
            alloc,
            native_paths,
            optimization: optimization.ok_or("Cargo report has no support optimization level")?,
            executable_link_args: &[],
        })
    }
}
