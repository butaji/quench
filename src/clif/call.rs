//! Primitive uses: a call through the shim's address, and what each kind does with the result.

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{AbiParam, Block, InstBuilder, Value, types};
use cranelift_module::{Linkage, Module};

use crate::clif::cx::{Arm, Choice, Cx, Env, MAX_VERSIONS, SLOT_W1, WORD};
use crate::clif::jit::{HANDLER_PARAMS, handler_sig};
use crate::clif::live::may_point;
use crate::clif::model::Kind;
use crate::clif::R;
use crate::block::Ref;

/// A block a dispatch to a choice fills after its branch: a branch on a choice's condition, or the
/// tail call to a continuation that is no region cell.
enum Route {
    Branch(Value, Block, Block),
    Tail(u64),
    /// A choice's value no longer recorded: its continuation is read off at run time.
    Dyn(Value),
    /// A region cell version expecting block-parameter values for `passed` registers.
    Version(Block, Vec<usize>),
}

/// A call's result: the returned word (the value of a word shim, else the code) and the payload.
pub struct Ret {
    pub word: Value,
    pub coded: Option<(Value, Value)>,
}

/// The result codes of a coded shim (`vm/wire.rs`).
pub const SOME: i64 = 1;
pub const ERR: i64 = 2;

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

    /// `name(args...)` through its direct shim symbol; a coded result's payload is read from the slot.
    pub fn call(&mut self, name: &str, args: &[Ref]) -> R<Ret> {
        let shim = self.host.shim(name).ok_or_else(|| format!("{}: prim {name} has no shim", self.op))?;
        let coded = shim.coded;
        self.restart()?;
        if self.path.dead {
            let zero = self.iconst(0);
            return Ok(Ret { word: zero, coded: coded.then_some((zero, zero)) });
        }
        self.path.wrote = true;
        // A call writes registers and tables only through a pointer it is given (the frame, a
        // register, VM): nothing else it leaves is known. A shim with none reads its words only.
        if args.iter().any(|&a| may_point(self.host, self.prog, a)) {
            self.flush_dirty();
            self.known.wrote();
        }
        let mut vals = Vec::with_capacity(args.len() + 1);
        vals.push(self.slot_addr());
        for &a in args {
            vals.push(self.operand(a)?);
        }
        let fref = self.shim_ref(name, vals.len())?;
        let call = self.b.ins().call(fref, &vals);
        let word = self.b.inst_results(call)[0];
        let coded = coded.then(|| {
            let slot = self.slot_addr();
            (self.load(slot, 0), self.load(slot, SLOT_W1))
        });
        Ok(Ret { word, coded })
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
        self.branch_eq(code, ERR, fail, go);
        self.b.switch_to_block(fail);
        let status = self.b.ins().iconst(types::I8, self.host.error);
        self.b.ins().return_(&[status]);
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
                self.call(&name, args)?;
                Ok((false, saved))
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

    /// `goto PC`, `enter NEXT` and `done`.
    fn end(&mut self, name: &str, args: &[Ref]) -> R<()> {
        match name {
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
                self.flush_dirty();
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
    /// Jumps to region cell version `to`, passing live known-kind/shape registers in `passed` as
    /// Cranelift block arguments and flushing only other live dirty registers to `base[r]`.
    fn jump_version(&mut self, to: Block, passed: &[usize], vlive: Option<&crate::clif::live::Regs>) {
        let mut args = Vec::with_capacity(passed.len());
        for &r in passed {
            let v = match self.known.holds.get(&r).copied() {
                Some(v) => v,
                None => self.load(self.base, r as i32 * WORD as i32),
            };
            args.push(cranelift_codegen::ir::BlockArg::Value(v));
        }
        for r in std::mem::take(&mut self.known.dirty) {
            if vlive.is_none_or(|l| l.contains(r))
                && let Some(&v) = self.known.holds.get(&r)
            {
                self.store(v, self.base, r as i32 * WORD as i32);
                self.count(|c| &mut c.store);
            }
        }
        self.b.ins().jump(to, &args);
    }

    pub fn dispatch(&mut self, pc: Value, base: Value) {
        if let Some((to, passed)) = self.region_block(pc, base) {
            let live = self.constant(pc).and_then(|a| self.region.and_then(|r| r.live.values.get(&(a as u64)).cloned()));
            self.jump_version(to, &passed, live.as_ref());
            return;
        }
        self.flush_dirty();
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
        if self.bridged(pc, base) {
            return;
        }
        let handler = self.load(pc, 0);
        self.b.ins().return_call_indirect(self.handler_sig, handler, &[self.vm, pc, base]);
    }

    /// Enters the cell `pc` through the host's bridge when the cells run the interpreter's own
    /// handlers (`Host::bridge`): it moves the arguments into their registers and jumps to the
    /// cell's first word. False, printing nothing, when the cells run compiled handlers.
    fn bridged(&mut self, pc: Value, base: Value) -> bool {
        if self.host.bridge.is_none() {
            return false;
        }
        let f = match self.shim_refs.get("#bridge") {
            Some(&f) => f,
            None => {
                let sig = handler_sig(self.module, HANDLER_PARAMS);
                let Ok(id) = self.module.declare_function("ql_bridge", Linkage::Import, &sig) else { return false };
                let f = self.module.declare_func_in_func(id, self.b.func);
                self.shim_refs.insert("#bridge".to_string(), f);
                f
            }
        };
        self.b.ins().return_call(f, &[self.vm, pc, base]);
        true
    }

    /// A dispatch to a choice (region mode): a branch on its condition to the chosen arm's version.
    /// The branch ends this block; the blocks of arms that are no region cell's version are filled
    /// after it, each with its tail call.
    fn dispatch_choice(&mut self, ch: Choice, base: Value) {
        let mut jobs = Vec::new();
        let then = self.route_arm(ch.then, &mut jobs);
        let other = self.route_arm(ch.other, &mut jobs);
        self.b.ins().brif(ch.cond, then, &[], other, &[]);
        for (block, job) in jobs {
            self.b.switch_to_block(block);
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
                Route::Version(to, passed) => self.jump_version(to, &passed, None),
            }
        }
    }

    /// The Block that continues at `arm`: a region cell's version, or a block of `jobs` to fill.
    fn route_arm(&mut self, arm: Arm, jobs: &mut Vec<(Block, Route)>) -> Block {
        match arm {
            Arm::Addr(addr) => match self.version(addr) {
                Some((to, passed)) if passed.is_empty() => to,
                Some((to, passed)) => {
                    let block = self.b.create_block();
                    jobs.push((block, Route::Version(to, passed)));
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
        if self.region.is_some() {
            let addr = self.region_addr(self.words);
            if let Some((to, passed)) = self.version(addr) {
                let live = self.region.and_then(|r| r.live.values.get(&addr).cloned());
                self.jump_version(to, &passed, live.as_ref());
                return;
            }
            self.flush_dirty();
            if self.enter_held(addr, self.base) {
                return;
            }
        }
        let next = self.cell_addr(self.words);
        if self.bridged(next, self.base) {
            return;
        }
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
            match v.blocks.get(&(addr, Env::new())) {
                Some(&b) => b,
                None => return false,
            }
        };
        let fref = match self.shim_refs.get("#region") {
            Some(&f) => f,
            None => {
                let f = self.module.declare_func_in_func(r.entry, self.b.func);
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
        if !self.bridged(pc, base) {
            self.b.ins().return_call_indirect(self.handler_sig, handler, &[self.vm, pc, base]);
        }
        true
    }

    /// The address of the cell `words` on from this one (region mode).
    fn region_addr(&self, words: usize) -> u64 {
        self.region.map_or(0, |r| r.addr + words as u64 * WORD as u64)
    }

    /// The Block of the region's cell at `pc`, entered with this path's kinds, when `pc` is one of
    /// the region's cells and the dispatch keeps this cell's `base`.
    fn region_block(&mut self, pc: Value, base: Value) -> Option<(cranelift_codegen::ir::Block, Vec<usize>)> {
        self.region?;
        if base != self.base {
            return None;
        }
        let addr = self.constant(pc)? as u64;
        self.version(addr)
    }

    /// The Block of the region's cell at `addr` for the kinds the path holds now, and the sorted
    /// register indices carried as its block parameters (empty for the unspecialized entry block).
    pub fn version(&mut self, addr: u64) -> Option<(cranelift_codegen::ir::Block, Vec<usize>)> {
        let r = self.region?;
        let mut v = r.versions.borrow_mut();
        let made = *v.made.get(&addr)?;
        let env: Env = match r.live.kinds.get(&addr) {
            Some(live) => self.known.env.iter().filter(|&(&k, _)| live.contains(k)).map(|(&k, &kind)| (k, kind)).collect(),
            None => self.known.env.clone(),
        };
        let passed: Vec<usize> = env.keys().copied().collect();
        if let Some(&b) = v.blocks.get(&(addr, env.clone())) {
            return Some((b, passed));
        }
        if made >= MAX_VERSIONS {
            return v.blocks.get(&(addr, Env::new())).map(|&b| (b, Vec::new()));
        }
        let b = self.b.create_block();
        for _ in &passed {
            self.b.append_block_param(b, types::I64);
        }
        v.blocks.insert((addr, env.clone()), b);
        *v.made.entry(addr).or_insert(0) += 1;
        v.pending.push((addr, env, b));
        Some((b, passed))
    }

    /// Direct `FuncRef` for shim `name` taking `n` words and returning one.
    pub fn shim_ref(&mut self, name: &str, n: usize) -> R<cranelift_codegen::ir::FuncRef> {
        if let Some(&f) = self.shim_refs.get(name) {
            return Ok(f);
        }
        let mut sig = self.module.make_signature();
        sig.params = vec![AbiParam::new(types::I64); n];
        sig.returns = vec![AbiParam::new(types::I64)];
        let id = self.module.declare_function(&format!("ql_shim_{name}"), Linkage::Import, &sig).map_err(|e| e.to_string())?;
        let f = self.module.declare_func_in_func(id, self.b.func);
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

    /// Tail-calls the cold handler `name` of this op, declaring it on first use. The block that
    /// does is cold too: laid out after the hot path, which falls through.
    pub fn jump_to(&mut self, name: &str) -> R<()> {
        self.flush_dirty();
        if let Some(block) = self.b.current_block() {
            self.b.set_cold_block(block);
        }
        let sig = handler_sig(self.module, HANDLER_PARAMS);
        let id = self.module.declare_function(&format!("h_{name}"), Linkage::Local, &sig).map_err(|e| e.to_string())?;
        self.declared.push((name.to_string(), id));
        let f = self.module.declare_func_in_func(id, self.b.func);
        self.b.ins().return_call(f, &[self.vm, self.pc, self.base]);
        Ok(())
    }
}
