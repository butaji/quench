//! Derivation of a lane view's string-case filters: once per view, never per operation.
//! Candidates group by signature in source order; each group takes one bucket of an
//! open-addressed table within the probe budget, or the original selector stays.
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// Each constant's case with its signature in source order, and the lengths a query
/// matching one of them may have.
struct Candidates {
    cases: Vec<(u64, Case)>,
    short_lengths: u64,
    max_length: usize,
}

/// The candidates of `values`, or `None` when one is no resolved flat string.
fn candidates(
    heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
    values: &[Value],
) -> Option<Candidates> {
    let mut candidates = Candidates {
        cases: Vec::with_capacity(values.len()),
        short_lengths: 0,
        max_length: 0,
    };
    for (index, &value) in values.iter().enumerate() {
        let record = value.direct_string_index()?;
        // SAFETY: the constant run retains this resolved string identity.
        let text = unsafe { heap.string_record_by_id(record) };
        let length = text.len();
        candidates.cases.push((
            signature(text, length)?,
            Case {
                index: index as u16,
                record,
            },
        ));
        candidates.short_lengths |= short_length_bit(length).unwrap_or(0);
        candidates.max_length = candidates.max_length.max(length);
    }
    Some(candidates)
}

/// Places `bucket` at the first empty slot its probe sequence reaches, or `None` past
/// the probe budget.
fn place(buckets: &mut [Bucket], bucket: Bucket) -> Option<()> {
    let mask = buckets.len() - 1;
    let base = bucket_index(bucket.key, mask);
    let slot = (0..MAX_BUCKET_PROBES)
        .map(|probe| (base + probe) & mask)
        .find(|&slot| buckets[slot].count == EMPTY_BUCKET_COUNT)?;
    buckets[slot] = bucket;
    Some(())
}

/// Appends `group`'s distinct records to `cases`, each at its first source position, and
/// returns its bucket, or `None` when more than the comparison budget remain.
fn kept_group(group: &[(u64, Case)], cases: &mut Vec<Case>) -> Option<Bucket> {
    let first = cases.len();
    for &(_, case) in group {
        // Equal constants share a record; retain only their first source position.
        if !cases[first..].iter().any(|kept| kept.record == case.record) {
            cases.push(case);
        }
    }
    let count = cases.len() - first;
    (count <= MAX_CASE_COMPARISONS).then(|| Bucket {
        key: group[0].0,
        first: first as u32,
        count: count as u16,
    })
}

#[quench_macros::ext(StringCaseFilterOpsX3)]
impl StringCaseFilter {
    fn new(
        heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
        start: u32,
        values: &[Value],
    ) -> Option<Self> {
        let Candidates {
            mut cases,
            short_lengths,
            max_length,
        } = candidates(heap, values)?;
        // Stable, so each group keeps its source order.
        cases.sort_by_key(|&(key, _)| key);
        let same_signature = |left: &(u64, Case), right: &(u64, Case)| left.0 == right.0;
        let capacity =
            (cases.chunk_by(same_signature).count() * BUCKET_CAPACITY_FACTOR).next_power_of_two();
        let mut buckets = vec![Bucket::default(); capacity].into_boxed_slice();
        let mut kept = Vec::with_capacity(cases.len());
        for group in cases.chunk_by(same_signature) {
            place(&mut buckets, kept_group(group, &mut kept)?)?;
        }
        Some(Self {
            start,
            short_lengths,
            max_length,
            buckets,
            cases: kept.into_boxed_slice(),
        })
    }
}

/// The filter of the string-case selector `instruction` over its constant range in `constants`. The range is the one
/// `operand_in_lane` validated before installing the selector.
fn selector_filter(
    heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
    constants: &[Value],
    instruction: &WideInstruction,
) -> Option<StringCaseFilter> {
    let start = instruction.imm();
    (start as usize)
        .checked_add(usize::from(instruction.b()))
        .and_then(|end| constants.get(start as usize..end))
        .and_then(|cases| StringCaseFilter::new(heap, start, cases))
}

/// Replaces each string-case selector of `records` (decoded as `decoded`) whose constants
/// admit a filter with the filtered selector, and returns the filters the records point into.
// HAND-WRITTEN [Meaning StringCaseIndex]
// Why: matches the StringCaseIndex meaning by hand to pick string-case filters for each record.
// Delete by: a string-case meaning query on the staged row (staged/strings.rs) should produce these filters.
pub(crate) fn specialize(
    heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
    constants: &[Value],
    decoded: &[WideInstruction],
    records: &mut [LaneInstruction],
) -> Box<[StringCaseFilter]> {
    let mut filters = Vec::new();
    let mut sites = Vec::new();
    for (pc, instruction) in decoded.iter().enumerate() {
        if !quench_runtime::staged::meaning::means(
            instruction,
            quench_runtime::staged::meaning::Meaning::StringCaseIndex,
        ) {
            continue;
        }
        let Some(filter) = selector_filter(heap, constants, instruction) else {
            continue;
        };
        filters.push(filter);
        sites.push(pc);
    }
    let filters = filters.into_boxed_slice();
    for (pc, filter) in sites.into_iter().zip(filters.iter()) {
        records[pc].operand = LaneOperand {
            string_case_filter: filter,
        };
        records[pc].handler = generated_row!(
            quench_runtime::staged::STRING_CASE_INDEX_ROW,
            super::super::ACC_NONE,
            super::super::lane_frame::FLAG_CASE_FILTER
        ) as *const ();
    }
    filters
}
