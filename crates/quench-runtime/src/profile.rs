mod dependencies;
mod dispatch_opcodes;
#[cfg(feature = "profile-aggregate")]
mod dispatch_pairs;
#[cfg(feature = "profile-field-primitives")]
pub(crate) mod field_primitives;
#[cfg(feature = "profile-aggregate")]
mod instruction_words;
#[cfg(feature = "profile-aggregate")]
pub(crate) use instruction_words::fits as instruction_word_domains_fit;
mod call_kinds;
#[cfg(feature = "profile-aggregate")]
mod method_cache;
#[cfg(feature = "profile-aggregate")]
mod regional;
#[cfg(feature = "profile-aggregate")]
mod root_maps;
mod virtual_opcode;
pub use call_kinds::{CallSource, TerminalCall};
#[cfg(any(feature = "profile-aggregate", feature = "profile-memory"))]
mod size_histogram;
#[cfg(any(feature = "profile-aggregate", feature = "profile-memory"))]
pub(crate) use size_histogram::{SIZE_BUCKETS, size_bucket};

mod binary_and_index_paths;
mod callee_targets;
mod dispatch_census_reports;
mod opcode_counts;
mod transition_caches;

#[cfg(feature = "profile-aggregate")]
const BINARY_OPERATOR_COUNT: usize = oxc_ast::ast::BinaryOperator::Instanceof as usize + 1;

#[derive(Clone, Copy)]
#[repr(usize)]
pub enum BinaryValuePath {
    Fallback,
    IntegerFastPath,
    NumberFastPath,
}

#[cfg(feature = "profile-aggregate")]
impl BinaryValuePath {
    const COUNT: usize = Self::NumberFastPath as usize + 1;
    const NAMES: [&'static str; Self::COUNT] =
        ["fallback", "integer_fast_path", "number_fast_path"];
}

#[cfg(feature = "profile-aggregate")]
fn ensure_program_counter(
    counters: &mut Vec<Vec<u64>>,
    program: u32,
    length: usize,
) -> &mut Vec<u64> {
    let program = program as usize;
    if counters.len() <= program {
        counters.resize_with(program + 1, Vec::new);
    }
    let counts = &mut counters[program];
    if counts.len() < length {
        counts.resize(length, 0);
    }
    counts
}

#[cfg(feature = "profile-aggregate")]
fn increment_program_counter(counters: &mut Vec<Vec<u64>>, program: u32, index: usize) {
    let counts = ensure_program_counter(counters, program, index + 1);
    counts[index] = counts[index].saturating_add(1);
}

#[cfg(feature = "profile-aggregate")]
#[derive(Default)]
pub(crate) struct Profile {
    pub opcodes: Vec<Vec<u64>>,
    pub dispatched_opcodes: Vec<Vec<u64>>,
    pub pairs: Vec<Vec<u64>>,
    pub pair_sites: rustc_hash::FxHashMap<(u32, u32, u32), u64>,
    pub last_locations: Vec<Option<(u32, u32, usize, usize)>>,
    /// The location before `last_locations`, for feature-only dynamic triple
    /// counts at straight-line bytecode sites.
    pub prior_locations: Vec<Option<(u32, u32, usize, usize)>>,
    pub triple_sites: rustc_hash::FxHashMap<(u32, u32, u32), u64>,
    pub functions: Vec<Vec<u64>>,
    pub site_counts: Vec<Vec<Vec<u64>>>,
    pub object_literal_site_counts: rustc_hash::FxHashMap<(u32, u32, usize), u64>,
    pub object_literal_dispatch_counts: rustc_hash::FxHashMap<(u32, usize), u64>,
    pub regional_binary_inputs: rustc_hash::FxHashMap<(u32, u32, u32), [u64; 2]>,
    pub gc_frame_pcs: rustc_hash::FxHashMap<(u32, u32, u32, bool), u64>,
    pub allocations: u64,
    pub collections: u64,
    pub peak_live: u64,
    pub peak_survivors: u64,
    pub max_gc_threshold: u64,
    pub shape_transition_hits: u64,
    pub shape_transition_misses: u64,
    #[cfg(feature = "profile-aggregate")]
    pub dictionary_transitions: [u64; crate::vm::DictionaryTrigger::COUNT],
    pub dynamic_atoms: u64,
    pub dynamic_string_hits: u64,
    pub dynamic_string_misses: u64,
    pub string_concats: [u64; 2],
    pub concat_operand_shapes: [[u64; 3]; 2],
    pub concat_result_shapes: [u64; 2],
    pub concat_size_buckets: [u64; SIZE_BUCKETS],
    pub max_concat_bytes: u64,
    pub concat_cache_hits: u64,
    pub concat_cache_misses: u64,
    pub field_cache_hits: u64,
    pub field_cache_misses: u64,
    pub field_cache_tiers: [u64; 3],
    pub field_cache_depths: [u64; 3],
    #[cfg(feature = "profile-field-primitives")]
    pub field_primitives: field_primitives::Census,
    pub method_cache_hits: u64,
    pub method_cache_misses: u64,
    pub method_cache_tiers: [u64; 3],
    pub method_cache_refills: [u64; 3],
    pub method_cache_same_targets: [u64; 2],
    pub method_cache_cleared: [u64; 2],
    pub method_cache_dead_after_gc: u64,
    pub operand_tags: [u64; crate::bytecode::OperandKind::COUNT],
    pub binary_ops: [u64; BINARY_OPERATOR_COUNT],
    pub binary_operand_modes: Vec<u64>,
    pub binary_value_paths: [[[[u64; BinaryValuePath::COUNT]; crate::value::ProfileKind::COUNT];
        crate::value::ProfileKind::COUNT]; BINARY_OPERATOR_COUNT],
    pub method_argc: [u64; 9],
    pub call_sources: [u64; CallSource::COUNT],
    pub call_targets: [u64; 3],
    pub call_target_argc: [[u64; 9]; 3],
    pub terminal_calls: [u64; TerminalCall::COUNT],
    pub index_gets: [u64; 8],
    pub index_sets: [u64; 8],
    pub index_dispatches: [u64; 4],
    pub array_write_ownership: [u64; 2],
    pub numeric_binary_paths: [[u64; BINARY_OPERATOR_COUNT]; 3],
    pub branch_values: [[u64; 6]; 2],
    #[cfg(feature = "profile-trace")]
    pub trace: Vec<u8>,
}

#[cfg(feature = "profile-aggregate")]
struct ObjectLiteralSiteExecution {
    function: usize,
    pc: usize,
    dispatch_op: crate::bytecode::Op,
    site_op: crate::bytecode::Op,
    site: usize,
    key_count: usize,
    executions: u64,
}

/// The op an instruction dispatches as and the index it names: a superinstruction's own index,
/// or the object site of a returning object literal.
#[cfg(feature = "profile-aggregate")]
fn literal_dispatch(
    encoded: crate::bytecode::Instr,
    function: &crate::bytecode::Function,
) -> Option<(crate::bytecode::Op, usize)> {
    if encoded.is_wide() {
        let instruction = function.widened(encoded);
        match instruction.op() {
            crate::bytecode::SUPER_CONST_ARRAY_OBJECT => {
                Some((instruction.op(), instruction.superinstruction_index()))
            }
            op if op
                .traits()
                .has(crate::bytecode::Traits::RETURNING_OBJECT_LITERAL) =>
            {
                Some((op, instruction.object_site_index()))
            }
            _ => None,
        }
    } else {
        match encoded.op() {
            crate::bytecode::SUPER_CONST_ARRAY_OBJECT => {
                Some((encoded.op(), encoded.superinstruction_index()))
            }
            op if op
                .traits()
                .has(crate::bytecode::Traits::RETURNING_OBJECT_LITERAL) =>
            {
                Some((op, encoded.object_site_index()))
            }
            _ => None,
        }
    }
}

#[cfg(feature = "profile-aggregate")]
fn object_literal_site(
    encoded: crate::bytecode::Instr,
    function: &crate::bytecode::Function,
    program: &crate::bytecode::ResidualProgram,
) -> Option<(crate::bytecode::Op, crate::bytecode::Op, usize)> {
    let (op, site) = literal_dispatch(encoded, function)?;
    let object = (op == crate::bytecode::SUPER_CONST_ARRAY_OBJECT)
        .then(|| program.superinstructions[site].wide)
        .map(|[.., object]| object);
    let site_op = object.map_or(op, |instruction| instruction.op());
    let site = object.map_or(site, |instruction| instruction.object_site_index());
    Some((op, site_op, site))
}

#[cfg(feature = "profile-aggregate")]
fn object_literal_site_executions(
    profile: &Profile,
    program_id: u32,
    program: &crate::bytecode::ResidualProgram,
) -> Vec<ObjectLiteralSiteExecution> {
    let mut sites = Vec::new();
    for (function_id, function) in program
        .functions
        .iter()
        .enumerate()
        .filter_map(|(id, slot)| slot.record().map(|function| (id, function)))
    {
        for (pc, encoded) in function.code.iter().copied().enumerate() {
            let Some((dispatch_op, site_op, site)) =
                object_literal_site(encoded, function, program)
            else {
                continue;
            };
            sites.push(ObjectLiteralSiteExecution {
                function: function_id,
                pc,
                dispatch_op,
                site_op,
                site,
                key_count: program.object_sites[site].atoms.len(),
                executions: profile
                    .object_literal_site_counts
                    .get(&(program_id, function_id as u32, pc))
                    .copied()
                    .unwrap_or_default(),
            });
        }
    }
    sites
}

#[cfg(not(any(feature = "profile-aggregate", feature = "profile-field-primitives")))]
#[derive(Default)]
pub struct Profile;

#[cfg(all(
    feature = "profile-field-primitives",
    not(feature = "profile-aggregate")
))]
#[derive(Default)]
pub(crate) struct Profile {
    pub field_primitives: field_primitives::Census,
}

#[cfg(all(test, feature = "profile-aggregate"))]
mod tests {
    use super::Profile;
    use crate::staged::{BINARY_ROW, LOCAL_LOAD_ROW, NUMERIC_ADD_ROW, Operation};

    #[test]
    fn physical_dispatch_counts_exclude_virtual_fusion_steps() {
        let mut profile = Profile::default();
        profile.opcode(NUMERIC_ADD_ROW as usize, 0, 0, 0, 0);
        profile.virtual_opcode(0, BINARY_ROW as usize);

        assert_eq!(profile.dispatched_opcodes[0][NUMERIC_ADD_ROW as usize], 1);
        assert_eq!(profile.dispatched_opcodes[0][BINARY_ROW as usize], 0);
        assert_eq!(profile.opcodes[0][BINARY_ROW as usize], 1);
    }

    #[test]
    fn physical_sites_are_scoped_to_their_residual_program() {
        let mut profile = Profile::default();
        profile.opcode(LOCAL_LOAD_ROW as usize, 0, 0, 0, 0);
        profile.opcode(Operation::<u64, ()>::RETURN_ROW as usize, 1, 1, 0, 0);

        assert_eq!(profile.site_counts[0][0][0], 1);
        assert_eq!(profile.site_counts[1][0][0], 1);
        assert_eq!(profile.dispatched_opcodes[0][LOCAL_LOAD_ROW as usize], 1);
        assert_eq!(
            profile.dispatched_opcodes[1][Operation::<u64, ()>::RETURN_ROW as usize],
            1
        );
    }
}
