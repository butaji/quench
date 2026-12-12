//! The image `quench compile` builds: the runtime and its sources, linked against the variant's
//! support. Its tiers run the program; the ahead-of-time projection (the u-jit over the closed
//! program's facts) replaces their run-time compiles as it lands.
use super::super::compiler::ImageHost;
use super::*;

/// The paths and choices an engine image is built from.
pub(super) struct EngineImage<'a> {
    pub(super) entry: &'a Path,
    pub(super) output: &'a Path,
    pub(super) report_path: Option<&'a Path>,
    pub(super) options: &'a Options,
    pub(super) variant: variant::Variant,
    pub(super) graph: &'a DependencyGraph,
    pub(super) work: &'a BuildDirectory,
}

impl EngineImage<'_> {
    /// The host the image runs on: the pure-ECMAScript core (no Node host, no bootstrap) or Node.
    fn host(&self) -> ImageHost {
        if self.variant == variant::Variant::Core {
            ImageHost::Core
        } else {
            ImageHost::Node
        }
    }

    /// The support the image links against.
    fn support(&self) -> NativeImageSupport {
        self.variant.image_support()
    }
}

/// The engine image of the program: its sources compiled, its support linked, and the image
/// published. The report records the sources and the link.
pub(super) fn engine_image(
    images: &EngineImage<'_>,
    manifest: SourceManifest,
    report: &mut Value,
) -> Result<(), String> {
    reject_unresolved_requirements(images.graph, images.support(), images.report_path, report)?;
    let compiled = compile_engine_sources(images, manifest, report)?;
    let inputs = emit_sources(images, compiled, report)?;
    let native_entry = images
        .work
        .0
        .join("images")
        .join(format!("{}.bin", super::super::compiler::NATIVE_ENTRY_UNIT));
    let (inputs, held) = super::super::image::stage_image(
        images.host(),
        images.graph,
        &images.work.0,
        &native_entry,
        inputs,
        report,
    )?;
    let support = native_support(images, report)?;
    let staged = images.work.0.join("native-image");
    let audit = super::super::image::link_image(
        images.host(),
        &support,
        &inputs,
        &images.work.0,
        &staged,
        images.graph,
        held,
        report,
    )?;
    record_audit(&audit, report);
    publish_engine(images, &staged, report)
}

/// The native support the image links against, its cargo report read or built, and recorded.
fn native_support(images: &EngineImage<'_>, report: &mut Value) -> Result<NativeSupport, String> {
    let support_report = support_report_text(images.options, images.support(), images.graph)?;
    let support = NativeSupport::from_cargo_report_with_support(&support_report, images.support())?;
    support.check_build()?;
    report["support_artifacts"] = support.report();
    Ok(support)
}

/// The program's sources, with the bootstrap captured for a Node image: compiled, and recorded.
fn compile_engine_sources(
    images: &EngineImage<'_>,
    mut manifest: SourceManifest,
    report: &mut Value,
) -> Result<super::super::compiler::CompiledSources, String> {
    super::super::image::capture_bootstrap(images.host(), images.graph, &mut manifest)?;
    record_sources(&manifest, report);
    super::super::image::compile_sources(images.host(), images.graph, images.entry, manifest)
}

/// The compiled sources emitted as the image's inputs, with the report's record of them.
fn emit_sources(
    images: &EngineImage<'_>,
    compiled: super::super::compiler::CompiledSources,
    report: &mut Value,
) -> Result<NativeImageInputs, String> {
    if images.host() == ImageHost::Core {
        report["builtin_families"] = json!(compiled.builtin_families().bits());
    }
    report["native_code_units"] = json!(compiled.units.len());
    report["deferred_syntax_errors"] = json!(compiled.syntax_errors.len());
    let inputs = compiled.emit(
        &images.work.0.join("images"),
        &images.options.target,
        images.host(),
    )?;
    // A program that loads no native addon and nothing at run time needs no dynamic interface.
    let inputs = without_unneeded_interface(images.graph, inputs);
    report["self_contained"] = json!(inputs.is_self_contained());
    Ok(inputs)
}

/// The report's counts of the sources the image's manifest holds.
fn record_sources(manifest: &SourceManifest, report: &mut Value) {
    report["source_units"] = json!(manifest.units().len());
    report["archived_module_sources"] = json!(manifest.assets().modules.len());
    report["static_import_resolutions"] = json!(manifest.assets().imports.len());
    report["sdk_source_views"] = json!(manifest.assets().views.len());
}

/// Removes the staged image's offline symbols, records its dependencies, and publishes it,
/// `engine_image`'s last step.
fn publish_engine(
    images: &EngineImage<'_>,
    staged: &Path,
    report: &mut Value,
) -> Result<(), String> {
    remove_offline_symbols_unless_kept(staged, report)?;
    report["native_dependencies"] = json!(super::super::image::native_dependencies(staged)?);
    report["status"] = json!("compiled");
    publish_image(staged, images.output, images.report_path, report)?;
    eprintln!(
        "compiled {} -> {}",
        images.entry.display(),
        images.output.display()
    );
    Ok(())
}

/// The report's record of the link audit.
fn record_audit(audit: &super::super::NativeLinkAudit, report: &mut Value) {
    report["semantic_exports"] = json!(audit.semantic_exports());
    report["dynamic_interface"] = json!(audit.dynamic_interface);
    report["footprint_before_symbol_removal"] = json!(audit.footprint);
}
