use crate::clif::R;
use crate::clif::code::{Arena, FuncId, Linked};
use crate::clif::unit::Unit;
use crate::kernel::{Mem, W, int, items, name, read, write};
use cranelift_codegen::cursor::{Cursor, FuncCursor};
use cranelift_codegen::ir::instructions::{InstructionData as Data, InstructionFormat as Format};
use cranelift_codegen::ir::{AbiParam, Block, BlockArg, BlockCall, ExtFuncData, ExternalName, FuncRef, Function, GlobalValue, GlobalValueData, Inst, InstBuilderBase, MemFlags, MemFlagsData, Opcode, SigRef, Signature, SourceLoc, TrapCode, Type, UserExternalName, UserExternalNameRef, Value, types};
use cranelift_codegen::isa::CallConv;
use std::collections::HashMap;

fn isa() -> R<cranelift_codegen::isa::OwnedTargetIsa> {
    use cranelift_codegen::settings::Configurable;
    let mut flags = cranelift_codegen::settings::builder();
    for (k, v) in [
        ("opt_level", "speed"),
        ("preserve_frame_pointers", "true"),
        ("enable_alias_analysis", "true"),
        ("enable_pinned_reg", "true"),
        ("enable_verifier", "false"),
    ] {
        flags.set(k, v).map_err(|e| format!("cranelift flag {k}: {e}"))?;
    }
    cranelift_native::builder().map_err(|e| e.to_string())?.finish(cranelift_codegen::settings::Flags::new(flags)).map_err(|e| e.to_string())
}

pub type Printed = Vec<(String, FuncId, Vec<String>)>;

/// The functions of UNIT, compiled and put in ARENA, where the code finds the host functions SHIMS and the addresses SYMS.
pub fn linked(unit: W, shims: impl Iterator<Item = (&'static str, usize)>, (keep, mapped): (Option<std::path::PathBuf>, bool), arena: &mut Arena, syms: &HashMap<String, usize>) -> R<(Printed, Linked)> {
    let mut module = Unit::new(isa()?, shims, keep, mapped);
    let printed = print(unit, &mut module)?;
    Ok((printed, module.link(arena, syms)?))
}

/// UNIT is (unit (NAME FUNC LET...)...), each FUNC the form (SIG BLOCK...) or the path of a file holding it. An (at OP K) in a block says that OP of the
/// K-th LET, or of the function itself for 0, makes the code that follows. Only a function whose text has no kept body is read.
fn print(unit: W, module: &mut Unit) -> R<Printed> {
    let m = Mem::new();
    let funcs = match items(unit).split_first() { Some((&h, fs)) if name(h) == Some("unit") => fs.iter().map(|&f| items(f)).collect::<Vec<_>>(), _ => return Err(format!("not a unit: {}", write(unit))) };
    let ids = funcs.iter().map(|f| Ok(module.declare(sym(f[0])?))).collect::<R<Vec<_>>>()?;
    let mut fresh = Vec::new();
    for (f, &id) in funcs.iter().zip(&ids) {
        let file = |p: &str| std::fs::read_to_string(p).and_then(|t| std::fs::File::open(p)?.set_modified(std::time::SystemTime::now()).map(|()| t)).map_err(|e| format!("{p}: {e}"));
        let text = match name(f[1]) { Some(p) => Some(file(p)?), None => module.keeps().then(|| write(f[1])) };
        let Some(mut built) = module.kept(id, text.as_deref()) else { continue };
        let form = match (name(f[1]), &text) { (Some(p), Some(t)) => *read(&m, t.as_bytes())?.first().ok_or_else(|| format!("{p}: empty"))?, _ => f[1] };
        built.func = Maker { f: Function::new(), unit: module, vals: HashMap::new(), ints: HashMap::new(), last: None, blocks: HashMap::new(), refs: HashMap::new(), syms: HashMap::new(), at: SourceLoc::default(), now: Block::from_u32(0) }.function(form).map_err(|e| format!("{e} in {}", write(form)))?;
        fresh.push(built);
    }
    module.define_all(fresh)?;
    ids.into_iter().zip(&funcs).map(|(id, f)| Ok((sym(f[0])?.to_string(), id, f[2..].iter().map(|&x| sym(x).map(str::to_string)).collect::<R<_>>()?))).collect()
}

fn sym(v: W) -> R<&'static str> { name(v).ok_or_else(|| format!("not a name: {}", write(v))) }
fn num(v: W) -> R<i64> { int(v).ok_or_else(|| format!("not a number: {}", write(v))) }
fn ty(v: W) -> Option<Type> { [types::I8, types::I32, types::I64, types::F32, types::F64].into_iter().find(|t| name(v).is_some_and(|n| n == t.to_string())) }

/// Makes a Cranelift function of its form: machine ops on values, which are names, numbers and (%sym NAME OFFSET) addresses.
struct Maker<'a> { f: Function, unit: &'a mut Unit, vals: HashMap<&'static str, Value>, ints: HashMap<i64, Value>, last: Option<Inst>, blocks: HashMap<&'static str, Block>, refs: HashMap<&'static str, FuncRef>, syms: HashMap<(&'static str, i64), GlobalValue>, at: SourceLoc, now: Block }

impl Maker<'_> {
    fn function(mut self, form: W) -> R<Function> {
        let parts = items(form);
        self.f.signature = self.signature(parts[0])?;
        let blocks = parts[1..].iter().map(|&b| items(b)).collect::<Vec<_>>();
        for b in &blocks { let to = self.f.dfg.make_block(); self.f.layout.append_block(to); self.blocks.insert(sym(b[1])?, to); }
        for (i, b) in blocks.iter().enumerate() {
            self.now = self.blocks[sym(b[1])?];
            for (k, p) in items(b[2]).into_iter().enumerate() {
                let p = if crate::kernel::pair(p) { items(p) } else { vec![p] };
                let t = if i == 0 { self.f.signature.params[k].value_type } else { p.get(1).and_then(|&t| ty(t)).unwrap_or(types::I64) };
                let v = self.f.dfg.append_block_param(self.now, t);
                self.vals.insert(sym(p[0])?, v);
            }
            let cold = b.get(3).is_some_and(|&c| name(c) == Some("cold"));
            if cold { self.f.layout.set_cold(self.now) }
            for &s in &b[3 + usize::from(cold)..] {
                let s = items(s);
                match sym(s[0])? {
                    "at" => if self.unit.mapped { self.at = SourceLoc::new(self.unit.op_id(sym(s[1])?) | (num(s[2])? as u32) << 16) },
                    "=" => { let i = self.op(sym(s[2])?, &s[3..])?; self.vals.insert(sym(s[1])?, self.f.dfg.first_result(i)); }
                    op => { self.op(op, &s[1..])?; }
                }
            }
        }
        Ok(self.f)
    }

    fn signature(&self, s: W) -> R<Signature> {
        let [conv, ps, rs] = items(s)[..] else { return Err(format!("a signature: {}", write(s))) };
        let list = |ts: W| items(ts).into_iter().map(|t| ty(t).map(AbiParam::new).ok_or_else(|| format!("a type: {}", write(t)))).collect::<R<Vec<_>>>();
        let call_conv = match sym(conv)? { "tail" => CallConv::Tail, "keep" => CallConv::PreserveAll, _ => self.unit.make_signature().call_conv };
        Ok(Signature { params: list(ps)?, returns: list(rs)?, call_conv })
    }

    fn sig(&mut self, s: W) -> R<SigRef> { let s = self.signature(s)?; Ok(self.f.dfg.signatures.iter().find(|x| *x.1 == s).map(|x| x.0).unwrap_or_else(|| self.f.import_signature(s))) }

    fn named(&mut self, namespace: u32, index: u32) -> UserExternalNameRef { self.f.declare_imported_user_function(UserExternalName { namespace, index }) }

    fn callee(&mut self, s: W, to: W) -> R<FuncRef> {
        let (to, signature) = (sym(to)?, self.sig(s)?);
        if let Some(&r) = self.refs.get(to) { return Ok(r) }
        let index = self.unit.declare(to);
        let name = ExternalName::user(self.named(0, index));
        let r = self.f.import_function(ExtFuncData { name, signature, colocated: true, patchable: false });
        self.refs.insert(to, r);
        Ok(r)
    }

    fn put(&mut self, data: Data, t: Type) -> Inst {
        let op = data.opcode().constraints();
        let t = if op.use_typevar_operand() { data.typevar_operand(&self.f.dfg.value_lists).map_or(t, |v| self.f.dfg.value_type(v)) } else if op.is_polymorphic() { t } else { types::INVALID };
        FuncCursor::new(&mut self.f).at_bottom(self.now).with_srcloc(self.at).ins().build(data, t).0
    }

    /// A number is made once, at the function's start.
    fn value(&mut self, w: W) -> R<Value> {
        if let Some(k) = int(w) {
            if let Some(&v) = self.ints.get(&k) { return Ok(v) }
            let entry = self.f.layout.entry_block().ok_or("a function without blocks")?;
            let c = FuncCursor::new(&mut self.f);
            let mut c = match self.last { Some(i) => c.after_inst(i), None => c.at_first_insertion_point(entry) };
            let i = c.ins().build(Data::UnaryImm { opcode: Opcode::Iconst, imm: k.into() }, types::I64).0;
            self.last = Some(i);
            let v = self.f.dfg.first_result(i);
            self.ints.insert(k, v);
            Ok(v)
        } else if let [h, to, off] = items(w)[..] && name(h) == Some("%sym") {
            let (to, off) = (sym(to)?, num(off)?);
            let global_value = match self.syms.get(&(to, off)) { Some(&g) => g, None => {
                let index = self.unit.op_id(to);
                let name = ExternalName::user(self.named(1, index));
                self.f.create_global_value(GlobalValueData::Symbol { name, offset: off.into(), colocated: false, tls: false })
            } };
            self.syms.insert((to, off), global_value);
            let i = self.put(Data::UnaryGlobalValue { opcode: Opcode::SymbolValue, global_value }, types::I64);
            Ok(self.f.dfg.first_result(i))
        } else { let n = sym(w)?; self.vals.get(n).copied().ok_or_else(|| format!("no value {n}")) }
    }

    fn values(&mut self, ws: &[W]) -> R<Vec<Value>> { ws.iter().map(|&w| self.value(w)).collect() }

    fn target(&mut self, w: W) -> R<BlockCall> {
        let to = items(w);
        let args = self.values(&to[1..])?.into_iter().map(BlockArg::from).collect::<Vec<_>>();
        Ok(self.f.dfg.block_call(self.blocks[sym(to[0])?], &args))
    }

    fn flags(&mut self, w: W) -> R<MemFlags> {
        let mut flags = MemFlagsData::new();
        for f in items(w) { if name(f) == Some("trusted") { flags = MemFlagsData::trusted() } else { flags.set_readonly() } }
        self.f.dfg.mem_flags.insert(flags).map_err(|e| format!("memory flags: {e:?}"))
    }

    /// One op: its type first when it has one, then its flags, signature or condition, and its operands.
    fn op(&mut self, op: &str, a: &[W]) -> R<Inst> {
        let opcode: Opcode = op.parse().map_err(|e| format!("{op}: {e}"))?;
        let (t, a) = match a.first().and_then(|&t| ty(t)) { Some(t) => (t, &a[1..]), None => (types::I64, a) };
        let data = match opcode.format() {
            Format::NullAry => Data::NullAry { opcode },
            Format::Unary => Data::Unary { opcode, arg: self.value(a[0])? },
            Format::UnaryImm => Data::UnaryImm { opcode, imm: num(a[0])?.into() },
            Format::UnaryIeee64 => Data::UnaryIeee64 { opcode, imm: f64::from_bits(num(a[0])? as u64).into() },
            Format::Binary => Data::Binary { opcode, args: [self.value(a[0])?, self.value(a[1])?] },
            Format::IntCompare => Data::IntCompare { opcode, cond: sym(a[0])?.parse().map_err(|()| "a condition")?, args: [self.value(a[1])?, self.value(a[2])?] },
            Format::FloatCompare => Data::FloatCompare { opcode, cond: sym(a[0])?.parse().map_err(|()| "a condition")?, args: [self.value(a[1])?, self.value(a[2])?] },
            Format::LoadNoOffset => Data::LoadNoOffset { opcode, flags: self.flags(W::NIL)?, arg: self.value(a[0])? },
            Format::Load => Data::Load { opcode, flags: self.flags(a[0])?, arg: self.value(a[1])?, offset: (num(a[2])? as i32).into() },
            Format::Store => Data::Store { opcode, flags: self.flags(a[0])?, args: [self.value(a[1])?, self.value(a[2])?], offset: (num(a[3])? as i32).into() },
            Format::FuncAddr => { self.refs.remove(sym(a[1])?); Data::FuncAddr { opcode, func_ref: self.callee(a[0], a[1])? } }
            Format::Call => { let (func_ref, vs) = (self.callee(a[0], a[1])?, self.values(&a[2..])?); Data::Call { opcode, func_ref, args: self.list(vs) } }
            Format::CallIndirect => { let (sig_ref, vs) = (self.sig(a[0])?, self.values(&a[1..])?); Data::CallIndirect { opcode, sig_ref, args: self.list(vs) } }
            Format::MultiAry => { let vs = self.values(a)?; Data::MultiAry { opcode, args: self.list(vs) } }
            Format::Jump => Data::Jump { opcode, destination: self.target(a[0])? },
            Format::Brif => Data::Brif { opcode, arg: self.value(a[0])?, blocks: [self.target(a[1])?, self.target(a[2])?] },
            Format::Trap => Data::Trap { opcode, code: TrapCode::user(num(a[0])? as u8).ok_or("a trap number")? },
            f => return Err(format!("{op}: no {f:?} here")),
        };
        Ok(self.put(data, t))
    }

    fn list(&mut self, vs: Vec<Value>) -> cranelift_codegen::ir::ValueList { cranelift_codegen::ir::ValueList::from_iter(vs, &mut self.f.dfg.value_lists) }
}
