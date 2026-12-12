//! The layout decodes outside `staged`: the native tiers' reads of an object or narrow layout's
//! bits, counted per file so the count only goes down.

/// Hand-written decodes of the object and narrow layouts outside `staged`, per native-tier
/// file: each is a second home of a rule `staged` owns (AGENTS.md, manifesto 4). The counts
/// only go down; a new decode belongs in `staged` as an operation every tier runs.
const LAYOUT_DECODES: &[(&str, &str, usize)] = &[
    (
        "compiled.rs",
        include_str!("../../../../quench-runtime-engine/src/compiled.rs"),
        0,
    ),
    (
        "compiled/osr_loop.rs",
        include_str!("../../../../quench-runtime-engine/src/compiled/osr_loop.rs"),
        0,
    ),
    (
        "compiled/object_slots.rs",
        include_str!("../../../../quench-runtime-engine/src/compiled/object_slots.rs"),
        0,
    ),
    (
        "js_compiled.rs",
        include_str!("../../../../quench-runtime-engine/src/js_compiled.rs"),
        0,
    ),
    (
        "dispatch_fast.rs",
        include_str!("../../../../quench-runtime-engine/src/dispatch_fast.rs"),
        0,
    ),
    (
        "vm/field_overflow.rs",
        include_str!("../../../src/vm/field_overflow.rs"),
        0,
    ),
    (
        "vm/object.rs",
        include_str!("../../../src/vm/object.rs"),
        0,
    ),
];

/// The layout facts whose use is a decode: the bits a reader tests to learn a storage form or
/// a narrow value's meaning.
const LAYOUT_TOKENS: &[&str] = &[
    "extras_tag_mask",
    "inline_storage_mask",
    "storage_start_mask",
    "NarrowLayout::INTEGER_FLAG",
    "NarrowLayout::CODE_SHIFT",
    "proto_mask",
    "proto_record_base",
    // A field cache entry's receiver-and-holder key (`FieldCacheWords::pair_key`).
    "u64::from(receiver) << u32::BITS",
];

#[test]
fn staged_coverage_layout_decodes_outside_staged_only_shrink() {
    for (file, source, allowed) in LAYOUT_DECODES {
        let found: usize = LAYOUT_TOKENS
            .iter()
            .map(|token| source.matches(token).count())
            .sum();
        assert!(
            found <= *allowed,
            "{file} decodes object or narrow layouts {found} times (allowed {allowed}): route the read through `staged`"
        );
        assert!(
            found >= *allowed,
            "{file} now decodes layouts {found} times, below {allowed}: lower its allowance in LAYOUT_DECODES"
        );
    }
}
