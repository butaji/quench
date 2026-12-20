//! `qx cost FILE [NAME]`: the static cost of each function of a program, nothing run. A function's
//! cost is the sum over its instructions of the fast-path Ir of each (`opcost.rs`, read from the
//! op Blocks).

use ql::op::{COUNT, NAMES};
use ql::proto::Proto;
use ql::qc::disasm;
use ql::vm::Vm;

use super::opcost::OpCosts;
use super::session::{Session, is_lua};

/// The cost of `p`'s own instructions, once each (its nested prototypes are costed apart).
pub fn proto_cost(p: &Proto, costs: &OpCosts) -> u32 {
    p.code.iter().map(|i| costs.of(NAMES[usize::from(i.code())])).sum()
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
pub fn reports(vm: &mut Vm, root: &Proto, costs: &OpCosts) -> Vec<Report> {
    let mut out = Vec::new();
    // The listings read quoted data from the store while the heap prints the rest.
    let b = std::mem::take(&mut vm.blocks);
    walk(vm, &b, costs, root, "", &mut out);
    vm.blocks = b;
    out
}

fn walk(heap: &mut Vm, b: &ql::block::Blocks, costs: &OpCosts, p: &Proto, parent: &str, out: &mut Vec<Report>) {
    let name = if p.name.is_empty() { "fn" } else { &p.name };
    let base = if parent.is_empty() { name.to_string() } else { format!("{parent}/{name}") };
    let twins = out.iter().filter(|r| r.path.split('#').next() == Some(&base)).count();
    let path = if twins == 0 { base.clone() } else { format!("{base}#{}", twins + 1) };
    // SAFETY: `p` was compiled by this session VM and its constants remain owned by `heap`.
    let listing = unsafe { disasm::own_unchecked(heap, b, p) };
    out.push(Report { path, ins: p.code.len(), cost: proto_cost(p, costs), listing });
    p.protos.iter().for_each(|c| walk(heap, b, costs, c, &base, out));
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
        let mut s = Session::with_built_lua()?;
        let p = s.compile_lua(&src, name)?;
        (s, p)
    } else {
        let mut s = Session::new()?;
        let p = s.compile_qc(&src, name)?;
        (s, p)
    };
    let all = reports(&mut s.vm, &proto, &OpCosts::load()?);
    println!("{:>8} {:>6}  function", "cost", "ins");
    all.iter().for_each(|r| println!("{}", line(r)));
    println!("{:>8} {:>6}  total ({} ops modelled)", all.iter().map(|r| r.cost).sum::<u32>(), all.iter().map(|r| r.ins).sum::<usize>(), COUNT);
    for r in all.iter().filter(|r| args.get(1).is_some_and(|n| named(r, n))) {
        println!("\n== {} cost={}\n{}", r.path, r.cost, r.listing);
    }
    Ok(())
}
