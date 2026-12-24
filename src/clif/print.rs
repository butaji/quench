use crate::clif::R;
use crate::clif::code::{FuncId, Unit};
use crate::kernel::{Mem, W, bytes, car, cdr, each, int, items, name, read, write};
use cranelift_codegen::ir::immediates::Ieee64;
use cranelift_codegen::ir::{AbiParam, AliasRegionData, Block, BlockArg, BlockCall, ExtFuncData, ExternalName, FuncRef, Function, GlobalValue, GlobalValueData, InstructionData, instructions::InstructionFormat, MemFlagsData, Opcode, SigRef, Signature, SourceLoc, TrapCode, Type, UserExternalName, Value, ValueList, types};
use cranelift_codegen::isa::CallConv;

pub fn isa(licm: &str) -> R<cranelift_codegen::isa::OwnedTargetIsa> {
    use cranelift_codegen::settings::Configurable;
    let mut flags = cranelift_codegen::settings::builder();
    for (k, v) in [
        ("opt_level", "speed"),
        ("preserve_frame_pointers", "true"),
        ("enable_licm", licm),
        ("enable_pinned_reg", "true"),
        ("enable_verifier", "false"),
    ] {
        flags.set(k, v).map_err(|e| format!("cranelift flag {k}: {e}"))?;
    }
    cranelift_native::builder().map_err(|e| e.to_string())?.finish(cranelift_codegen::settings::Flags::new(flags)).map_err(|e| e.to_string())
}

/// UNIT is (unit (OP...) (FUNC LET...)...), each FUNC its code ((NAME NAME...) WORD...) or the path of a file that holds the same as two lines, head and words.
/// A srcloc's high 16 bits, when not 0, name its LET (from 1) for the map. Only a function whose code has no kept body is built.
pub fn print(unit: W, module: &mut Unit) -> R<Vec<(String, FuncId, Vec<String>)>> {
    let m = Mem::new();
    let line = |t: &str| read(&m, t.as_bytes()).map(|w| w.first().copied().unwrap_or(W::NIL));
    let funcs = items(cdr(cdr(unit))).into_iter().map(items).collect::<Vec<_>>();
    let ops = items(car(cdr(unit))).into_iter().map(|o| sym(o).map(|o| (o, o.parse().unwrap_or(Opcode::Nop)))).collect::<R<Vec<_>>>()?;
    let codes = funcs.iter().map(|f| match name(f[0]) {
        Some(p) => std::fs::read_to_string(p).and_then(|t| std::fs::File::open(p)?.set_modified(std::time::SystemTime::now()).map(|()| t)).map_err(|e| format!("{p}: {e}")).and_then(|t| Ok((line(t.lines().next().unwrap_or(""))?, None, t))),
        None => Ok((car(f[0]), Some(cdr(f[0])), if module.keeps() { write(f[0]) } else { String::new() })),
    }).collect::<R<Vec<_>>>()?;
    let ids = codes.iter().map(|c| sym(car(c.0)).map(|n| (n.to_string(), module.declare(n)))).collect::<R<Vec<_>>>()?;
    let mut fresh = Vec::new();
    for ((head, words, text), (_, id)) in codes.iter().zip(&ids) {
        if let Some((code, parts)) = words.and_then(|w| Some((bytes(car(w))?, items(cdr(w))))) {
            let (names, ints) = (items(cdr(*head)), |w| items(w).into_iter().map(|n| int(n).unwrap_or(0)).collect::<Vec<_>>());
            module.made(*id, code.to_vec(), &ints(parts[0]), &ints(parts[1]), |i| sym(names[i as usize]))?;
            continue
        }
        let Some(mut built) = module.kept(*id, text) else { continue };
        built.names = items(cdr(*head)).into_iter().map(sym).collect::<R<_>>()?;
        built.func = function(words.map_or_else(|| line(text.lines().nth(1).unwrap_or("")), Ok)?, &ops, module.call_conv())?;
        if !module.mapped { built.func.srclocs.clear() }
        fresh.push(built);
    }
    module.define_all(fresh)?;
    ids.into_iter().zip(&funcs).map(|((n, id), f)| Ok((n, id, f[1..].iter().map(|&x| sym(x).map(str::to_string)).collect::<R<_>>()?))).collect()
}

/// Builds the function of WORDS: how many blocks it has, then what follows, one after another. Signatures (the first is its own), functions, symbols,
/// blocks and values are numbered as they come, and NAMES by place. A type is its width, below 0 for a float (-128 is two of them); a list is its length and its items.
///   -1 BLOCK COLD (TYPE...)   -2 CONVENTION (TYPE...) (TYPE...)   -3 SIGNATURE NAME   -4 NAME OFFSET   -5 NAME LET, where the code from here on is from
///   -6 INT, a constant for the whole function   OP TYPE OPERAND..., in the order of the instruction's fields; type 0 is the type of its first value
fn function(mut words: W, ops: &[(&str, Opcode)], system: CallConv) -> R<Function> {
    let mut ws = each(&mut words).map(|w| int(w).unwrap_or(0));
    let (mut f, mut at, mut first, mut loc) = (Function::new(), Block::from_u32(0), None, SourceLoc::default());
    macro_rules! n { ($t:ty) => { ws.next().unwrap_or(0) as $t } }
    macro_rules! list { ($x:expr) => { (0..n!(u32)).map(|_| $x).collect::<Vec<_>>() } }
    macro_rules! ty { () => { match n!(i16) { 0 => types::INVALID, -64 => types::F64, -32 => types::F32, -128 => types::F64X2, n => Type::int(n as u16).unwrap_or(types::INVALID) } } }
    macro_rules! val { () => { Value::from_u32(n!(u32)) } }
    macro_rules! vals { () => { { let vs = list!(val!()); ValueList::from_slice(&vs, &mut f.dfg.value_lists) } } }
    macro_rules! to { () => { { let (b, vs) = (Block::from_u32(n!(u32)), list!(BlockArg::Value(val!()))); BlockCall::new(b, vs, &mut f.dfg.value_lists) } } }
    macro_rules! flags { () => { { let k = n!(u8); let d = if k & 1 == 1 { MemFlagsData::trusted() } else { MemFlagsData::new() }; let r = (k & 2 == 2).then(|| f.dfg.alias_regions.insert(AliasRegionData { user_id: 1, description: "slots".into() })); f.dfg.mem_flags.insert(d.with_alias_region(r)).map_err(|_| "too many memory flags")? } } }
    macro_rules! cc { () => { ops[n!(usize)].0.parse().map_err(|_| "a condition")? } }
    for _ in 0..n!(u32) { f.dfg.make_block(); }
    while let Some(k) = ws.next() {
        let (opcode, t) = match k {
            -1 => {
                at = Block::from_u32(n!(u32));
                f.layout.append_block(at);
                if n!(u8) == 1 { f.layout.set_cold(at) }
                for t in list!(ty!()) { f.dfg.append_block_param(at, t); }
                continue
            }
            -2 => {
                let call_conv = match n!(u8) { 1 => CallConv::Tail, 2 => CallConv::PreserveAll, _ => system };
                let s = Signature { params: list!(AbiParam::new(ty!())), returns: list!(AbiParam::new(ty!())), call_conv };
                if f.dfg.signatures.is_empty() { f.signature = s.clone() }
                f.import_signature(s);
                continue
            }
            -3 => {
                let signature = SigRef::from_u32(n!(u32));
                let name = ExternalName::user(f.declare_imported_user_function(UserExternalName::new(0, n!(u32))));
                f.import_function(ExtFuncData { name, signature, colocated: true, patchable: false });
                continue
            }
            -4 => {
                let name = ExternalName::user(f.declare_imported_user_function(UserExternalName::new(0, n!(u32))));
                f.create_global_value(GlobalValueData::Symbol { name, offset: n!(i64).into(), colocated: false, tls: false });
                continue
            }
            -5 => { loc = SourceLoc::new(n!(u32) | n!(u32) << 16); continue }
            -6 => (Opcode::Iconst, types::I64),
            k => (ops[k as usize].1, ty!()),
        };
        use {InstructionData as I, InstructionFormat as F};
        let inst = match opcode.format() {
            F::NullAry => I::NullAry { opcode },
            F::Unary => I::Unary { opcode, arg: val!() },
            F::Binary => I::Binary { opcode, args: [val!(), val!()] },
            F::UnaryImm => I::UnaryImm { opcode, imm: n!(i64).into() },
            F::UnaryIeee64 => I::UnaryIeee64 { opcode, imm: Ieee64::with_bits(n!(u64)) },
            F::UnaryConst => { let lane = n!(u64).to_le_bytes(); I::UnaryConst { opcode, constant_handle: f.dfg.constants.insert([lane, lane].concat().into()) } }
            F::BinaryImm8 => I::BinaryImm8 { opcode, arg: val!(), imm: n!(u8) },
            F::UnaryGlobalValue => I::UnaryGlobalValue { opcode, global_value: GlobalValue::from_u32(n!(u32)) },
            F::IntCompare => I::IntCompare { opcode, cond: cc!(), args: [val!(), val!()] },
            F::FloatCompare => I::FloatCompare { opcode, cond: cc!(), args: [val!(), val!()] },
            F::LoadNoOffset => I::LoadNoOffset { opcode, flags: flags!(), arg: val!() },
            F::Load => I::Load { opcode, flags: flags!(), arg: val!(), offset: n!(i32).into() },
            F::Store => I::Store { opcode, flags: flags!(), args: [val!(), val!()], offset: n!(i32).into() },
            F::FuncAddr => I::FuncAddr { opcode, func_ref: FuncRef::from_u32(n!(u32)) },
            F::Call => I::Call { opcode, func_ref: FuncRef::from_u32(n!(u32)), args: vals!() },
            F::CallIndirect => I::CallIndirect { opcode, sig_ref: SigRef::from_u32(n!(u32)), args: vals!() },
            F::Jump => I::Jump { opcode, destination: to!() },
            F::Brif => I::Brif { opcode, arg: val!(), blocks: [to!(), to!()] },
            F::MultiAry => I::MultiAry { opcode, args: vals!() },
            F::Trap => I::Trap { opcode, code: TrapCode::unwrap_user(n!(u8)) },
            other => return Err(format!("no {other:?} instructions: {:?}", ops.get(k as usize))),
        };
        let i = f.dfg.make_inst(inst);
        let t = if t == types::INVALID { f.dfg.inst_args(i).first().map_or(t, |&v| f.dfg.value_type(v)) } else { t };
        f.dfg.make_inst_results(i, t);
        match first {
            Some(first) if k == -6 => f.layout.insert_inst(i, first),
            _ => f.layout.append_inst(i, at),
        }
        if k != -6 { first.get_or_insert(i); if !loc.is_default() { f.set_srcloc(i, loc) } }
    }
    Ok(f)
}

fn sym(v: W) -> R<&'static str> { name(v).ok_or_else(|| format!("not a name: {}", write(v))) }
