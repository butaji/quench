//! `qx cost FILE [NAME]`: the static cost of each function of a program, nothing run. A function's
//! cost is the sum over its instructions of what each is composed of: the dispatch to it and the
//! primitive blocks (`vm/prim.rs`'s `PRIMS`, in Ir) of its body. Once the cost algebra's fold
//! lands it replaces `op_prims` as the one home of what an op is made of.

use crate::op::{COUNT, Op};
use crate::proto::Proto;
use crate::qc::disasm;
use crate::qc::heap::Heap;
use crate::vm::prim::{PRIMS, Prim};

use super::session::{Session, is_lua};

/// What an op does besides dispatching to it, as primitive blocks.
fn op_prims(op: Op) -> &'static [Prim] {
    use Prim::*;
    match op {
        Op::Move | Op::GetUpval | Op::SetUpval => &[Reg, SetReg],
        Op::LoadK | Op::LoadI | Op::LoadNil | Op::LoadBool => &[Imm, SetReg],
        Op::GetGlobal => &[FieldGet, SetReg],
        Op::SetGlobal => &[Reg, FieldSet],
        Op::GetField => &[Reg, FieldGet, SetReg],
        Op::SetField => &[Reg, Reg, FieldSet],
        Op::GetIndex => &[Reg, Reg, IndexGet, SetReg],
        Op::SetIndex => &[Reg, Reg, Reg, IndexSet],
        Op::GetIndexI => &[Reg, IndexGet, SetReg],
        Op::SetIndexI | Op::SetList => &[Reg, IndexSet],
        Op::SelfOp => &[Reg, FieldGet, SetReg, SetReg],
        Op::NewTable | Op::Closure => &[Native, SetReg],
        Op::Add | Op::Sub | Op::Mul | Op::Div | Op::IDiv | Op::Mod | Op::Pow => &[Reg, Reg, Arith, SetReg],
        Op::BAnd | Op::BOr | Op::BXor | Op::Shl | Op::Shr => &[Reg, Reg, Arith, SetReg],
        Op::AddI | Op::AddK | Op::SubK | Op::MulK | Op::ModK => &[Reg, Imm, Arith, SetReg],
        Op::Unm | Op::BNot => &[Reg, Arith, SetReg],
        Op::Not => &[Reg, Branch, SetReg],
        Op::Len => &[Reg, Native, SetReg],
        Op::Concat | Op::VarArg | Op::Close => &[Native],
        Op::Jeq => &[Reg, Reg, Eq, Branch],
        Op::Jlt | Op::Jle => &[Reg, Reg, Order, Branch],
        Op::JeqK | Op::JeqI => &[Reg, Imm, Eq, Branch],
        Op::JltI | Op::JleI | Op::JgtI | Op::JgeI => &[Reg, Imm, Order, Branch],
        Op::Test => &[Reg, Branch],
        Op::TestSet => &[Reg, Branch, SetReg],
        Op::Jmp | Op::TForPrep => &[],
        Op::Call | Op::TForCall => &[PushFrame],
        Op::TailCall => &[PopFrame, PushFrame],
        Op::Return | Op::Return0 | Op::Return1 => &[PopFrame],
        Op::ForPrep => &[Reg, Reg, Reg, Arith, Branch, SetReg],
        Op::ForLoop => &[Reg, Arith, Branch, SetReg],
        Op::TForLoop => &[Reg, Branch, SetReg],
    }
}

fn prim_cost(p: Prim) -> u32 {
    PRIMS[p as usize].1
}

/// The cost of one instruction of op `op`: its dispatch and its blocks.
pub fn op_cost(op: Op) -> u32 {
    prim_cost(Prim::Next) + op_prims(op).iter().map(|&p| prim_cost(p)).sum::<u32>()
}

/// The cost of `p`'s own instructions, once each (its nested prototypes are costed apart).
pub fn proto_cost(p: &Proto) -> u32 {
    p.code.iter().filter_map(|i| Op::from_u8(i.code())).map(op_cost).sum()
}

/// One function of a program.
pub struct Report {
    /// Its nesting path (`main/lc-expr`), with `#n` after the second function of one path.
    pub path: String,
    pub ins: usize,
    pub cost: u32,
    pub listing: String,
}

/// Every function of `root`, outermost first, in definition order.
pub fn reports(heap: &mut dyn Heap, root: &Proto) -> Vec<Report> {
    let mut out = Vec::new();
    walk(heap, root, "", &mut out);
    out
}

fn walk(heap: &mut dyn Heap, p: &Proto, parent: &str, out: &mut Vec<Report>) {
    let name = if p.name.is_empty() { "fn" } else { &p.name };
    let base = if parent.is_empty() { name.to_string() } else { format!("{parent}/{name}") };
    let twins = out.iter().filter(|r| r.path.split('#').next() == Some(&base)).count();
    let path = if twins == 0 { base.clone() } else { format!("{base}#{}", twins + 1) };
    out.push(Report { path, ins: p.code.len(), cost: proto_cost(p), listing: disasm::own(heap, p) });
    p.protos.iter().for_each(|c| walk(heap, c, &base, out));
}

/// The report line of a function: cost, instructions, path.
pub fn line(r: &Report) -> String {
    format!("{:>8} {:>6}  {}", r.cost, r.ins, r.path)
}

/// Whether `r` is the function `name` names: its whole path or its last segment.
fn named(r: &Report, name: &str) -> bool {
    r.path == name || r.path.rsplit('/').next() == Some(name)
}

/// `qx cost FILE [NAME]`: a table of every function, then the listing of those called `NAME`.
pub fn command(args: &[String]) -> Result<(), String> {
    let file = args.first().ok_or("usage: qx cost FILE.qc|FILE.lua [NAME]")?;
    let src = std::fs::read(file).map_err(|e| format!("cannot open {file}: {e}"))?;
    let name = std::path::Path::new(file).file_name().map_or(file.as_str(), |n| n.to_str().unwrap_or(file));
    let (mut s, proto) = if is_lua(file) {
        let mut s = Session::with_disk_lua()?;
        let p = s.compile_lua(&src, name)?;
        (s, p)
    } else {
        let mut s = Session::new()?;
        let p = s.compile_qc(&src, name)?;
        (s, p)
    };
    let all = reports(&mut s.vm, &proto);
    println!("{:>8} {:>6}  function", "cost", "ins");
    all.iter().for_each(|r| println!("{}", line(r)));
    println!("{:>8} {:>6}  total ({} ops modelled)", all.iter().map(|r| r.cost).sum::<u32>(), all.iter().map(|r| r.ins).sum::<usize>(), COUNT);
    for r in all.iter().filter(|r| args.get(1).is_some_and(|n| named(r, n))) {
        println!("\n== {} cost={}\n{}", r.path, r.cost, r.listing);
    }
    Ok(())
}
