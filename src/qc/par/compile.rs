//! Independent QuenchCode compilations on the workers: each source compiled by the QuenchCode
//! compiler, its image cached as `boot::cached` caches one, and only the sources without an image
//! compiled, at once. An image is the structural form a prototype crosses VMs in.

use std::sync::Arc;

use crate::parallel::{Queue, workers};
use crate::proto::Proto;
use crate::qc::{boot, disk, image};
use crate::vm::Vm;

use super::pool;
use super::worker::Worker;

/// The prototypes of `sources`, each compiled as chunk `name` by the QuenchCode compiler (images
/// of kind `kind`): each source's own error, in input order.
pub fn compile_all(vm: &mut Vm, kind: &str, name: &str, sources: &[String]) -> Vec<Result<Proto, String>> {
    let key = |src: &str| format!("{}{src}", disk::seed());
    let mut protos: Vec<Option<Result<Proto, String>>> = sources.iter().map(|s| boot::image_of(vm, kind, &key(s)).map(Ok)).collect();
    let missing: Arc<Vec<String>> = Arc::new(sources.iter().zip(&protos).filter(|(_, p)| p.is_none()).map(|(s, _)| s.clone()).collect());
    let mut images = images(vm, &missing, name).into_iter();
    for (src, slot) in sources.iter().zip(&mut protos).filter(|(_, p)| p.is_none()) {
        let made = images.next().expect("an image per missing source").and_then(|bytes| {
            boot::keep(kind, &key(src), &bytes);
            vm.with_blocks(|vm, b| image::read(vm, b, &bytes))
        });
        *slot = Some(made);
    }
    protos.into_iter().flatten().collect()
}

/// The image of each of `sources`, in input order: inline for one, else on the workers.
fn images(vm: &mut Vm, sources: &Arc<Vec<String>>, name: &str) -> Vec<Result<Vec<u8>, String>> {
    let n = workers().min(sources.len());
    if n <= 1 || pool::in_worker() {
        return sources.iter().map(|s| inline(vm, s, name)).collect();
    }
    let (sources, queue, name) = (Arc::clone(sources), Arc::new(Queue::new(sources.len())), name.to_string());
    let shares = pool::on_workers(n, Arc::new(move |w: &mut Worker| {
        let mut done = Vec::new();
        while let Some(i) = queue.take() {
            done.push((i, w.image(&sources[i], &name)));
        }
        done
    }));
    let mut out: Vec<(usize, Result<Vec<u8>, String>)> = shares.into_iter().flatten().collect();
    out.sort_by_key(|&(i, _)| i);
    out.into_iter().map(|(_, r)| r).collect()
}

/// The image of `src` compiled in this VM.
fn inline(vm: &mut Vm, src: &str, name: &str) -> Result<Vec<u8>, String> {
    vm.rooted(|vm, r| {
        let qc = boot::compiler(vm, r)?;
        image_of(vm, qc, src, name)
    })
}

/// The image of QuenchCode `src` compiled by the QuenchCode compiler `qc` as chunk `name`.
pub(super) fn image_of(vm: &mut Vm, qc: crate::value::Value, src: &str, name: &str) -> Result<Vec<u8>, String> {
    let proto = boot::compile(vm, qc, src.as_bytes(), name)?;
    Ok(vm.with_blocks(|vm, b| image::write(vm, b, &proto)))
}
