//! Execution profiling: the ranked pair, pair-site and triple-site lists of a dispatch census report.

use super::*;

/// Pairs and pair sites a census report lists, most frequent first.
const TOP_PAIR_ENTRIES: usize = 20;
/// Triple sites a census report lists, most frequent first.
const TOP_TRIPLE_SITES: usize = 40;

impl Profile {
    /// Prints the binary pair dependencies, the most frequent pairs of `program_id`, and the binary operand modes.
    pub(super) fn report_top_pairs(
        &self,
        program_id: u32,
        program: &crate::bytecode::ResidualProgram,
    ) {
        let binary_dependencies = dependencies::binary_pairs(&self.pair_sites, program_id, program);
        eprint!(
            ",\"binary_pair_dependencies\":{{\"names\":[\"none\",\"left\",\"right\",\"both\"],\"counts\":{:?}}},\"top_pairs\":[",
            binary_dependencies
        );
        let mut pairs: Vec<_> = self
            .pairs
            .get(program_id as usize)
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, n)| *n > 0)
            .collect();
        pairs.sort_unstable_by_key(|(_, n)| std::cmp::Reverse(*n));
        for (position, (id, count)) in pairs.iter().take(TOP_PAIR_ENTRIES).enumerate() {
            if position != 0 {
                eprint!(",");
            }
            eprint!(
                "[\"{}\",\"{}\",{}]",
                crate::bytecode::Op::NAMES[id / crate::bytecode::Op::COUNT],
                crate::bytecode::Op::NAMES[id % crate::bytecode::Op::COUNT],
                count
            );
        }
        eprint!("],");
        self.report_binary_operand_modes();
    }

    /// Prints the binary operand modes that ran, most frequent first, each as its mode digits and count.
    fn report_binary_operand_modes(&self) {
        eprint!("\"binary_operand_modes\":[");
        let mut binary_modes: Vec<_> = self
            .binary_operand_modes
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, count)| *count != 0)
            .collect();
        binary_modes.sort_unstable_by_key(|(_, count)| std::cmp::Reverse(*count));
        for (position, (mode, count)) in binary_modes.iter().enumerate() {
            if position != 0 {
                eprint!(",");
            }
            eprint!("[{}, {}, {}, {}]", mode / 16, mode / 4 % 4, mode % 4, count);
        }
    }

    /// Prints the most frequent pair sites of `program_id`, each with its first two opcodes.
    pub(super) fn report_top_pair_sites(
        &self,
        program_id: u32,
        program: &crate::bytecode::ResidualProgram,
    ) {
        let mut pair_sites: Vec<_> = self
            .pair_sites
            .iter()
            .filter(|((site_program, _, _), _)| *site_program == program_id)
            .collect();
        pair_sites.sort_unstable_by_key(|(_, count)| std::cmp::Reverse(**count));
        eprint!("],\"top_pair_sites\":[");
        for (position, ((_, function, pc), count)) in
            pair_sites.iter().take(TOP_PAIR_ENTRIES).enumerate()
        {
            if position != 0 {
                eprint!(",");
            }
            let code = &program.function(*function as usize).code;
            eprint!(
                "{{\"function\":{},\"pc\":{},\"first\":\"{}\",\"second\":\"{}\",\"count\":{}}}",
                function,
                pc,
                crate::bytecode::Op::NAMES[code[*pc as usize].op() as usize],
                crate::bytecode::Op::NAMES[code[*pc as usize + 1].op() as usize],
                count
            );
        }
    }

    /// Prints the most frequent triple sites of `program_id`, each with its first three opcodes, then closes the report's list.
    pub(super) fn report_top_triple_sites(
        &self,
        program_id: u32,
        program: &crate::bytecode::ResidualProgram,
    ) {
        let mut triple_sites: Vec<_> = self
            .triple_sites
            .iter()
            .filter(|((site_program, _, _), _)| *site_program == program_id)
            .collect();
        triple_sites.sort_unstable_by_key(|(_, count)| std::cmp::Reverse(**count));
        eprint!("],\"top_triple_sites\":[");
        for (position, ((_, function, pc), count)) in
            triple_sites.iter().take(TOP_TRIPLE_SITES).enumerate()
        {
            if position != 0 {
                eprint!(",");
            }
            let code = &program.function(*function as usize).code;
            eprint!(
                "{{\"function\":{},\"pc\":{},\"first\":\"{}\",\"second\":\"{}\",\"third\":\"{}\",\"count\":{}}}",
                function,
                pc,
                crate::bytecode::Op::NAMES[code[*pc as usize].op() as usize],
                crate::bytecode::Op::NAMES[code[*pc as usize + 1].op() as usize],
                crate::bytecode::Op::NAMES[code[*pc as usize + 2].op() as usize],
                count
            );
        }
        eprint!("]");
    }
}
