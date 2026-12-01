#![cfg(feature = "profile-aggregate")]

use crate::bytecode::Operand;

pub(super) fn binary_pairs(
    sites: &rustc_hash::FxHashMap<(u32, u32, u32), u64>,
    program_id: u32,
    program: &crate::bytecode::ResidualProgram,
) -> [u64; 4] {
    let mut counts = [0; 4];
    for (&(site_program, function, pc), &count) in sites {
        if site_program != program_id {
            continue;
        }
        let Some(code) = program
            .functions
            .get(function as usize)
            .map(|function| function.code.as_slice())
        else {
            continue;
        };
        let Some([first, second]) = code.get(pc as usize..pc as usize + 2) else {
            continue;
        };
        if first.op() as u16 != crate::staged::BINARY_ROW
            || second.op() as u16 != crate::staged::BINARY_ROW
        {
            continue;
        }
        let Some(output) = binary_output(*first) else {
            continue;
        };
        let left = second.operand_b() == output;
        let right = second.operand_c() == output;
        counts[usize::from(left) + 2 * usize::from(right)] += count;
    }
    counts
}

fn binary_output(instruction: crate::bytecode::Instr) -> Option<Operand> {
    if instruction.returns_from_frame() {
        None
    } else if let Some(local) = instruction.numeric_local_target() {
        Some(Operand::local(local))
    } else {
        Some(Operand::register(instruction.result_register()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytecode::{NUMERIC_LOCAL_TARGET, Op};

    #[test]
    fn output_preserves_register_and_local_address_space() {
        let register = crate::bytecode::Instr::new(Op::Binary, 7, 0, 0, 8);
        let local = crate::bytecode::Instr::new(Op::Binary, NUMERIC_LOCAL_TARGET | 7, 0, 0, 8);
        assert_eq!(binary_output(register).unwrap().tag(), 0);
        assert_eq!(binary_output(local).unwrap().tag(), 3);
    }
}
