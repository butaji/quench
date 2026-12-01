//! Publishing a compiled image: the checks that refuse an unresolved graph, the symbol strip, and
//! the executable and report publication.
use super::*;

/// Fails a compile whose graph has a requirement that the variant's support blocks, after the
/// report records the unsupported status.
pub(super) fn reject_unresolved_requirements(
    graph: &DependencyGraph,
    support: NativeImageSupport,
    report_path: Option<&Path>,
    report: &mut Value,
) -> Result<(), String> {
    if graph
        .requirements
        .iter()
        .any(|requirement| variant::blocks(support, requirement))
    {
        report["status"] = json!("unsupported_requirements");
        write_report(report_path, report)?;
        return Err(format!(
            "native compilation has unresolved requirements:\n{}",
            report["requirements"]
        ));
    }
    Ok(())
}

/// The inputs with their dynamic interface, unless the program loads no native addon and
/// nothing at run time, which needs none.
pub(super) fn without_unneeded_interface(
    graph: &DependencyGraph,
    inputs: NativeImageInputs,
) -> NativeImageInputs {
    if graph.requirements.iter().any(|requirement| {
        requirement.is_dynamic_load()
            || matches!(
                requirement,
                super::super::GraphRequirement::NativeAddon { .. }
            )
    }) {
        inputs
    } else {
        inputs.self_contained()
    }
}

/// Removes the offline symbols of the staged image, unless `QUENCH_KEEP_SYMBOLS` keeps the symbol
/// table, so a profiler or debugger names the runtime's functions.
pub(super) fn remove_offline_symbols_unless_kept(
    staged: &Path,
    report: &mut Value,
) -> Result<(), String> {
    if std::env::var_os("QUENCH_KEEP_SYMBOLS").is_none() {
        let payload = quench_runtime::native_link::remove_offline_symbols(staged)?;
        report["symbol_audit_stage"] = json!("before_symbol_removal");
        report["binary_bytes"] = json!(payload.binary_bytes);
        report["payload_reduction"] = json!(payload);
    }
    Ok(())
}

/// Publishes an audited executable from `staged` to `output`, with its report published beside
/// `report_path`. A failed compile leaves existing output intact.
pub(super) fn publish_image(
    staged: &Path,
    output: &Path,
    report_path: Option<&Path>,
    report: &Value,
) -> Result<(), String> {
    let report_build = report_path
        .map(|path| BuildDirectory::new(path.parent().ok_or("report has no parent")?))
        .transpose()?;
    if let Some(directory) = &report_build {
        write_report(Some(&directory.0.join("report.json")), report)?;
    }
    fs::rename(staged, output).map_err(|error| error.to_string())?;
    if let (Some(directory), Some(path)) = (&report_build, report_path) {
        if path.canonicalize().ok().as_deref() == Some(output) {
            return Err(format!(
                "native image published at {}; report aliases the executable and was not published",
                output.display()
            ));
        }
        fs::rename(directory.0.join("report.json"), path).map_err(|error| {
            format!(
                "native image published at {}; report publication failed: {error}",
                output.display()
            )
        })?;
    }
    Ok(())
}
