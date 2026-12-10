#![cfg(feature = "profile-aggregate")]

use super::Profile;
use crate::bytecode::{DispatchClass, Op, ResidualProgram};

pub(super) fn derive(
    profile: &Profile,
    program_id: u32,
    program: &ResidualProgram,
) -> [[u64; Op::COUNT]; 2] {
    let mut counts = [[0; Op::COUNT]; 2];
    let program_sites = profile
        .site_counts
        .get(program_id as usize)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    for (function_id, function) in program
        .functions
        .iter()
        .enumerate()
        .filter_map(|(id, slot)| slot.record().map(|function| (id, function)))
    {
        let class = usize::from(function.dispatch == DispatchClass::Numeric);
        let sites = program_sites
            .get(function_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        for (pc, instruction) in function.code.iter().enumerate() {
            let op = function.op_of(*instruction);
            counts[class][op as usize] += sites.get(pc).copied().unwrap_or(0);
        }
    }
    counts
}

pub(super) fn report(profile: &Profile, program_id: u32, program: &ResidualProgram) {
    let counts = derive(profile, program_id, program);
    assert_physical_total(profile, program_id, &counts);
    let virtual_counts = virtual_counts(profile, program_id, &counts);
    eprint!(",\"dispatch_opcode_targets\":{{");
    for (class, (name, row)) in [
        ("general", counts[0]),
        ("numeric", counts[1]),
        ("virtual", virtual_counts),
    ]
    .into_iter()
    .enumerate()
    {
        if class > 0 {
            eprint!(",");
        }
        write_row(name, &row);
    }
    eprint!("}}");
}

fn assert_physical_total(profile: &Profile, program_id: u32, counts: &[[u64; Op::COUNT]; 2]) {
    let sites = profile
        .site_counts
        .get(program_id as usize)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let physical_total = sites.iter().flatten().sum::<u64>();
    assert_eq!(
        counts.iter().flatten().sum::<u64>(),
        physical_total,
        "dispatch/opcode matrix lost physical executions"
    );
}

fn virtual_counts(
    profile: &Profile,
    program_id: u32,
    counts: &[[u64; Op::COUNT]; 2],
) -> [u64; Op::COUNT] {
    let semantic = profile
        .opcodes
        .get(program_id as usize)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut virtual_counts = [0; Op::COUNT];
    for opcode in 0..Op::COUNT {
        virtual_counts[opcode] = semantic
            .get(opcode)
            .copied()
            .unwrap_or(0)
            .checked_sub(counts[0][opcode] + counts[1][opcode])
            .unwrap_or_else(|| panic!("physical count exceeds semantic {}", Op::NAMES[opcode]));
    }
    virtual_counts
}

fn write_row(name: &str, row: &[u64; Op::COUNT]) {
    eprint!("\"{name}\":{{");
    for (opcode, count) in row.iter().enumerate() {
        if opcode != 0 {
            eprint!(",");
        }
        eprint!("\"{}\":{}", Op::NAMES[opcode], count);
    }
    eprint!("}}");
}
