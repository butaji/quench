//! The census's metrics: what each counts, where, and which way it moves toward done.

use super::{Direction, Extract, Metric, Source, extract};

/// The tier policy's own files: the one home that may read the mode (TOD-2456).
const MODE_POLICY: &[&str] = &[
    "crates/quench-runtime/src/jit_mode.rs",
    "crates/quench-runtime/src/vm/tier_policy.rs",
    "crates/quench-runtime/src/vm/tier_policy/modes.rs",
    "crates/quench-runtime/src/vm/tier_machine.rs",
    "crates/quench-runtime-engine/src/compiled/admission.rs",
];

const COMPILED: &str = "crates/quench-runtime-engine/src/compiled";
const LOWERING_FRAGMENTS: &[&str] = &["lower", "region"];
const RUNTIME: &str = "crates/quench-runtime/src";
const ENGINE: &str = "crates/quench-runtime-engine/src";
/// The expensive fallbacks the corpus reaches (quench-gate step `fallbacks`), one `kind operation (reason)` per line.
const FALLBACKS: &str = "crates/quench-tier-corpus/fallbacks.txt";
const TIER_ORDER: &str = "crates/quench-tier-corpus/tier_order.txt";
const TIER_INVERSIONS: &str = "crates/quench-tier-corpus/tier_inversions.txt";
const DEFAULT_INVERSIONS: &str = "crates/quench-tier-corpus/tier_inversions_default.txt";
const LANE_DISPATCH: &str = "crates/quench-runtime-engine/src/dispatch_fast";

pub(super) const METRICS: &[Metric] = &[
    // TOD-2417 (check once, facts travel, rows trust them): every guard a staged row takes itself is a re-check
    // a fact could carry instead; shrinks as rows take proof tokens (`staged::proof`) and held dependencies.
    Metric {
        name: "staged_rechecks",
        direction: Direction::Down,
        sources: &[Source::Tree("crates/quench-runtime/src/staged", &[])],
        extract: Extract::Text(extract::staged_rechecks),
    },
    // TOD-2417 (one handler definition for every tier): each place the u-jit composes Emit-stage words itself, instead
    // of running a staged row, is a second home of semantics the tiers can disagree on. Target 0.
    Metric {
        name: "hand_lowerings",
        direction: Direction::Down,
        // The lane-region lowering it counted is deleted; the residual compiler reports its own hand share
        // (`aot::residual` provenance), so this stays at 0 until a hand lowering returns here.
        sources: &[],
        extract: Extract::Text(extract::hand_lowerings),
    },
    // TOD-2417 step 2: a second row for one fact (`char_code_at_within` beside `char_code_at`) restates a row; the
    // fact folds the check into the one row instead. Target 0.
    Metric {
        name: "variant_rows",
        direction: Direction::Down,
        sources: &[Source::Tree("crates/quench-runtime/src/staged", &[])],
        extract: Extract::Text(extract::variant_rows),
    },
    // TOD-2417 step 3: a staged row's call into a helper no tier specializes (`vm_step`, `call_out`, `call_helper`,
    // `call_native`) is a hole in the projection. Target 0.
    Metric {
        name: "opaque_helper_calls",
        direction: Direction::Down,
        sources: &[Source::Tree("crates/quench-runtime/src/staged", &[])],
        extract: Extract::Text(extract::opaque_helper_calls),
    },
    // TOD-2417 step 3: raw memory lines written by hand in the stencils (not projected from a staged row). Target 0.
    Metric {
        name: "bjit_stencil_lines",
        direction: Direction::Down,
        sources: &[Source::Tree("crates/quench-bjit/stencils", &[])],
        extract: Extract::Text(extract::bjit_stencil_lines),
    },
    Metric {
        name: "opcodes",
        direction: Direction::Informational,
        sources: &[Source::File("crates/quench-runtime/src/bytecode.rs")],
        extract: Extract::Syntax(extract::opcode_variants),
    },
    Metric {
        name: "opcodes_with_staged_operation",
        direction: Direction::Up,
        sources: &[Source::File("crates/quench-runtime/src/bytecode.rs")],
        extract: Extract::Syntax(extract::staged_opcodes),
    },
    Metric {
        name: "derivation_debt_lines",
        direction: Direction::Down,
        sources: &[Source::File(
            "crates/quench-runtime/src/staged/derivation_debt.txt",
        )],
        extract: Extract::Text(extract::text_lines),
    },
    Metric {
        name: "tier_opcode_arms",
        direction: Direction::Down,
        sources: &[
            Source::File("crates/quench-runtime-engine/src/compiled/lane_unit.rs"),
            Source::File("crates/quench-runtime-engine/src/compiled/osr_loop.rs"),
            Source::File("crates/quench-runtime-engine/src/compiled.rs"),
            Source::File("crates/quench-runtime-engine/src/js_compiled.rs"),
            Source::File("crates/quench-runtime-engine/src/compiled/base_region/decode.rs"),
            Source::Tree(COMPILED, LOWERING_FRAGMENTS),
        ],
        extract: Extract::Syntax(extract::opcode_arms),
    },
    Metric {
        name: "frame_structs",
        direction: Direction::Down,
        sources: &[
            Source::Tree("crates/quench-runtime/src/vm", &[]),
            Source::Tree("crates/quench-runtime-engine/src", &[]),
        ],
        extract: Extract::Syntax(extract::frame_structs),
    },
    Metric {
        name: "exit_mechanisms",
        direction: Direction::Down,
        sources: &[
            Source::File("crates/quench-runtime-engine/src/compiled.rs"),
            Source::Tree(COMPILED, &[]),
        ],
        extract: Extract::Syntax(extract::exit_mechanisms),
    },
    Metric {
        name: "tier_policy_constants",
        direction: Direction::Down,
        sources: &[Source::File("crates/quench-runtime/src/vm/tier_policy.rs")],
        extract: Extract::Syntax(extract::tier_policy_literals),
    },
    Metric {
        name: "entry_kinds",
        direction: Direction::Down,
        sources: &[
            Source::File("crates/quench-runtime-engine/src/compiled.rs"),
            Source::Tree(COMPILED, &[]),
        ],
        extract: Extract::Syntax(extract::entry_uses),
    },
    Metric {
        name: "untagged_memory_accesses",
        direction: Direction::Down,
        sources: &[Source::Tree(COMPILED, &[])],
        extract: Extract::Syntax(extract::untagged_memory_accesses),
    },
    Metric {
        name: "stencil_opcodes",
        direction: Direction::Up,
        sources: &[Source::File(
            "crates/quench-runtime-engine/src/compiled/base_region/decode.rs",
        )],
        extract: Extract::Syntax(extract::decoder_classes),
    },
    Metric {
        name: "fact_homes",
        direction: Direction::Down,
        sources: &[Source::Tree(RUNTIME, &[]), Source::Tree(ENGINE, &[])],
        extract: Extract::Syntax(extract::fact_homes),
    },
    Metric {
        name: "epoch_fields",
        direction: Direction::Down,
        sources: &[Source::Tree(RUNTIME, &[]), Source::Tree(ENGINE, &[])],
        extract: Extract::Syntax(extract::epoch_fields),
    },
    Metric {
        name: "guest_reentries",
        direction: Direction::Down,
        sources: &[Source::Tree(RUNTIME, &[]), Source::Tree(ENGINE, &[])],
        extract: Extract::Syntax(extract::guest_reentries),
    },
    Metric {
        name: "wall_clock_reads",
        direction: Direction::Down,
        sources: &[Source::Tree(RUNTIME, &[]), Source::Tree(ENGINE, &[])],
        extract: Extract::Syntax(extract::wall_clock_reads),
    },
    Metric {
        name: "mode_reads_outside_policy",
        direction: Direction::Down,
        sources: &[Source::Outside(RUNTIME, MODE_POLICY), Source::Outside(ENGINE, MODE_POLICY)],
        extract: Extract::Syntax(extract::mode_reads),
    },
    Metric {
        name: "stable_epoch_reads",
        direction: Direction::Down,
        sources: &[Source::Tree(RUNTIME, &[]), Source::Tree(ENGINE, &[])],
        extract: Extract::Syntax(extract::stable_epoch_reads),
    },
    Metric {
        name: "tier_runtime_internals",
        direction: Direction::Down,
        sources: &[
            Source::Tree(ENGINE, &[]),
            Source::Tree("crates/quench-bjit/src", &[]),
            Source::Tree("crates/quench-bjit/stencils", &[]),
            Source::File("crates/quench-runtime/src/tier_surface.rs"),
        ],
        extract: Extract::Text(extract::runtime_internals),
    },
    Metric {
        name: "fallback_jit_rejects",
        direction: Direction::Down,
        sources: &[Source::File(FALLBACKS)],
        extract: Extract::Text(extract::fallback_jit_rejects),
    },
    Metric {
        name: "fallback_helper_calls",
        direction: Direction::Down,
        sources: &[Source::File(FALLBACKS)],
        extract: Extract::Text(extract::fallback_helper_calls),
    },
    Metric {
        name: "fallback_deopts",
        direction: Direction::Down,
        sources: &[Source::File(FALLBACKS)],
        extract: Extract::Text(extract::fallback_deopts),
    },
    Metric {
        name: "fallback_opaque_natives",
        direction: Direction::Down,
        sources: &[Source::File(FALLBACKS)],
        extract: Extract::Text(extract::fallback_opaque_natives),
    },
    Metric {
        name: "tier_order_violations",
        direction: Direction::Down,
        sources: &[Source::File(TIER_ORDER)],
        extract: Extract::Text(extract::text_lines),
    },
    // The per-op tier ladder (quench-gate step `ir-budget`): ops b-jit runs in more than the
    // interpreter, and ops the default mode runs in more than b-jit.
    Metric {
        name: "tier_inversions_b_jit",
        direction: Direction::Down,
        sources: &[Source::File(TIER_INVERSIONS)],
        extract: Extract::Text(extract::text_lines),
    },
    Metric {
        name: "tier_inversions_default",
        direction: Direction::Down,
        sources: &[Source::File(DEFAULT_INVERSIONS)],
        extract: Extract::Text(extract::text_lines),
    },
    Metric {
        name: "lane_dispatch_lines",
        direction: Direction::Down,
        sources: &[
            Source::File("crates/quench-runtime-engine/src/dispatch_fast.rs"),
            Source::Tree(LANE_DISPATCH, &[]),
        ],
        extract: Extract::Text(extract::text_lines),
    },
    // The duplication guards' allowances (SSOT 2, TOD-2232), each shrink-only in its own test: the
    // hand copies of a JS meaning (`semantics_duplication.rs`), the opcode and family names of the
    // derivation debt (`coverage.rs`), and the fixpoint drivers beside `dataflow::solve` (`fixpoint_drivers.rs`).
    Metric {
        name: "semantics_debt_lines",
        direction: Direction::Down,
        sources: &[Source::File(
            "crates/quench-runtime/src/staged/semantics_debt.txt",
        )],
        extract: Extract::Text(extract::text_lines),
    },
    Metric {
        name: "opcode_name_debt",
        direction: Direction::Down,
        sources: &[Source::File(
            "crates/quench-runtime/src/staged/derivation_debt.txt",
        )],
        extract: Extract::Text(extract::opcode_name_debt),
    },
    Metric {
        name: "fixpoint_drivers",
        direction: Direction::Down,
        sources: &[Source::File(
            "crates/quench-runtime/src/staged/fixpoint_debt.txt",
        )],
        extract: Extract::Text(extract::debt_total),
    },
];
