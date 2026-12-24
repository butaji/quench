use std::collections::HashMap;

use cranelift_codegen::Context;
use cranelift_codegen::RelocTarget;
use cranelift_codegen::binemit::Reloc;
use cranelift_codegen::control::ControlPlane;
use cranelift_codegen::ir::{ExternalName, Function};
use cranelift_codegen::isa::OwnedTargetIsa;
use super::pages::{Arena, FUNC_ALIGN, STUB, flush_icache, write_stubs, writing};

pub type FuncId = u32;

/// Runs WORK over XS on the processors, the ones with the most to do by SIZE first; the answers keep their order.
/// A thread is started only for GRAIN of SIZE or more, because starting one costs as much as a small function.
pub fn spread<X: Send, Y: Send>(xs: Vec<X>, grain: usize, size: impl Fn(&X) -> usize, work: impl Fn(X) -> Result<Y, String> + Sync) -> Result<Vec<Y>, String> {
    let most = xs.len().min(xs.iter().map(&size).sum::<usize>() / grain);
    let n = if most < 2 { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get()).min(most) };
    if n < 2 { return xs.into_iter().map(work).collect() }
    let mut left: Vec<_> = xs.into_iter().enumerate().collect();
    left.sort_by_key(|(_, x)| size(x));
    let left = std::sync::Mutex::new(left);
    let take = || left.lock().ok()?.pop();
    let run = || std::iter::from_fn(take).map(|(i, x)| Ok((i, work(x)?))).collect::<Result<Vec<_>, String>>();
    let parts = std::thread::scope(|s| {
        let others: Vec<_> = (1..n).map(|_| s.spawn(run)).collect();
        let own = run();
        others.into_iter().map(|p| p.join().map_err(|_| "clif: a compile thread panicked".to_string())?).chain([own]).collect::<Result<Vec<_>, _>>()
    })?;
    let mut done: Vec<_> = parts.into_iter().flatten().collect();
    done.sort_by_key(|(i, _)| *i);
    Ok(done.into_iter().map(|(_, y)| y).collect())
}

const KINDS: [Reloc; 6] = [Reloc::Abs8, Reloc::Abs4, Reloc::X86PCRel4, Reloc::X86CallPCRel4, Reloc::X86CallPLTRel4, Reloc::Arm64Call];

/// A function to compile. Its names say what its references and its source locations point at.
pub struct Built { pub id: FuncId, pub func: Function, pub names: Vec<&'static str>, file: Option<std::path::PathBuf> }

const FRAME: [u8; 4] = [0x55, 0x48, 0x89, 0xe5];
const UNFRAME: [u8; 4] = [0x48, 0x89, 0xec, 0x5d];
const NO_FRAME: [u8; 4] = [0x90; 4];

/// A function that calls nothing and keeps nothing on the stack needs no frame, but Cranelift makes one for each. Such a body is entered
/// behind the code that makes the frame, and each way out is moved over the code that drops it. A body whose ways out are not all found stays.
fn frameless(f: &Function, code: &mut [u8], relocs: &mut [(u32, Reloc, String, i64)]) {
    let ops: Vec<_> = f.layout.blocks().flat_map(|b| f.layout.block_insts(b)).map(|i| f.dfg.insts[i].opcode()).collect();
    let sub_rsp = code.get(4..7).is_some_and(|c| matches!(c, [0x48, 0x81 | 0x83, 0xec]));
    if !code.starts_with(&FRAME) || sub_rsp || f.signature.params.len() > 6 || ops.iter().any(|o| o.is_call() && !o.is_terminator()) { return }
    let way = |c: &[u8]| match c { [0xc3, ..] => 1, [0xff, 0xe0..=0xe7, ..] => 2, [0x41, 0xff, 0xe0..=0xe7, ..] => 3, [0xe9, ..] => 5, _ => 0 };
    let outs: Vec<_> = (0..code.len()).filter(|&i| code[i..].starts_with(&UNFRAME)).map(|i| (i, way(&code[i + 4..]))).collect();
    if outs.len() != ops.iter().filter(|o| o.is_return()).count() || outs.iter().any(|o| o.1 == 0) { return }
    for (i, n) in outs {
        code.copy_within(i + 4..i + 4 + n, i);
        for r in relocs.iter_mut().filter(|r| n == 5 && r.0 as usize == i + 5) { r.0 -= 4 }
    }
    code[..4].copy_from_slice(&NO_FRAME);
}

/// The operation OP of the LETth part of a function, for the map.
fn from(op: &str, part: i64) -> String { if part > 0 { format!("{op}#{part}") } else { op.to_string() } }

/// FILE is where the body of a function with this text is kept: see `Unit::kept`.
fn stored(isa: &dyn cranelift_codegen::isa::TargetIsa, ctx: &mut Context, names: &[&str], file: Option<&std::path::Path>) -> Result<Body, String> {
    ctx.compile(isa, &mut ControlPlane::default()).map_err(|e| format!("{}: {:?}", e.func.name, e.inner))?;
    let compiled = ctx.compiled_code().ok_or("a function without compiled code")?;
    let mut code = compiled.code_buffer().to_vec();
    let runs = compiled.buffer.get_srclocs_sorted().iter().map(|s| (s.start, s.loc.as_abs())).filter(|r| !r.1.is_default()).fold(Vec::<(u32, u32)>::new(), |mut v, (at, op)| { if v.last().is_none_or(|l| l.1 != op.bits()) { v.push((at, op.bits())) } v });
    let runs = runs.into_iter().map(|(at, k)| (at, from(names[(k & 0xffff) as usize], i64::from(k >> 16)))).collect();
    let mut relocs = Vec::new();
    for r in compiled.buffer.relocs() {
        let RelocTarget::ExternalName(ExternalName::User(reff)) = &r.target else {
            return Err(format!("{}: relocation target {:?} is not a unit function", ctx.func.name, r.target));
        };
        let n = ctx.func.params.user_named_funcs().get(*reff).ok_or_else(|| format!("{}: a reference to an unknown function or symbol", ctx.func.name))?;
        relocs.push((r.offset, r.kind, names[n.index as usize].to_string(), r.addend));
    }
    if compiled.buffer.frame_layout().is_some_and(|f| f.frame_to_fp_offset == 0) { frameless(&ctx.func, &mut code, &mut relocs) }
    let body = Body { code, relocs, runs };
    if let Some(file) = file {
        let _ = std::fs::create_dir_all(file.with_file_name("")).and_then(|()| {
            let new = file.with_extension(format!("{}-{:?}", std::process::id(), std::thread::current().id()));
            std::fs::write(&new, body.words()).and_then(|()| std::fs::rename(&new, file)).inspect_err(|_| { let _ = std::fs::remove_file(&new); })
        });
    }
    Ok(body)
}

/// A compiled function: its code, the names its relocations point at, and the op that made each run of code.
struct Body {
    code: Vec<u8>,
    relocs: Vec<(u32, Reloc, String, i64)>,
    runs: Vec<(u32, String)>,
}

impl Body {
    /// Two lines of text, the code's length and the relocations as OFFSET KIND ADDEND NAME, and the runs as AT OP; then the code.
    fn words(&self) -> Vec<u8> {
        let kind = |k: Reloc| KINDS.iter().position(|&x| x == k).unwrap_or(usize::MAX);
        let head: String = [format!("{} ", self.code.len())].into_iter().chain(self.relocs.iter().map(|r| format!("{} {} {} {} ", r.0, kind(r.1), r.3, r.2)).chain(["\n".into()]).chain(self.runs.iter().map(|r| format!("{} {} ", r.0, r.1)))).collect();
        format!("{head}\n").into_bytes().into_iter().chain(self.code.iter().copied()).collect()
    }

    fn read(b: &[u8]) -> Option<Body> {
        let mut parts = b.splitn(3, |&c| c == b'\n');
        let mut words = || Some(std::str::from_utf8(parts.next()?).ok()?.split_whitespace().collect::<Vec<_>>());
        let (relocs, runs) = (words()?, words()?);
        let (n, relocs) = relocs.split_first()?;
        let relocs = relocs.chunks_exact(4).map(|r| Some((r[0].parse().ok()?, *KINDS.get(r[1].parse::<usize>().ok()?)?, r[3].to_string(), r[2].parse().ok()?))).collect::<Option<_>>()?;
        let runs = runs.chunks_exact(2).map(|r| Some((r[0].parse().ok()?, r[1].to_string()))).collect::<Option<_>>()?;
        Some(Body { code: parts.next().filter(|c| c.len().to_string() == *n)?.to_vec(), relocs, runs })
    }
}

pub struct Unit {
    isa: [OwnedTargetIsa; 2],
    decls: Vec<String>,
    names: HashMap<String, FuncId>,
    shims: Vec<(&'static str, usize)>,
    bodies: Vec<Option<Body>>,
    keep: Option<std::path::PathBuf>,
    /// Whether the map of what each run of code does is wanted.
    pub mapped: bool,
}

pub struct Linked {
    addrs: Vec<usize>,
    pub runs: Vec<Vec<(usize, String)>>,
}

impl Linked {
    pub fn addr(&self, id: FuncId) -> usize { self.addrs[id as usize] }
}

impl Unit {
    pub fn new(isa: [OwnedTargetIsa; 2], shims: impl IntoIterator<Item = (&'static str, usize)>, keep: Option<std::path::PathBuf>, mapped: bool) -> Unit {
        Unit { isa, decls: Vec::new(), names: HashMap::new(), shims: shims.into_iter().collect(), bodies: Vec::new(), keep, mapped }
    }
    /// The file that keeps the body of a function with this text, if this unit keeps bodies.
    fn file(&self, text: &str) -> Option<std::path::PathBuf> {
        let dir = self.keep.as_ref()?;
        let key = (text, std::env::current_exe().and_then(std::fs::metadata).and_then(|m| m.modified()).ok());
        Some(dir.join(format!("{:016x}", std::hash::BuildHasher::hash_one(&std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default(), key))))
    }
    /// Takes the body kept for function ID, if one was compiled before; else its function is still to be built, and kept in FILE.
    pub fn kept(&mut self, id: FuncId, text: &str) -> Option<Built> {
        let file = self.file(text);
        self.bodies[id as usize] = file.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| Body::read(&b));
        self.bodies[id as usize].is_none().then_some(Built { id, func: Function::new(), names: Vec::new(), file })
    }
    /// Function ID as QC made it: its code, AT KIND ADDEND NAME for each place that names another, and AT OP for each run of code; NAME turns a number into a name.
    pub fn made(&mut self, id: FuncId, code: Vec<u8>, relocs: &[i64], runs: &[i64], name: impl Fn(i64) -> Result<&'static str, String>) -> Result<(), String> {
        let relocs = relocs.chunks_exact(4).map(|r| Ok((r[0] as u32, KINDS[r[1] as usize], name(r[3])?.to_string(), r[2]))).collect::<Result<_, String>>()?;
        let runs = runs.chunks_exact(2).map(|r| Ok((r[0] as u32, from(name(r[1] & 0xffff)?, r[1] >> 16)))).collect::<Result<_, String>>()?;
        self.bodies[id as usize] = Some(Body { code, relocs, runs });
        Ok(())
    }
    pub fn call_conv(&self) -> cranelift_codegen::isa::CallConv { self.isa[0].default_call_conv() }
    pub fn keeps(&self) -> bool { self.keep.is_some() }

    pub fn declare(&mut self, name: &str) -> FuncId {
        if let Some(&id) = self.names.get(name) { return id }
        let id = self.decls.len() as FuncId;
        self.decls.push(name.to_string());
        self.bodies.push(None);
        self.names.insert(name.to_string(), id);
        id
    }

    pub fn define_all(&mut self, funcs: Vec<Built>) -> Result<(), String> {
        // LICM moves every static address out of its loop, where it is spilled, so only a function with few is compiled with it.
        let isa = |f: &Function| &*self.isa[usize::from(f.global_values.len() <= 4)];
        let compile = |Built { id, func, names, file }: Built| Ok((id, stored(isa(&func), &mut Context::for_function(func), &names, file.as_deref())?));
        for (id, body) in spread(funcs, 200, |f| f.func.dfg.num_insts(), compile)? {
            self.bodies[id as usize] = Some(body);
        }
        Ok(())
    }

    /// The functions that FIRST names come first, in its order.
    pub fn link(self, mem: &mut Arena, data: &HashMap<String, usize>, first: &[String]) -> Result<Linked, String> {
        let rank: HashMap<&str, usize> = first.iter().map(|n| &**n).zip(0..).collect();
        let mut order: Vec<usize> = (0..self.bodies.len()).collect();
        order.sort_by_key(|&i| rank.get(&*self.decls[i]).copied().unwrap_or(usize::MAX));
        let (mut offs, mut size) = (vec![0usize; self.bodies.len()], STUB * self.shims.len());
        for (i, b) in order.into_iter().filter_map(|i| Some((i, self.bodies[i].as_ref()?))) {
            offs[i] = size.next_multiple_of(FUNC_ALIGN);
            size = offs[i] + b.code.len();
        }
        let base = mem.alloc(size).map_err(|e| format!("code: {e}"))?;
        let at = |name: &str| self.names.get(name).and_then(|&f| self.bodies[f as usize].as_ref().map(|b| base + offs[f as usize] + if b.code.starts_with(&NO_FRAME) { 4 } else { 0 })).or_else(|| self.shims.iter().position(|s| s.0 == name).map(|k| base + STUB * k)).or_else(|| data.get(name).copied()).unwrap_or(0);
        let runs: Vec<Vec<(usize, String)>> = self.bodies.iter().enumerate().map(|(i, b)| b.iter().flat_map(|b| &b.runs).map(|(r, op)| (base + offs[i] + *r as usize, op.clone())).collect()).collect();
        write_stubs(base, self.shims[..self.shims.len() - 1].iter().map(|s| s.1));
        writing(|| -> Result<(), String> {
            for (b, &off) in self.bodies.iter().zip(&offs) {
                let Some(b) = b else { continue };
                unsafe { std::ptr::copy_nonoverlapping(b.code.as_ptr(), (base + off) as *mut u8, b.code.len()) };
                for (offset, kind, name, addend) in &b.relocs {
                    let (site, to) = (base + off + *offset as usize, at(name));
                    if to == 0 { return Err(format!("no address for {name}")) }
                    // An odd address asks for the word there: a literal, which is placed before the code.
                    let what = to as i64 + addend;
                    let what = if what & 1 == 1 && *kind == Reloc::Abs8 { unsafe { ((what - 1) as *const i64).read() } } else { what };
                    apply(*kind, site, what as isize).map_err(|e| format!("relocation {kind:?} at {site:#x}: {e}"))?;
                }
            }
            Ok(())
        })?;
        flush_icache(base, size);
        Ok(Linked { addrs: self.decls.iter().map(|n| at(n)).collect(), runs })
    }
}

fn apply(kind: Reloc, site: usize, what: isize) -> Result<(), String> {
    let bytes: Vec<u8> = match kind {
        Reloc::Abs8 => (what as u64).to_le_bytes().to_vec(),
        Reloc::Abs4 => u32::try_from(what).map_err(|e| e.to_string())?.to_le_bytes().to_vec(),
        Reloc::X86PCRel4 | Reloc::X86CallPCRel4 | Reloc::X86CallPLTRel4 => i32::try_from(what - site as isize).map_err(|e| e.to_string())?.to_le_bytes().to_vec(),
        Reloc::Arm64Call => {
            let diff = (what - site as isize) >> 2;
            if diff >> 25 != -1 && diff >> 25 != 0 {
                return Err("an aarch64 call out of range".into());
            }
            let inst = unsafe { (site as *const u32).read_unaligned() };
            (inst | ((diff as u32) & ((1 << 26) - 1))).to_le_bytes().to_vec()
        }
        other => return Err(format!("unsupported relocation {other:?}")),
    };
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), site as *mut u8, bytes.len()) };
    Ok(())
}
