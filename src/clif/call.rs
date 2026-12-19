//! Primitive uses: a call through the shim's address, and what each kind does with the result.

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{AbiParam, InstBuilder, Value, types};
use cranelift_module::{Linkage, Module};

use crate::clif::cx::{Cx, Env, MAX_VERSIONS, SLOT_W1, WORD};
use crate::clif::jit::{HANDLER_PARAMS, handler_sig};
use crate::clif::model::Kind;
use crate::clif::R;
use crate::block::Ref;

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
        // A call may write any register: nothing it leaves is known.
        self.known.env.clear();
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
        let t = self.temp(n);
        Ok(self.b.use_var(t.w1))
    }

    /// Continues at the cell `pc`: its handler is the cell's first word. In region mode a constant
    /// pc of the region, with the region's base, is a jump to its block.
    pub fn dispatch(&mut self, pc: Value, base: Value) {
        if let Some(to) = self.region_block(pc, base) {
            self.b.ins().jump(to, &[]);
            return;
        }
        let handler = self.load(pc, 0);
        self.b.ins().return_call_indirect(self.handler_sig, handler, &[self.vm, pc, base]);
    }

    /// Continues at the next cell: its handler is read off this cell's pc before the pc moves, so
    /// the new pc takes the old one's register.
    pub fn dispatch_next(&mut self) {
        if self.region.is_some() {
            if let Some(to) = self.version(self.region_addr(self.words)) {
                self.b.ins().jump(to, &[]);
                return;
            }
        }
        let handler = self.word_at(self.words);
        let next = self.cell_addr(self.words);
        self.b.ins().return_call_indirect(self.handler_sig, handler, &[self.vm, next, self.base]);
    }

    /// The address of the cell `words` on from this one (region mode).
    fn region_addr(&self, words: usize) -> u64 {
        self.region.map_or(0, |r| r.addr + words as u64 * WORD as u64)
    }

    /// The Block of the region's cell at `pc`, entered with this path's kinds, when `pc` is one of
    /// the region's cells and the dispatch keeps this cell's `base`.
    fn region_block(&mut self, pc: Value, base: Value) -> Option<cranelift_codegen::ir::Block> {
        self.region?;
        if base != self.base {
            return None;
        }
        let addr = self.constant(pc)? as u64;
        self.version(addr)
    }

    /// The Block of the region's cell at `addr` for the kinds the path holds now: a version made on
    /// first use, or the cell's own Block past `MAX_VERSIONS` (which assumes no kinds).
    pub fn version(&mut self, addr: u64) -> Option<cranelift_codegen::ir::Block> {
        let r = self.region?;
        let mut v = r.versions.borrow_mut();
        let made = *v.made.get(&addr)?;
        let env = self.known.env.clone();
        if let Some(&b) = v.blocks.get(&(addr, env.clone())) {
            return Some(b);
        }
        if made >= MAX_VERSIONS {
            return v.blocks.get(&(addr, Env::new())).copied();
        }
        let b = self.b.create_block();
        v.blocks.insert((addr, env.clone()), b);
        *v.made.entry(addr).or_insert(0) += 1;
        v.pending.push((addr, env, b));
        Some(b)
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
