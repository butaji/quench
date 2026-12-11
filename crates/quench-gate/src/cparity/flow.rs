//! The loops of a region's machine code, and the hottest of them.
//!
//! A backward jump closes a loop only if its own instruction is reachable from its target:
//! a backward jump inside an exit stub, whose target never flows back to it, is not a loop.
//! The cold code a region lays out after its hot path is therefore not counted as loop body.

use crate::cparity::asm::Instruction;

const BITS_PER_WORD: usize = u64::BITS as usize;

/// A loop as the indices of its target (header) and of the backward jump that closes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loop {
    pub header: usize,
    pub branch: usize,
}

/// A set of instruction indices, one bit each.
struct Visited(Vec<u64>);

impl Visited {
    fn new(len: usize) -> Self {
        Self(vec![0; len.div_ceil(BITS_PER_WORD)])
    }

    /// Adds `index`; whether it was new.
    fn insert(&mut self, index: usize) -> bool {
        let word = &mut self.0[index / BITS_PER_WORD];
        let bit = 1u64 << (index % BITS_PER_WORD);
        let new = *word & bit == 0;
        *word |= bit;
        new
    }
}

fn index_of(code: &[Instruction], address: u64) -> Option<usize> {
    code.binary_search_by_key(&address, |instruction| instruction.address)
        .ok()
}

fn target_index(code: &[Instruction], at: usize) -> Option<usize> {
    code[at]
        .target()
        .and_then(|address| index_of(code, address))
}

fn successors(code: &[Instruction], at: usize) -> impl Iterator<Item = usize> {
    let next = (code[at].falls_through() && at + 1 < code.len()).then_some(at + 1);
    next.into_iter().chain(target_index(code, at))
}

/// Whether `from` reaches `to` without leaving the instructions between them.
fn reaches_within(code: &[Instruction], from: usize, to: usize) -> bool {
    let mut visited = Visited::new(code.len());
    visited.insert(from);
    let mut pending = vec![from];
    while let Some(at) = pending.pop() {
        if at == to {
            return true;
        }
        pending.extend(
            successors(code, at).filter(|next| (from..=to).contains(next) && visited.insert(*next)),
        );
    }
    false
}

/// Every loop of `code`, by the position of the jump that closes it: a backward jump whose
/// target reaches it inside the code between them. A backward jump that only rejoins the
/// straight line after a cold arm laid out past it (an `if` whose rare side sits at the end
/// of the code) reaches its target only around an enclosing loop's back edge: it is no loop.
pub fn loops(code: &[Instruction]) -> Vec<Loop> {
    (0..code.len())
        .filter_map(|branch| {
            let header = target_index(code, branch)?;
            (header <= branch && reaches_within(code, header, branch))
                .then_some(Loop { header, branch })
        })
        .collect()
}

/// The loops that hold no other loop.
fn innermost(loops: &[Loop]) -> impl Iterator<Item = &Loop> {
    loops.iter().filter(|inner| {
        !loops.iter().any(|other| {
            other != *inner && inner.header <= other.header && other.branch <= inner.branch
        })
    })
}

/// The instructions of an iteration of the hottest loop of `code`: the smallest innermost loop
/// (alignment padding not counted), which is the specialized version a region runs once its
/// entry checks pass, where the larger ones are the general versions it falls back to.
pub fn hottest(code: &[Instruction]) -> Option<&[Instruction]> {
    let all = loops(code);
    innermost(&all)
        .map(|found| &code[found.header..=found.branch])
        .min_by_key(|body| {
            body.iter()
                .filter(|instruction| !instruction.is_nop())
                .count()
        })
}

/// The instructions one call runs through a scalar entry at `entry` (a byte offset): from the
/// entry, the fall-through of every conditional branch (the path its checks expect) and the
/// target of every unconditional jump, up to the return. A function without a loop has no
/// iteration to measure; this path is its per-call cost.
pub fn call_path(code: &[Instruction], entry: u64) -> Option<Vec<Instruction>> {
    let mut at = index_of(code, entry)?;
    let mut visited = Visited::new(code.len());
    let mut path = Vec::new();
    while visited.insert(at) {
        let instruction = &code[at];
        path.push(instruction.clone());
        if !instruction.falls_through() && !instruction.is_conditional_jump() {
            match target_index(code, at) {
                Some(next) => at = next,
                None => break,
            }
        } else if at + 1 < code.len() {
            at += 1;
        } else {
            break;
        }
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cparity::asm::parse;

    #[test]
    fn the_smallest_innermost_loop_is_the_hottest_and_exit_stubs_are_not_loops() {
        let code = parse(
            "  0:\tmov    %rax,%rbx\n  3:\tadd    $0x1,%rax\n  7:\tcmp    %rax,%rcx\n  a:\tjl     0x3\n  c:\tjmp    0x20\n 11:\tmov    $0x9,%edx\n 16:\tjmp    0x20\n 1b:\tjmp    0x11\n 20:\tret\n",
        );
        let found = loops(&code);
        assert_eq!(
            found,
            [Loop {
                header: 1,
                branch: 3
            }]
        );
        let body = hottest(&code).expect("one loop");
        assert_eq!(body.len(), 3);
    }

    #[test]
    fn a_cold_arm_that_rejoins_inside_a_loop_is_no_loop() {
        // A loop at 0x3..0xf whose `if` at 0x7 jumps to a cold arm at 0x20 that rejoins at 0xb.
        let code = parse(
            "  0:\tmov    %rax,%rbx\n  3:\tadd    $0x1,%rax\n  7:\tje     0x20\n  9:\tnop\n  b:\tsub    $0x1,%rcx\n  f:\tjne    0x3\n 11:\tret\n 20:\tcvttsd2si %xmm0,%ecx\n 24:\tjmp    0xb\n",
        );
        assert_eq!(
            loops(&code),
            [Loop {
                header: 1,
                branch: 5
            }]
        );
    }

    #[test]
    fn a_call_path_takes_fall_throughs_and_jumps_up_to_the_return() {
        let code = parse(
            "  0:	mov    %rax,%rbx
  3:	cmp    $0x2,%rdi
  7:	jl     0x20
  9:	jmp    0x10
  b:	ud2
 10:	add    $0x1,%rax
 14:	ret
 20:	mov    %rdi,%rax
 23:	ret
",
        );
        let path = call_path(&code, 0x3).expect("an entry");
        let addresses: Vec<u64> = path.iter().map(|instruction| instruction.address).collect();
        assert_eq!(addresses, [0x3, 0x7, 0x9, 0x10, 0x14]);
        assert!(call_path(&code, 0x5).is_none());
    }
}
