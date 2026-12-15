//! The file form of an `AotImage`: a header of its magic and the build that wrote it, then the
//! program's fingerprint, how closed it is, the recipe tables and atom texts, the base PC labels,
//! the proven call sites, the functions, the Wasm rows and the RegExp searches. The bytes are the
//! snapshot encoding (`quench_runtime::snapshot`), and each record writes itself through `Snap`
//! (`snapshot::aot_image`); a file that ends early or names an unknown tag is an error.
//!
//! Owner: one pipeline.

use super::AotImage;
use crate::compiled::ahead_build_id;
use quench_runtime::compile::aot_facts::World;
use quench_runtime::snapshot::{Reader, Snap, SnapshotError, SnapshotResult, Writer};

/// Bumped with every change to the file's layout, so an older file is refused by its header.
const MAGIC: &[u8; 8] = b"QAOT\0\0\0\x0b";

/// Serializes `image` (`from_bytes` reads it back).
pub fn to_bytes(image: &AotImage) -> Vec<u8> {
    let mut writer = Writer::with_header(MAGIC, image.build_id);
    write_image(&mut writer, image).expect("an AOT image's records all encode");
    writer.finish()
}

/// The image `to_bytes` wrote; an error names what the file lacks or from which build it is.
pub fn from_bytes(bytes: &[u8]) -> Result<AotImage, String> {
    let build_id = ahead_build_id();
    let mut reader =
        Reader::with_header(bytes, None, MAGIC, build_id).map_err(|error| error.to_string())?;
    let image = read_image(&mut reader, build_id).map_err(|error| error.to_string())?;
    reader.finish().map_err(|error| error.to_string())?;
    Ok(image)
}

fn write_image(writer: &mut Writer<'_>, image: &AotImage) -> SnapshotResult<()> {
    writer.u64(image.fingerprint);
    writer.u8(image.world as u8);
    image.shapes.snap(writer)?;
    image.heap_values.snap(writer)?;
    image.atoms.snap(writer)?;
    image.labels.snap(writer)?;
    image.calls.snap(writer)?;
    image.functions.snap(writer)?;
    image.wasm.snap(writer)?;
    image.regexps.snap(writer)
}

fn read_image(reader: &mut Reader<'_>, build_id: u64) -> SnapshotResult<AotImage> {
    let fingerprint = reader.u64()?;
    let world = World::from_byte(reader.u8()?)
        .ok_or_else(|| SnapshotError("an AOT image's world is unknown".into()))?;
    let shapes = Snap::unsnap(reader)?;
    let heap_values = Snap::unsnap(reader)?;
    let atoms = Snap::unsnap(reader)?;
    let labels = Snap::unsnap(reader)?;
    let calls = Snap::unsnap(reader)?;
    let functions = Snap::unsnap(reader)?;
    let wasm = Snap::unsnap(reader)?;
    let regexps = Snap::unsnap(reader)?;
    Ok(AotImage {
        fingerprint,
        build_id,
        world,
        functions,
        shapes,
        heap_values,
        atoms,
        labels,
        calls,
        wasm,
        regexps,
        declined: Vec::new(),
    })
}
