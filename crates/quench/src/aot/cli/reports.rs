use super::*;

/// The features a static image's support is built with: `native-execution`, plus the intl layer
/// and the WebAssembly frontend only where the program reaches them. A dynamic-source support
/// links the standard build's default features instead.
pub(super) fn support_features(
    graph: &super::super::DependencyGraph,
    support: NativeImageSupport,
) -> String {
    if support.allows_dynamic_source() {
        return "default".into();
    }
    let mut features = String::from("native-execution");
    if graph.needs_intl() {
        features.push_str(",intl");
    }
    if graph.needs_wasm() {
        features.push_str(",wasm");
    }
    features
}

/// Checks the output and report destinations: neither is a compilation input, the support
/// artifact report, or the other destination.
pub(super) fn check_destinations(
    output: &Path,
    report_path: Option<&Path>,
    graph: &super::super::DependencyGraph,
    sdk_report: Option<&Path>,
) -> Result<(), String> {
    for destination in std::iter::once(output).chain(report_path) {
        let canonical = destination
            .canonicalize()
            .unwrap_or_else(|_| destination.to_owned());
        if graph.files.contains_key(&canonical) {
            return Err("output/report cannot replace a compilation input".into());
        }
        if sdk_report
            .and_then(|path| path.canonicalize().ok())
            .as_ref()
            == Some(&canonical)
        {
            return Err("output/report cannot replace the support artifact report".into());
        }
    }
    if report_path.is_some_and(|path| {
        path == output || path.canonicalize().ok() == output.canonicalize().ok() && path.exists()
    }) {
        return Err("report and executable must have different destinations".into());
    }
    Ok(())
}

/// The compile report before the image is built: the request, the support variant, and the
/// graph's sources and requirements.
pub(super) fn compile_report(
    entry: &PathBuf,
    output: &PathBuf,
    options: &Options,
    variant: variant::Variant,
    support: NativeImageSupport,
    graph: &super::super::DependencyGraph,
) -> Value {
    json!({
        "schema_version": COMPILE_REPORT_VERSION, "entry": entry, "output": output,
        "execution_mode": if support.allows_dynamic_source() { "native_with_dynamic_source" } else { "native_only" }, "requested_support_profile": options.profile.as_str(), "support_variant": variant.name(),
        "support_features": support_features(graph, support),
        "payload_minimal": false, "retained_support": RETAINED_SUPPORT,
        "startup_options_binding_time": "runtime",
        "source_compilation": support.allows_dynamic_source(),
        "js_source_frontend": support.allows_dynamic_source(),
        "bytecode_interpreter": support.allows_dynamic_source(),
        "jit": support.allows_dynamic_source(),
        "dynamic_eval_sites": graph.dynamic_eval_sites.iter().map(|(from, offset)| json!({"from": from, "offset": offset})).collect::<Vec<_>>(),
        "dynamic_function_sites": graph.dynamic_function_sites.iter().map(|(from, offset)| json!({"from": from, "offset": offset})).collect::<Vec<_>>(),
        "dynamic_reflective_sites": graph.dynamic_reflective_sites.iter().map(|(from, offset)| json!({"from": from, "offset": offset})).collect::<Vec<_>>(),
        "source_support_selection": match options.support { None => "automatic", Some(NativeImageSupport::DynamicSource) => "dynamic", Some(NativeImageSupport::Static) => "static" },
        "automatic_dynamic_source_coverage": "quench_runtime::SourceDemands: eval, Function-family constructor flows, constructor/Function/Reflect references and nonliteral member keys; other forms require explicit support",
        "files": graph.files.keys().collect::<Vec<_>>(),
        "requirements": graph.requirements.iter().map(super::super::GraphRequirement::report).collect::<Vec<_>>(),
    })
}

/// The cargo report of the native support the image links: `options.sdk_report`'s file, or a
/// build of the support in the compiler checkout.
pub(super) fn support_report_text(
    options: &Options,
    support: NativeImageSupport,
    graph: &super::super::DependencyGraph,
) -> Result<String, String> {
    Ok(match &options.sdk_report {
        Some(path) => {
            fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?
        }
        None => {
            let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().map_err(|error| format!("automatic support build requires the compiler checkout: {error}; use --sdk-report with existing support artifacts"))?;
            // The `experiment` profile takes nightly flags, as the standard build does (`RUSTC_BOOTSTRAP`).
            // A dynamic-source image links the standard build's library (`cargo build -p quench`, default
            // features), which that build left fresh: this cargo run only reports it. A static image's
            // support leaves out the JIT and the bundled sources, a build of its own.
            let mut cargo = support_build_command(options, support, graph, &workspace);
            // One support build at a time across sessions: concurrent builds exhaust memory.
            let _lock = build_lock(&workspace)?;
            String::from_utf8(quench_runtime::native_link::checked_output(
                &mut cargo,
                "native execution support build",
            )?)
            .map_err(|error| error.to_string())?
        }
    })
}

/// The build lock, `build.lock` in the support build's target directory. Held (exclusive) for the
/// length of one cargo build, so builds into the same target directory run one at a time.
fn build_lock(workspace: &Path) -> Result<fs::File, String> {
    let path = build_target_dir(workspace).join("build.lock");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    let file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    file.lock()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(file)
}

pub(super) fn absolute_output(path: &Path) -> Result<PathBuf, String> {
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()
            .map_err(|error| error.to_string())?
            .join(path)
    };
    let parent = path.parent().ok_or("output has no parent")?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    Ok(parent
        .canonicalize()
        .map_err(|error| error.to_string())?
        .join(path.file_name().ok_or("output has no filename")?))
}

pub(super) fn write_report(path: Option<&Path>, report: &Value) -> Result<(), String> {
    if let Some(path) = path {
        fs::write(
            path,
            serde_json::to_vec_pretty(report).map_err(|error| error.to_string())?,
        )
        .map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}
