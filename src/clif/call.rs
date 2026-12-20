//! Primitive uses: a call through the shim's address, and what each kind does with the result.

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{AbiParam, Block, InstBuilder, Value, types};

use crate::clif::cx::{Arm, Choice, Cx, Entry, Env, Frame, MAX_VERSIONS, Reg, WORD, held};
use crate::clif::jit::{HANDLER_PARAMS, handler_sig};
use crate::clif::live::may_point;
use crate::op::model::Kind;
use crate::clif::R;
use crate::block::Ref;
use crate::vm::abi::{Callee, Return, ERR};

/// A block a dispatch to a choice fills after its branch: a branch on a choice's condition, or the
/// tail call to a continuation that is no region cell.
enum Route {
    Branch(Value, Block, Block),
    Tail(u64),
    /// A choice's value no longer recorded: its continuation is read off at run time.
    Dyn(Value),
    /// A version entered once the frame is brought to its (`Cx::version`).
    Fixed(Block, Fix),
}

/// What a path does to the frame before it enters a version (`Cx::version`): write back registers
/// it holds dirty that the version does not, and load the ones the version holds that it does not.
#[derive(Default)]
pub struct Fix {
    flush: Vec<usize>,
    load: Vec<usize>,
    /// The registers the version holds raw (`Frame::raw`), and all it holds.
    raw: std::collections::BTreeMap<usize, crate::clif::cx::Kind>,
    held: std::collections::BTreeSet<usize>,
}

/// A call's result: the returned word (the value of a word shim, else the code) and the payload.
pub struct Ret {
    pub word: Value,
    pub coded: Option<(Value, Value)>,
}

impl Callee {
    pub(crate) fn signature(self) -> cranelift_codegen::ir::Signature {
        let mut sig = cranelift_codegen::ir::Signature::new(cranelift_codegen::isa::CallConv::PreserveNone);
        sig.params = vec![AbiParam::new(types::I64); self.nargs];
        match self.result {
            Return::Effect => {}
            Return::Word => sig.returns.push(AbiParam::new(types::I64)),
            // The tag and the payload, in two registers.
            Return::Coded => sig.returns.extend([AbiParam::new(types::I64), AbiParam::new(types::I64)]),
        }
        sig
    }
}

impl Cx<'_, '_> {
    /// A prim's kind and its shim's name.
    pub fn callee(&self, name: Ref) -> R<(Kind, String)> {
        let name = self.prog.sym(name)?;
        let p = self.prog.prims.get(name).ok_or_else(|| format!("{}: no prim {name}", self.op))?;
        Ok((p.kind, name.to_string()))
    }

    /// An operand: a leaf, an atom, or a nested value prim called first.
    pub fn operand(&mut self, a: Ref) -> R<Value> {
        let p = self.prog;
        if p.head(a) != Some("prim") {
            return self.expr(a);
        }
        let items = p.list(a)?;
        let (kind, name) = self.callee(items[1])?;
        if !matches!(kind, Kind::Val | Kind::Test) {
            return Err(format!("{}: a nested prim is a value or a test, got {}", self.op, p.text(a)));
        }
        Ok(self.call(&name, &items[2..])?.word)
    }

    pub fn call(&mut self, name: &str, args: &[Ref]) -> R<Ret> {
        self.emit_call(name, args)?.ok_or_else(|| format!("{}: effect {name} used as a value", self.op))
    }

    fn shim(&self, name: &str, inputs: usize) -> R<Callee> {
        let callee = self.host.callee(name).ok_or_else(|| format!("{}: prim {name} is not callable", self.op))?;
        if callee.nargs != inputs {
            return Err(format!("{}: prim {name} expects {} inputs, got {inputs}", self.op, callee.nargs));
        }
        Ok(*callee)
    }

    fn emit_call(&mut self, name: &str, args: &[Ref]) -> R<Option<Ret>> {
        let callee = self.shim(name, args.len())?;
        let coded = callee.result == Return::Coded;
        self.restart()?;
        if self.path.dead {
            let zero = self.iconst(0);
            return Ok((callee.result != Return::Effect).then_some(Ret { word: zero, coded: coded.then_some((zero, zero)) }));
        }
        self.path.wrote = true;
        // A call writes registers and tables only through a pointer it is given (the frame, a
        // register, VM): nothing else it leaves is known. A shim with none reads its words only.
        let points = args.iter().any(|&a| may_point(self.host, self.prog, a));
        // Code given the VM alone writes no register (`live::Walk::vm_reads`) unless an upvalue may
        // point into the frame: the registers' kinds and words stand, a table's shape may not.
        let frame = self.region.is_none_or(|r| r.live.captures) || args.iter().any(|&a| may_point(self.host, self.prog, a) && self.prog.b.sym(a) != Some("vm"));
        if points {
            if frame { self.known.wrote() } else { self.known.wrote_heap() }
        }
        let mut vals = Vec::with_capacity(args.len() + 1);
        for &a in args {
            let v = self.operand(a)?;
            // A float word passed as a word: its bits move out of the float register. (An int's
            // box is counted where live code reads it: `Cx::count_at`.)
            if self.known.unboxed.get(&v).is_some_and(|&f| self.b.func.dfg.value_type(f) == types::F64) {
                self.count(|c| &mut c.rep);
            }
            vals.push(v);
        }
        // It reads the frame from memory, and may write it.
        if points {
            self.flush();
            if frame {
                self.invalidate();
                // A frame pointer reaches its register and the ones above it.
                for &a in args {
                    if may_point(self.host, self.prog, a) && self.prog.b.sym(a) != Some("vm") {
                        self.path.wrote_from = self.path.wrote_from.min(self.lowest(a));
                    }
                }
            }
        }
        let fref = self.callee_ref(callee)?;
        let call = self.b.ins().call(fref, &vals);
        let results = self.b.inst_results(call).to_vec();
        let Some(&word) = results.first() else { return Ok(None) };
        // A coded result's payload is its value, and its second word the running frame's base: a
        // frame prim (`Next`) pushed that frame, so its base is the record's.
        let coded = coded.then(|| {
            let ci = self.load(self.vm, self.host.layout.vm_ci);
            (results[1], self.load(ci, self.host.layout.ci_base))
        });
        Ok(Some(Ret { word, coded }))
    }

    /// Branches on `word == code`: to `then` when it holds.
    pub fn branch_eq(&mut self, word: Value, code: i64, then: cranelift_codegen::ir::Block, other: cranelift_codegen::ir::Block) {
        let differs = self.b.ins().icmp_imm_s(IntCC::NotEqual, word, code);
        self.b.ins().brif(differs, other, &[], then, &[]);
    }

    /// Branches on a word: nonzero to `then`. The branch names `other` first: lowering lays out
    /// a branch's last target first, so `then`, the path on which the guard held, falls through.
    pub fn branch_nz(&mut self, word: Value, then: cranelift_codegen::ir::Block, other: cranelift_codegen::ir::Block) {
        let zero = self.b.ins().icmp_imm_s(IntCC::Equal, word, 0);
        self.b.ins().brif(zero, other, &[], then, &[]);
    }

    /// Ends the handler with `Status::Error` when the call's code is `ERR`, else continues.
    pub fn check_err(&mut self, code: Value) {
        let (fail, go) = (self.b.create_block(), self.b.create_block());
        self.b.set_cold_block(fail);
        self.branch_eq(code, ERR as i64, fail, go);
        self.b.switch_to_block(fail);
        let frame = self.known.frame.clone();
        self.flush_exit();
        let status = self.b.ins().iconst(types::I8, self.host.error);
        self.b.ins().return_(&[status]);
        self.known.frame = frame;
        self.b.switch_to_block(go);
    }

    /// `vm.save(next)`: the running frame resumes at the next cell.
    pub fn save_resume(&mut self) {
        let next = self.cell_addr(self.words);
        let ci = self.load(self.vm, self.host.layout.vm_ci);
        self.store(next, ci, self.host.layout.ci_pc);
    }

    /// The whole of a `prim` statement of kinds that do not guard.
    pub fn prim(&mut self, items: &[Ref], saved: bool) -> R<(bool, bool)> {
        let (kind, name) = self.callee(items[0])?;
        let args = &items[1..];
        match kind {
            Kind::Val => {
                let r = self.call(&name, &args[1..])?;
                let (code, w0, w1) = self.triple(&r);
                self.store_dst(args[0], code, w0, w1)?;
                Ok((false, saved))
            }
            Kind::Act | Kind::Sync => {
                let saved = if kind == Kind::Sync && !saved { self.save_resume(); true } else { saved };
                if self.emit_call(&name, args)?.is_some() {
                    return Err(format!("{}: value prim {name} used as an effect", self.op));
                }
                Ok((false, saved))
            }
            Kind::Frame if name == "run" && self.region.is_some() => {
                self.compose(&name)?;
                Ok((false, true))
            }
            Kind::Try | Kind::Frame => {
                if kind == Kind::Try && !saved {
                    self.save_resume();
                }
                let r = self.call(&name, &args[1..])?;
                self.check_err(r.word);
                let (code, w0, w1) = self.triple(&r);
                self.store_dst(args[0], code, w0, w1)?;
                Ok((false, true))
            }
            Kind::TryAct => {
                if !saved {
                    self.save_resume();
                }
                let r = self.call(&name, args)?;
                self.check_err(r.word);
                Ok((false, true))
            }
            Kind::End => self.end(&name, args).map(|()| (true, saved)),
            Kind::Opt | Kind::Refine | Kind::Test => Err(format!("{}: guard {name} outside if", self.op)),
        }
    }

    /// `run` in a region: the call's composition. The callee's chain (the frame just pushed) is
    /// called natively and returns here when its frame returns; the path goes on with what it knew
    /// of the registers below the callee's slot, which the callee cannot write (no upvalue reaches
    /// them: the function makes no closures). Memory holds what the callee and the collector may
    /// read first: the arguments and every register that may hold a pointer (a raw float or int
    /// holds none). Past the native stack's floor the `run` prim runs it, on the next segment.
    fn compose(&mut self, run: &str) -> R<()> {
        self.restart()?;
        if self.path.dead {
            return Ok(());
        }
        self.path.wrote = true;
        let a = self.host.layout.a;
        let a = self.read_field(a.offset, a.bytes, false);
        let a = self.constant(a).ok_or_else(|| format!("{}: a call's slot is a constant of the cell", self.op))? as usize;
        let captures = self.region.is_some_and(|r| r.live.captures);
        let flush: Vec<usize> = self.known.frame.dirty.iter().copied().filter(|&r| captures || r >= a || !self.known.frame.raw.contains_key(&r)).collect();
        // The edge to the callee: the frame's materialization for the code that runs next.
        self.write_regs(&flush, |c| &mut c.edge);
        let ci = self.load(self.vm, self.host.layout.vm_ci);
        let (pc, base) = (self.load(ci, self.host.layout.ci_pc), self.load(ci, self.host.layout.ci_base));
        let (deep, call, go) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.set_cold_block(deep);
        let sp = self.b.ins().get_stack_pointer(types::I64);
        let floor = self.load(self.vm, self.host.layout.vm_floor);
        let low = self.b.ins().icmp(IntCC::UnsignedLessThan, sp, floor);
        self.b.ins().brif(low, deep, &[], call, &[]);
        // Past the floor: the prim runs the chain on the next stack segment.
        self.b.switch_to_block(deep);
        let callee = self.shim(run, 1)?;
        if callee.result != Return::Coded {
            return Err(format!("{}: {run} must return a code", self.op));
        }
        let fref = self.callee_ref(callee)?;
        let r = self.b.ins().call(fref, &[self.vm]);
        let code = self.b.inst_results(r)[0];
        self.check_err(code);
        self.b.ins().jump(go, &[]);
        self.b.switch_to_block(call);
        let handler = self.load(pc, 0);
        let status = self.b.ins().call_indirect(self.handler_sig, handler, &[self.vm, pc, base]);
        let status = self.b.inst_results(status)[0];
        let (fail, ok) = (self.b.create_block(), self.b.create_block());
        self.b.set_cold_block(fail);
        let done = self.b.ins().icmp_imm_s(IntCC::Equal, status, self.host.done);
        self.b.ins().brif(done, ok, &[], fail, &[]);
        self.b.switch_to_block(fail);
        self.b.ins().return_(&[status]);
        self.b.switch_to_block(ok);
        self.b.ins().jump(go, &[]);
        self.b.switch_to_block(go);
        // The callee wrote its slot and every register above; a table may have changed shape.
        let k = &mut self.known;
        if captures {
            k.frame.cached.clear();
            k.frame.raw.clear();
            k.env.clear();
            k.holds.clear();
        } else {
            k.frame.cached.retain(|&r| r < a);
            k.frame.raw.retain(|&r, _| r < a);
            // A register below `a` the path did not write keeps the kind its version entered with.
            let (path, mut env) = (&self.path, crate::clif::cx::kinds_of(std::mem::take(&mut k.env)));
            for (&r, &kind) in &path.entry {
                if r < a && r < path.wrote_from && !path.written.contains(r) {
                    env.entry(r).or_insert(kind);
                }
            }
            k.env = crate::clif::cx::kinds_of(env).into_iter().filter(|&(r, _)| r < a).collect();
            k.holds.retain(|&r, _| r < a);
        }
        k.shapes.clear();
        Ok(())
    }

    /// The lowest register a pointer argument reaches: its `(p X)` register, else the frame's start.
    fn lowest(&mut self, e: Ref) -> usize {
        match self.prog.b.list(e) {
            Some(items) if self.prog.b.sym(items[0]) == Some("p") => self.reg_index(items).unwrap_or(0),
            _ => 0,
        }
    }

    /// The code, first and second payload words of a result (a word shim's value is its first).
    fn triple(&mut self, r: &Ret) -> (Value, Value, Value) {
        match r.coded {
            Some((w0, w1)) => (r.word, w0, w1),
            None => {
                let zero = self.iconst(0);
                (zero, r.word, zero)
            }
        }
    }

    /// `goto PC`, `enter NEXT`, `done`, and `leave` (the frame returned).
    fn end(&mut self, name: &str, args: &[Ref]) -> R<()> {
        match name {
            // The frame has returned: its dirty registers are never read again.
            "leave" => {
                self.known.frame.dirty.clear();
                return self.end("done", args);
            }
            "goto" => {
                let pc = self.operand(args[0])?;
                self.dispatch(pc, self.base);
            }
            "enter" => {
                let items = self.prog.list(args[0])?;
                let (pc, base) = (self.leaf(items)?, self.temp_w1(items)?);
                self.dispatch(pc, base);
            }
            "done" => {
                self.flush_exit();
                let status = self.b.ins().iconst(types::I8, self.host.done);
                self.b.ins().return_(&[status]);
            }
            other => return Err(format!("{}: unknown end {other}", self.op)),
        }
        Ok(())
    }

    /// The second payload word of the temporary `(t N)`: the base of a (pc, base) pair.
    fn temp_w1(&mut self, items: &[Ref]) -> R<Value> {
        let n = self.prog.int(items[1])?;
        Ok(self.temp_read(n, 2))
    }

    /// Continues at the cell `pc`: its handler is the cell's first word. In region mode a constant
    /// pc of the region, with the region's base, is a jump to its block.
    pub fn dispatch(&mut self, pc: Value, base: Value) {
        if let Some(to) = self.region_block(pc, base) {
            self.jump_version(to);
            return;
        }
        if base == self.base && let Some(addr) = self.constant(pc) && self.enter_held(addr as u64, base) {
            return;
        }
        if self.region.is_some()
            && base == self.base
            && let Some(ch) = self.known.choices.get(&pc).copied()
        {
            self.dispatch_choice(ch, base);
            return;
        }
        self.tail_call(pc, base);
    }

    /// The tail call of the handler at `pc`: the cell's first word, which a region's switch takes.
    fn tail_call(&mut self, pc: Value, base: Value) {
        self.flush_exit();
        let handler = self.load(pc, 0);
        self.b.ins().return_call_indirect(self.handler_sig, handler, &[self.vm, pc, base]);
    }

    /// A dispatch to a choice (region mode): a branch on its condition to the chosen arm's version.
    /// The branch ends this block; the blocks of arms that are no region cell's version are filled
    /// after it, each with its tail call.
    fn dispatch_choice(&mut self, ch: Choice, base: Value) {
        let mut jobs = Vec::new();
        let at = self.known.frame.clone();
        let then = self.route_arm(ch.then, &mut jobs);
        let other = self.route_arm(ch.other, &mut jobs);
        self.b.ins().brif(ch.cond, then, &[], other, &[]);
        for (block, job) in jobs {
            self.b.switch_to_block(block);
            self.known.frame = at.clone();
            match job {
                Route::Branch(cond, then, other) => {
                    self.b.ins().brif(cond, then, &[], other, &[]);
                }
                Route::Tail(addr) => {
                    if !self.enter_held(addr, base) {
                        let pc = self.iconst(addr as i64);
                        self.tail_call(pc, base);
                    }
                }
                Route::Dyn(pc) => self.tail_call(pc, base),
                Route::Fixed(to, fix) => {
                    self.fix(&fix);
                    self.b.ins().jump(to, &[]);
                }
            }
        }
    }

    /// The Block that continues at `arm`: a region cell's version, or a block of `jobs` to fill.
    fn route_arm(&mut self, arm: Arm, jobs: &mut Vec<(Block, Route)>) -> Block {
        match arm {
            Arm::Addr(addr) => match self.version(addr) {
                Some((to, fix)) => {
                    let block = self.b.create_block();
                    jobs.push((block, Route::Fixed(to, fix)));
                    block
                }
                None => {
                    let block = self.b.create_block();
                    jobs.push((block, Route::Tail(addr)));
                    block
                }
            },
            Arm::Choice(v) => {
                let Some(ch) = self.known.choices.get(&v).copied() else {
                    let block = self.b.create_block();
                    jobs.push((block, Route::Dyn(v)));
                    return block;
                };
                let then = self.route_arm(ch.then, jobs);
                let other = self.route_arm(ch.other, jobs);
                let block = self.b.create_block();
                jobs.push((block, Route::Branch(ch.cond, then, other)));
                block
            }
        }
    }

    /// Continues at the next cell: its handler is read off this cell's pc before the pc moves, so
    /// the new pc takes the old one's register.
    pub fn dispatch_next(&mut self) {
        if self.region.is_some()
            && let Some(to) = self.version(self.region_addr(self.words))
        {
            self.jump_version(to);
            return;
        }
        if self.region.is_some() && self.enter_held(self.region_addr(self.words), self.base) {
            return;
        }
        self.flush_exit();
        let next = self.cell_addr(self.words);
        let handler = self.word_at(self.words);
        self.b.ins().return_call_indirect(self.handler_sig, handler, &[self.vm, next, self.base]);
    }

    /// Continues at the region's revertible cell `addr` (region mode, the region's base): its own
    /// Block while its handler word is still the region's (no revert or variant since), else its
    /// handler. False when `addr` is no such cell; nothing is printed then.
    fn enter_held(&mut self, addr: u64, base: Value) -> bool {
        let Some(r) = self.region else { return false };
        let own = {
            let v = r.versions.borrow();
            if v.made.contains_key(&addr) {
                return false;
            }
            match v.blocks.get(&(addr, (Env::new(), Frame::default()))) {
                Some(&b) => b,
                None => return false,
            }
        };
        self.flush_exit();
        let fref = match self.shim_refs.get("#region") {
            Some(&f) => f,
            None => {
                let f = self.module.func_ref(r.entry, self.b.func);
                self.shim_refs.insert("#region".to_string(), f);
                f
            }
        };
        let pc = self.iconst(addr as i64);
        let handler = self.load(pc, 0);
        let region = self.b.ins().func_addr(types::I64, fref);
        let held = self.b.ins().icmp(IntCC::Equal, handler, region);
        let away = self.b.create_block();
        self.b.ins().brif(held, own, &[], away, &[]);
        self.b.switch_to_block(away);
        self.b.ins().return_call_indirect(self.handler_sig, handler, &[self.vm, pc, base]);
        true
    }

    /// The address of the cell `words` on from this one (region mode).
    fn region_addr(&self, words: usize) -> u64 {
        self.region.map_or(0, |r| r.addr + words as u64 * WORD as u64)
    }

    /// The Block of the region's cell at `pc`, entered with this path's kinds, when `pc` is one of
    /// the region's cells and the dispatch keeps this cell's `base`.
    fn region_block(&mut self, pc: Value, base: Value) -> Option<(Block, Fix)> {
        self.region?;
        if base != self.base {
            return None;
        }
        let addr = self.constant(pc)? as u64;
        self.version(addr)
    }

    /// Jumps to a version (`version`), the frame brought to the version's first.
    fn jump_version(&mut self, (to, fix): (Block, Fix)) {
        self.fix(&fix);
        self.b.ins().jump(to, &[]);
    }

    /// The Block of the region's cell at `addr` for the kinds and frame the path holds now: the
    /// most specific version made that the path's facts entail (every kind it assumes the path
    /// proves, every register it holds raw one of that kind; a version assuming nothing only past
    /// `MAX_VERSIONS`), else one made on first use, or past the cap the cell's own Block (which
    /// assumes no kinds and reads every register from memory).
    pub fn version(&mut self, addr: u64) -> Option<(Block, Fix)> {
        let r = self.region?;
        let mut v = r.versions.borrow_mut();
        let made = *v.made.get(&addr)?;
        // The kinds and Variables of the registers live at the cell's entry: the others never
        // matter here. Every dirty register stays: memory is written from its Variable later.
        let live = r.live.kinds.get(&addr);
        let is_live = |k: usize| live.is_none_or(|l| l.contains(k));
        let mut env: Env = self.known.env.iter().filter(|&(&k, _)| is_live(k)).map(|(&k, &kind)| (k, kind)).collect();
        let arrived = if self.path.outside { &mut v.outside } else { &mut v.arrived };
        let met = match arrived.get(&addr) {
            Some(m) => crate::clif::cx::meet(m, &env),
            None => env.clone(),
        };
        arrived.insert(addr, met);
        // A cell no path reached in the last print keeps what this one brings.
        if let Some(all) = v.agreed.as_ref().and_then(|a| a.get(&addr)) {
            env = crate::clif::cx::meet(&env, all);
        }
        // The frame a version of the cell holds is the cell's own, whatever the path (`cx::held`).
        // A path loads what it lacks of it and writes back a dirty register the region's code does
        // not name (a raw store's); one nothing reads again is dropped.
        let mut frame = held(r.live, addr);
        // A register the version knows is a float is held as its f64 (`Cx::reg_write`).
        frame.raw = frame.cached.iter().filter_map(|&r| match env.get(&r) {
            Some(&Reg::Kind(crate::clif::cx::Kind::Float)) => Some((r, crate::clif::cx::Kind::Float)),
            _ => None,
        }).collect();
        let alive = r.live.frame.get(&addr);
        let flush: Vec<usize> = self.known.frame.dirty.iter().copied().filter(|&k| alive.is_none_or(|l| l.contains(k)) && !frame.dirty.contains(&k)).collect();
        let load: Vec<usize> = frame.cached.difference(&self.known.frame.cached).copied().collect();
        let fix = Fix { flush, load, raw: frame.raw.clone(), held: frame.cached.clone() };
        let entry = (env, frame.clone());
        if let Some(&b) = v.blocks.get(&(addr, entry.clone())) {
            return Some((b, fix));
        }
        {
            let entails = |(e, f): &Entry| {
                f.cached == frame.cached
                    && e.iter().all(|(k, kind)| self.known.env.get(k) == Some(kind))
                    && f.raw.iter().all(|(k, &kind)| self.known.env.get(k) == Some(&Reg::Kind(kind)))
            };
            let best = v.blocks.iter().filter(|((a, e), _)| *a == addr && (made >= MAX_VERSIONS || !e.0.is_empty()) && entails(e)).max_by(|((_, x), _), ((_, y), _)| (x.0.len(), &x.0, &x.1.raw).cmp(&(y.0.len(), &y.0, &y.1.raw)));
            if let Some(((_, (_, f)), &b)) = best {
                return Some((b, Fix { raw: f.raw.clone(), ..fix }));
            }
        }
        if made >= MAX_VERSIONS {
            // None made yet: the cell's own Block, assuming no kinds (a cell not entered from
            // outside gets it only here).
            let own = Frame { raw: Default::default(), ..frame };
            let fix = Fix { raw: Default::default(), ..fix };
            let b = self.b.create_block();
            if self.path.outside {
                v.outside_made.insert(b);
            }
            v.blocks.insert((addr, (Env::new(), own.clone())), b);
            v.pending.push((addr, (Env::new(), own), b));
            return Some((b, fix));
        }
        let b = self.b.create_block();
        if self.path.outside {
            v.outside_made.insert(b);
        }
        v.blocks.insert((addr, entry.clone()), b);
        *v.made.entry(addr).or_insert(0) += 1;
        v.pending.push((addr, entry, b));
        Some((b, fix))
    }

    /// Brings the frame to a version's (`Fix`) on the path about to jump to it.
    fn fix(&mut self, fix: &Fix) {
        self.write_regs(&fix.flush, |c| &mut c.store);
        for &r in &fix.load {
            self.reg_read(r);
        }
        self.fit_raw(&fix.raw, &fix.held);
    }

    fn callee_ref(&mut self, callee: Callee) -> R<cranelift_codegen::ir::FuncRef> {
        let name = callee.name;
        if let Some(&f) = self.shim_refs.get(name) {
            return Ok(f);
        }
        let sig = callee.signature();
        let id = self.module.declare_shim(&format!("ql_prim_{name}"), &sig)?;
        let f = self.module.func_ref(id, self.b.func);
        self.shim_refs.insert(name.to_string(), f);
        Ok(f)
    }

    /// Off the hot path and before any write, restarts the op in its `_full` copy: the code after
    /// it is dead.
    fn restart(&mut self) -> R<()> {
        let path = &self.path;
        if path.dead || path.wrote || path.failed == 0 {
            return Ok(());
        }
        let Some(body) = path.restart.clone() else { return Ok(()) };
        let name = match self.region {
            Some(_) => format!("{}#full", self.op),
            None => format!("{}_full", self.op),
        };
        self.jump_to(&name)?;
        if !std::mem::replace(&mut self.path.named, true) {
            self.colds.push(crate::clif::form::Cold { name, body });
        }
        let dead = self.b.create_block();
        self.b.switch_to_block(dead);
        self.path.dead = true;
        Ok(())
    }

    /// Leaves the region for the op's `_full` copy, the handler's code.
    pub fn leave_full(&mut self, body: &[Ref]) -> R<bool> {
        let name = format!("{}#full", self.op);
        self.jump_to(&name)?;
        if !std::mem::replace(&mut self.path.named, true) {
            self.colds.push(crate::clif::form::Cold { name, body: body.to_vec() });
        }
        Ok(true)
    }

    /// The edge into the region at cell `addr` (its own Block, entered from outside): proves once
    /// the kinds every path inside the region agrees on there (`Versions::agreed`), then goes on in
    /// the version of those kinds. Where a register is not of its kind, the op runs in its `_full`
    /// copy, as an entry knowing nothing. False when no path inside agrees on a kind.
    pub fn enter_proved(&mut self, addr: u64, body: &[Ref]) -> R<bool> {
        let Some(r) = self.region else { return Ok(false) };
        let kinds = r.versions.borrow().agreed.as_ref().and_then(|a| a.get(&addr).cloned()).unwrap_or_default();
        if kinds.is_empty() || !r.versions.borrow().made.contains_key(&addr) {
            return Ok(false);
        }
        let name = format!("{}#full", self.op);
        for (&reg, &kind) in &kinds {
            let w = self.reg_read(reg);
            let tag = self.b.ins().ushr_imm_s(w, crate::value::PAYLOAD_BITS as i64);
            let ok = match kind {
                Reg::Kind(crate::clif::cx::Kind::Int) => self.b.ins().icmp_imm_s(IntCC::Equal, tag, crate::value::TAG_INT as i64),
                Reg::Kind(crate::clif::cx::Kind::Float) => self.b.ins().icmp_imm_s(IntCC::UnsignedLessThan, tag, crate::value::TAG_MIN as i64),
                Reg::Tag(t) => self.b.ins().icmp_imm_s(IntCC::Equal, tag, t as i64),
                Reg::Func(f) => self.b.ins().icmp_imm_s(IntCC::Equal, w, f as i64),
                Reg::Table(shape) => {
                    let is = self.b.ins().icmp_imm_s(IntCC::Equal, tag, crate::value::TAG_TABLE as i64);
                    let (on, no) = (self.b.create_block(), self.b.create_block());
                    self.b.ins().brif(is, on, &[], no, &[]);
                    self.b.switch_to_block(no);
                    self.jump_to(&name)?;
                    self.b.switch_to_block(on);
                    self.count(|c| &mut c.tag);
                    let tp = self.b.ins().band_imm_s(w, crate::value::PAYLOAD_MASK as i64);
                    let sh = self.load(tp, crate::heap::table::layout::SHAPE as i32);
                    self.count(|c| &mut c.shape);
                    self.b.ins().icmp_imm_s(IntCC::Equal, sh, shape as i64)
                }
            };
            if !matches!(kind, Reg::Table(_)) {
                self.count(|c| &mut c.tag);
            }
            let (on, no) = (self.b.create_block(), self.b.create_block());
            self.b.ins().brif(ok, on, &[], no, &[]);
            self.b.switch_to_block(no);
            self.jump_to(&name)?;
            self.b.switch_to_block(on);
            self.known.env.insert(reg, kind);
        }
        if !std::mem::replace(&mut self.path.named, true) {
            self.colds.push(crate::clif::form::Cold { name, body: body.to_vec() });
        }
        // Proved, the path knows what the paths inside agree on: it is one of them.
        self.path.outside = false;
        let to = self.version(addr).ok_or("an entry cell has versions")?;
        self.jump_version(to);
        Ok(true)
    }

    /// Tail-calls the cold handler `name` of this op, declaring it on first use. The block that
    /// does is cold too: laid out after the hot path, which falls through.
    pub fn jump_to(&mut self, name: &str) -> R<()> {
        if let Some(block) = self.b.current_block() {
            self.b.set_cold_block(block);
        }
        self.flush_exit();
        let sig = handler_sig(self.module, HANDLER_PARAMS);
        let id = self.module.declare(&format!("h_{name}"), &sig);
        self.declared.push((name.to_string(), id));
        let f = self.module.func_ref(id, self.b.func);
        self.b.ins().return_call(f, &[self.vm, self.pc, self.base]);
        Ok(())
    }
}

#[test]
fn primitive_signatures_match_rust_entries() {
    let table = crate::vm::ops::callees::table();
    for (name, inputs, outputs) in [
        ("collect", 1, 0),
        ("close-rt", 2, 0),
        ("set-list", 5, 0),
        ("str-get", 2, 1),
        ("run", 1, 2), // VM, and the tag and payload
    ] {
        let sig = table.iter().find(|c| c.name == name).expect("callable primitive").signature();
        assert_eq!(sig.call_conv, cranelift_codegen::isa::CallConv::PreserveNone);
        assert_eq!(sig.params, vec![AbiParam::new(types::I64); inputs], "{name}");
        assert_eq!(sig.returns, vec![AbiParam::new(types::I64); outputs], "{name}");
    }
}
