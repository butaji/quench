//! Compiles the QuenchCode programs (src/qc/programs.rs) with the bootstrap compiler into proto
//! images, so startup loads them with no QuenchCode parsing. The compiler modules are the crate's
//! own sources, included by path; `ImageHeap` stands in for the VM heap.

#![allow(dead_code)]

#[path = "src/op.rs"]
mod op;
#[path = "src/proto.rs"]
mod proto;
#[path = "src/tree.rs"]
mod tree;
#[path = "src/value.rs"]
mod value;

#[path = "src/qc/builder.rs"]
mod builder;
#[path = "src/qc/compile/mod.rs"]
mod compile;
#[path = "src/qc/heap.rs"]
mod heap;
#[path = "src/qc/image.rs"]
mod image;
#[path = "src/qc/reader.rs"]
mod reader;

/// The crate's `qc` module, as the included sources name it.
mod qc {
    pub(crate) use super::{builder, compile, heap, image, reader};
    include!("src/qc/programs.rs");
}

use std::fmt::Write as _;
use std::path::Path;

fn main() {
    let out = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    println!("cargo:rerun-if-changed=src/qc");
    let mut index = String::from("pub const IMAGES: &[(&str, &[u8])] = &[\n");
    for &(name, source) in qc::PROGRAMS {
        println!("cargo:rerun-if-changed={source}");
        let Ok(src) = std::fs::read(source) else { continue };
        let forms = qc::reader::read_all(&src).unwrap_or_else(|e| panic!("{source}: {e}"));
        let mut heap = qc::heap::ImageHeap::default();
        let p = qc::compile::compile_chunk(&mut heap, &forms, name).unwrap_or_else(|e| panic!("{source}: {e}"));
        let path = Path::new(&out).join(format!("{name}.qli"));
        std::fs::write(&path, qc::image::write(&mut heap, &p)).expect("write the image");
        writeln!(index, "    ({name:?}, include_bytes!({:?})),", path.display().to_string()).expect("a string");
    }
    index.push_str("];\n");
    std::fs::write(Path::new(&out).join("qc_images.rs"), index).expect("write the image index");
}
