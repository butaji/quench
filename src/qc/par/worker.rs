//! A worker: its own VM, set up as a QuenchCode session's, with the code of the function it maps
//! loaded, takes items off the queue until none is left before the first failure.

use crate::block::{Blocks, Ref};
use crate::hash::mix;
use crate::parallel::Queue;
use crate::qc::boot::{self, Compiler};
use crate::qc::{mixrt, primitives};
use crate::value::{TAG_FUNC, Value};
use crate::vm::Vm;

use super::data;

/// The code of a function a worker maps: the chunks of its definitions, each a list of forms
/// with the compiler that took them, and the global it is.
pub struct Code {
    blocks: Blocks,
    chunks: Vec<(bool, Ref)>,
    /// The globals the definitions read that the host set, not a definition (a model's fields):
    /// each name with its value as data of `blocks`, set before the chunks load.
    data: Vec<(String, Ref)>,
    global: String,
    /// The global's name and the definitions' content hash: the code's name.
    name: String,
}

impl Code {
    /// The code of `f`, a global defined by a program this VM loaded; Err when it is not one.
    pub(crate) fn of(vm: &mut Vm, f: Value) -> Result<Code, Value> {
        // SAFETY: worker setup passes a function Value obtained from this VM.
        unsafe { Self::of_unchecked(vm, f) }
    }

    /// Captures the definitions and free data of a raw QuenchCode function Value for a worker.
    ///
    /// # Safety
    /// `f` must be a live function Value owned by `vm` and name one of its loaded program globals.
    pub unsafe fn of_unchecked(vm: &mut Vm, f: Value) -> Result<Code, Value> {
        let syms = &vm.blocks.syms;
        let names: Vec<(u32, String)> = vm.host.defs.names().map(|s| (s, String::from_utf8_lossy(syms.bytes(s)).into_owned())).collect();
        let Some((s, global)) = names.into_iter().find(|(_, n)| vm.get_global(n) == f) else {
            return Err(vm.string(b"par-map: the function is not a loaded program's global"));
        };
        let (src, defs) = (&vm.blocks, &vm.host.defs);
        let mut blocks = Blocks::default();
        let (mut hash, mut runs) = (0, Vec::<(bool, Vec<Ref>)>::new());
        let (closure, free) = defs.closure(src, s);
        for d in closure {
            hash = mix(hash, src.content_hash(defs.form(d)));
            let form = blocks.copy(src, defs.form(d));
            match runs.last_mut() {
                Some((seeded, forms)) if *seeded == d.seeded => forms.push(form),
                _ => runs.push((d.seeded, vec![form])),
            }
        }
        let free: Vec<String> = free.into_iter().map(|s| String::from_utf8_lossy(src.syms.bytes(s)).into_owned()).collect();
        let mut data = Vec::new();
        for name in free {
            let v = vm.get_global(&name);
            // A function (a primitive) every worker has; a local reads nil.
            if v.is_nil() || v.tag() == TAG_FUNC {
                continue;
            }
            if let Ok(r) = super::data::encode(vm, &mut blocks, v) {
                hash = mix(hash, blocks.content_hash(r));
                data.push((name, r));
            }
        }
        let chunks = runs.into_iter().map(|(seeded, forms)| (seeded, blocks.node_of(&forms))).collect();
        Ok(Code { blocks, chunks, data, name: format!("{global}#{hash:016x}"), global })
    }
}

/// A worker thread's VMs, each made at its first use and kept for the thread's life, so its setup
/// is paid once: a QuenchCode session's, for maps (with the code it loaded last: the code's name
/// and its function), and a bare one with the QuenchCode compiler, for compiling the library
/// (whose VM cannot have the library yet).
#[derive(Default)]
pub struct Worker {
    session: Option<Session>,
    bare: Option<(Vm, Value)>,
}

struct Session {
    vm: Vm,
    seed: Option<Value>,
    loaded: Option<(String, Value)>,
}

/// What a worker did: each item it took, with its result or error, as data of `blocks`.
pub struct Out {
    pub blocks: Blocks,
    pub done: Vec<(usize, Result<Ref, Ref>)>,
}

/// A VM with the compiler primitives and mix's runtime, as a QuenchCode session's.
fn with_primitives(mut vm: Vm) -> Vm {
    primitives::register(&mut vm);
    mixrt::register(&mut vm);
    vm
}

impl Session {
    /// The QuenchCode compiler (the seed's generating function), loaded at its first use.
    fn qc(&mut self) -> Result<Value, String> {
        if let Some(qc) = self.seed {
            return Ok(qc);
        }
        Ok(*self.seed.insert(boot::pinned_compiler(&mut self.vm)?))
    }

    /// `code`'s function, its definitions loaded unless they were last.
    fn load(&mut self, code: &Code) -> Result<Value, String> {
        if let Some((name, f)) = &self.loaded
            && *name == code.name
        {
            return Ok(*f);
        }
        for (name, r) in &code.data {
            self.vm.rooted(|vm, roots| {
                let v = data::decode(vm, roots, &code.blocks, *r);
                vm.set_global(name, v);
            });
        }
        for &(seeded, forms) in &code.chunks {
            let by = if seeded { Compiler::Seed(self.qc()?) } else { Compiler::Bootstrap };
            let vm = &mut self.vm;
            let forms = vm.blocks.copy(&code.blocks, forms);
            vm.adopt_syms();
            let proto = boot::compile_forms(vm, by, forms, &code.name)?;
            boot::run(vm, proto)?;
        }
        let f = self.vm.get_global(&code.global);
        self.loaded = Some((code.name.clone(), f));
        Ok(f)
    }
}

impl Worker {
    /// The items this worker takes from `queue` (of `refs`, data of `input`), `code`'s function
    /// applied to each.
    pub fn run(&mut self, code: &Code, input: &Blocks, refs: &[Ref], queue: &Queue) -> Result<Out, String> {
        let s = self.session.get_or_insert_with(|| Session { vm: with_primitives(Vm::new()), seed: None, loaded: None });
        let f = s.load(code)?;
        let vm = &mut s.vm;
        let mut out = Out { blocks: Blocks::default(), done: Vec::new() };
        while let Some(i) = queue.take() {
            let r = vm.rooted(|vm, roots| {
                let x = data::decode(vm, roots, input, refs[i]);
                vm.call(f, &[x]).and_then(|v| data::encode(vm, &mut out.blocks, v.first().copied().unwrap_or(Value::NIL)))
            });
            let r = r.map_err(|e| {
                queue.fail(i);
                data::error(vm, &mut out.blocks, e)
            });
            out.done.push((i, r));
        }
        Ok(out)
    }

    /// The image of QuenchCode `src` compiled by the QuenchCode compiler as chunk `name`.
    pub fn image(&mut self, src: &str, name: &str) -> Result<Vec<u8>, String> {
        if self.bare.is_none() {
            let mut vm = with_primitives(Vm::bare());
            let qc = boot::pinned_compiler(&mut vm)?;
            self.bare = Some((vm, qc));
        }
        let (vm, qc) = self.bare.as_mut().expect("made above");
        super::compile::image_of(vm, *qc, src, name)
    }
}
