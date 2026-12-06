//! The closures a copy of a function makes: each is a copy of its own function (`copied`), so a class a maker builds is
//! its copy's own, and each copy names the function it copies (`copy_sources`).
use super::ProgramPc;
use quench_runtime::bytecode::{unfold, WideInstruction};
use quench_runtime::staged::Allocation;

/// `code`, a copy's instructions, with each closure it makes made of a copy of that closure's function, appended to
/// `origin` (the program function it copies) for the caller to fill: the copy's classes are its own, as Futamura's
/// residual of a maker specialized to one site holds its own closures.
fn copied(code: &mut [WideInstruction], origin: &mut Vec<u32>) {
    for instruction in code.iter_mut() {
        let Some((_, Allocation::Closure { function })) = Allocation::decode(*instruction, &[])
        else {
            continue;
        };
        if let Some(copy) = unfold::closure_of(*instruction, origin.len() as u32) {
            origin.push(function);
            *instruction = copy;
        }
    }
}

/// Copies each closure a copy of a function makes (`copied`), in index order, as the copies' bodies come (`body`): the
/// copies it appends to `origin` are filled with their functions' code and sites. Returns each function's maker: the copy
/// whose making of it the function is, `None` for the program's own.
pub(super) fn copy_closures(
    own: usize,
    code: &mut Vec<Vec<WideInstruction>>,
    sites: &mut Vec<Vec<ProgramPc>>,
    origin: &mut Vec<u32>,
    body: &impl Fn(u32) -> (Vec<WideInstruction>, Vec<ProgramPc>),
) -> Vec<Option<u32>> {
    let mut at = own;
    let mut makers: Vec<Option<u32>> = vec![None; origin.len()];
    while at < code.len() {
        copied(&mut code[at], origin);
        makers.resize(origin.len(), Some(at as u32));
        code.resize_with(origin.len(), Vec::new);
        sites.resize_with(origin.len(), Vec::new);
        for copy in at + 1..origin.len() {
            if code[copy].is_empty() {
                (code[copy], sites[copy]) = body(origin[copy]);
            }
        }
        at += 1;
    }
    makers
}

/// The function each copy copies, as a function index: the program's own function, or for a closure copy the copy its
/// maker made of that closure's function (`Specialized::maker`), found among `origin` and `makers`.
pub(super) fn copy_sources(
    copies: &[super::Specialized],
    origin: &[u32],
    makers: &[Option<u32>],
) -> Vec<u32> {
    copies
        .iter()
        .map(|copy| match copy.maker {
            Some(maker) => (0..origin.len())
                .find(|at| origin[*at] == copy.callee && makers[*at] == Some(maker))
                .map_or(copy.callee, |at| at as u32),
            None => copy.callee,
        })
        .collect()
}
