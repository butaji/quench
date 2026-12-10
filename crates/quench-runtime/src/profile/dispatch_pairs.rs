use super::{Profile, dispatch_opcodes};
use crate::bytecode::{DispatchClass, Op, ResidualProgram};

const PAIRS: usize = Op::COUNT * Op::COUNT;
/// The dispatch classes a profile splits its matrix by: general and numeric code.
const DISPATCH_CLASS_COUNT: usize = 2;

struct Matrix {
    pairs: [[u64; PAIRS]; DISPATCH_CLASS_COUNT],
    boundaries: [[u64; Op::COUNT]; DISPATCH_CLASS_COUNT],
}

fn derive(profile: &Profile, program_id: u32, program: &ResidualProgram) -> Matrix {
    let targets = dispatch_opcodes::derive(profile, program_id, program);
    let (pairs, outgoing) = adjacent_pairs(profile, program_id, program);
    assert_program_pairs(profile, program_id, &pairs);
    let boundaries = boundaries(&targets, &pairs, &outgoing);
    Matrix { pairs, boundaries }
}

/// Counts each adjacent instruction pair by dispatch class, and each class's outgoing ops.
fn adjacent_pairs(
    profile: &Profile,
    program_id: u32,
    program: &ResidualProgram,
) -> (
    [[u64; PAIRS]; DISPATCH_CLASS_COUNT],
    [[u64; Op::COUNT]; DISPATCH_CLASS_COUNT],
) {
    let mut pairs = [[0; PAIRS]; DISPATCH_CLASS_COUNT];
    let mut outgoing = [[0; Op::COUNT]; DISPATCH_CLASS_COUNT];
    for (&(site_program, function_id, pc), &count) in &profile.pair_sites {
        if site_program != program_id {
            continue;
        }
        let function = &program.function(function_id as usize);
        let class = usize::from(function.dispatch == DispatchClass::Numeric);
        let first = function.code[pc as usize];
        let second = function.code[pc as usize + 1];
        let first = function.op_of(first) as usize;
        let second = function.op_of(second) as usize;
        pairs[class][first * Op::COUNT + second] += count;
        outgoing[class][first] += count;
    }
    (pairs, outgoing)
}

fn assert_program_pairs(
    profile: &Profile,
    program_id: u32,
    pairs: &[[u64; PAIRS]; DISPATCH_CLASS_COUNT],
) {
    let program_pairs = profile
        .pairs
        .get(program_id as usize)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    for (pair, (&general, &numeric)) in pairs[0].iter().zip(pairs[1].iter()).enumerate() {
        assert_eq!(
            general + numeric,
            program_pairs.get(pair).copied().unwrap_or(0),
            "dispatch/pair matrix lost physical adjacent executions"
        );
    }
}

/// Non-sequential boundary executions: targets that no pair leads into.
fn boundaries(
    targets: &[[u64; Op::COUNT]; DISPATCH_CLASS_COUNT],
    pairs: &[[u64; PAIRS]; DISPATCH_CLASS_COUNT],
    outgoing: &[[u64; Op::COUNT]; DISPATCH_CLASS_COUNT],
) -> [[u64; Op::COUNT]; DISPATCH_CLASS_COUNT] {
    let mut boundaries = [[0; Op::COUNT]; DISPATCH_CLASS_COUNT];
    for class in 0..DISPATCH_CLASS_COUNT {
        for opcode in 0..Op::COUNT {
            boundaries[class][opcode] = targets[class][opcode]
                .checked_sub(outgoing[class][opcode])
                .unwrap_or_else(|| panic!("pair count exceeds {} targets", Op::NAMES[opcode]));
        }
        assert_eq!(
            pairs[class].iter().sum::<u64>() + boundaries[class].iter().sum::<u64>(),
            targets[class].iter().sum::<u64>(),
            "dispatch/pair matrix lost physical targets"
        );
    }
    boundaries
}

pub(super) fn report(profile: &Profile, program_id: u32, program: &ResidualProgram) {
    let matrix = derive(profile, program_id, program);
    eprint!(",\"dispatch_pair_targets\":{{");
    for (class, name) in ["general", "numeric"].into_iter().enumerate() {
        if class != 0 {
            eprint!(",");
        }
        let mut rows: Vec<_> = matrix.pairs[class]
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, count)| *count != 0)
            .collect();
        rows.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        eprint!("\"{name}\":{{\"pairs\":[");
        for (position, (pair, count)) in rows.into_iter().enumerate() {
            if position != 0 {
                eprint!(",");
            }
            eprint!(
                "[\"{}\",\"{}\",{}]",
                Op::NAMES[pair / Op::COUNT],
                Op::NAMES[pair % Op::COUNT],
                count
            );
        }
        eprint!("],\"boundaries\":{{");
        for (opcode, count) in matrix.boundaries[class].iter().enumerate() {
            if opcode != 0 {
                eprint!(",");
            }
            eprint!("\"{}\":{}", Op::NAMES[opcode], count);
        }
        eprint!("}}}}");
    }
    eprint!("}}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytecode::Instr;
    use rustc_hash::FxHashMap;

    /// Replaces the first two functions of `program` with the census-only fixtures of the two dispatch classes.
    fn install_census_bodies(program: &mut ResidualProgram) {
        let cases = [
            (
                DispatchClass::General,
                [Op::LoadLocal, Op::StoreLocal, Op::Return],
            ),
            (
                DispatchClass::Numeric,
                [Op::LoadLocal, Op::LoadLocal, Op::Return],
            ),
        ];
        assert_eq!(program.functions.len(), cases.len());
        for (index, (dispatch, ops)) in cases.into_iter().enumerate() {
            // Resolve a lazy body before replacing this census-only instruction fixture.
            program.function(index);
            let function = &mut program.functions[index];
            function.dispatch = dispatch;
            function.code = ops
                .into_iter()
                .map(|op| Instr::new(op, 0, 0, 0, 0))
                .collect();
            function.wide.clear();
        }
    }

    /// The census profile of the fixtures: program 0's adjacent pairs and sites, and program 1's pairs.
    fn census_profile() -> Profile {
        let mut pairs = vec![0; PAIRS];
        pairs[Op::LoadLocal as usize * Op::COUNT + Op::StoreLocal as usize] = 4;
        pairs[Op::StoreLocal as usize * Op::COUNT + Op::Return as usize] = 4;
        pairs[Op::LoadLocal as usize * Op::COUNT + Op::LoadLocal as usize] = 6;
        pairs[Op::LoadLocal as usize * Op::COUNT + Op::Return as usize] = 6;
        let mut other_program_pairs = vec![0; PAIRS];
        other_program_pairs[Op::LoadLocal as usize * Op::COUNT + Op::StoreLocal as usize] = 40;
        Profile {
            pair_sites: FxHashMap::from_iter([
                ((0, 0, 0), 4),
                ((0, 0, 1), 4),
                ((0, 1, 0), 6),
                ((0, 1, 1), 6),
                ((1, 0, 0), 40),
            ]),
            site_counts: vec![vec![vec![5, 4, 4], vec![7, 6, 6]], vec![vec![45, 40, 0]]],
            opcodes: vec![vec![]],
            dispatched_opcodes: vec![vec![]],
            pairs: vec![pairs, other_program_pairs],
            ..Profile::default()
        }
    }

    #[test]
    fn partitions_pairs_and_nonsequential_boundaries_by_dispatch_class() {
        let mut program =
            crate::Engine::specialize("function second() {}", "dispatch-pair-census.js").unwrap();
        install_census_bodies(&mut program);
        let matrix = derive(&census_profile(), 0, &program);
        assert_eq!(matrix.boundaries[0][Op::LoadLocal as usize], 1);
        assert_eq!(matrix.boundaries[0][Op::Return as usize], 4);
        assert_eq!(matrix.boundaries[1][Op::LoadLocal as usize], 1);
        assert_eq!(matrix.boundaries[1][Op::Return as usize], 6);
    }
}
