//! The exit protocol: how native code says where and why it left, written once.
//!
//! A run ends with a status and a result word. `LaneExit::read` is the only decoder of that
//! pair, for lane bodies, loop regions and bare stencil regions alike (a leave's status is
//! `NATIVE_JS_STOPPED`, entry thunks of stencil regions included); `LaneExit::word` is
//! the only encoder of a leave word, for every tier that emits one. A leave word holds its
//! `ExitKind` in its top bits and the leave's place below: a caller PC, or an inlined frame
//! and its callee PC. `ExitTable` interns, per compiled unit, each leave's `ExitSig` (the
//! kind and the values live across it) and its `ExitSite` (sig, place, dense site id).
//!
//! The b-jit leave stubs (`base_region::link`) emit `LaneExit::Entry.word()` and so share the
//! encoding; their per-stub tables are not built from an `ExitTable` (documented adapter).

use super::{LaneExit, LoopRegion};
use quench_rows::session::Outcome;
use quench_rows::session::{CalleeRuns, Session};
use quench_runtime::dense_map::find_or_push;
use quench_runtime::value::Value;
use quench_runtime::vm::engine_types::{FrameFacts, FrameMap, Home};

pub use quench_runtime::vm::engine_types::ExitKind;

#[quench_macros::ext(ExitKindOps1)]
impl ExitKind {
    const PLACE_MASK: u64 = (1 << Self::SHIFT) - 1;
    /// An inlined leave's frame index sits above its callee PC.
    const FRAME_SHIFT: u32 = u32::BITS;
    const PC_MASK: u64 = u32::MAX as u64;

    #[inline]
    fn of(word: u64) -> Self {
        Self::KINDS[(word >> Self::SHIFT) as usize]
    }
}

// The b-jit's callee leave word is this protocol's: one encoding, two crates.
const _: () = assert!(ExitKind::Callee.word(0) == quench_facts::call_record::CALLEE_EXIT);

#[quench_macros::ext(LaneExitOps2)]
impl LaneExit {
    /// Whether it leaves at an instruction: a PC of the body's function or of a callee it inlined.
    pub fn at_place(self) -> bool {
        matches!(self, Self::At(_) | Self::Inlined { .. })
    }

    /// Whether the run ended the activation, by its return or by an exception, rather than
    /// leaving it to the lane.
    #[inline]
    pub fn completes(self) -> bool {
        matches!(self, Self::Returned { .. } | Self::Threw { .. })
    }
    /// The word a leave is emitted as; a completion is a status, which has none.
    pub fn word(self) -> u64 {
        match self {
            Self::At(pc) => ExitKind::At.word(pc as u64),
            Self::Inlined { frame, pc } => {
                ExitKind::Inlined.word((frame as u64) << ExitKind::FRAME_SHIFT | u64::from(pc))
            }
            Self::Callee => ExitKind::Callee.word(0),
            Self::Entry => ExitKind::Entry.word(0),
            Self::Returned { .. }
            | Self::Threw { .. }
            | Self::Retired { .. }
            | Self::Terminated
            | Self::Stub => {
                unreachable!(
                    "a completion, a retirement, an exception or an unentered call is a status, not a leave word"
                )
            }
        }
    }

    pub fn decode(word: u64) -> Self {
        let place = word & ExitKind::PLACE_MASK;
        match ExitKind::of(word) {
            ExitKind::At => Self::At((place & ExitKind::PC_MASK) as usize),
            ExitKind::Inlined => Self::Inlined {
                frame: (place >> ExitKind::FRAME_SHIFT) as usize,
                pc: (place & ExitKind::PC_MASK) as u32,
            },
            ExitKind::Callee => Self::Callee,
            ExitKind::Entry => Self::Entry,
        }
    }

    /// How a native run that returned `status` and wrote `word` ended: the one reader of the
    /// status word, through the callee's session (`CalleeRuns::complete`). `returned_pc` names the
    /// record that completes the activation, read only then.
    ///
    /// The AOT completion path: the ahead trampoline (`ahead_entry`) returns a completion as
    /// `return_status(pc)`, which is read here as `At(pc)`, and its value is in the entry's result
    /// slot, the `word` the caller passes. `At` carries no value, so the value is read from that
    /// slot by the caller that holds it: `run_js_native_entry`'s linked step (`compiled.rs`).
    pub fn read(
        callee: Session<CalleeRuns>,
        status: u32,
        word: u64,
        returned_pc: impl FnOnce() -> usize,
    ) -> Self {
        match callee.complete(status, word, || returned_pc() as u32) {
            Outcome::Terminated => Self::Terminated,
            Outcome::Returned { pc, value } => Self::Returned {
                pc: pc as usize,
                value: Value::from_bits(value),
            },
            Outcome::Threw { pc } => Self::Threw { pc: pc as usize },
            Outcome::Retired { pc, value } => Self::Retired {
                pc: pc as usize,
                value: Value::from_bits(value),
            },
            Outcome::Exit(word) => Self::decode(word),
            Outcome::NotEntered => Self::Stub,
            // Dispatch reaches an invalid PC only before any instruction ran.
            Outcome::Frame(pc) => Self::At(pc as usize),
            Outcome::Sibling(_)
            | Outcome::Requicken(..)
            | Outcome::Next(_)
            | Outcome::Resume(_) => {
                unreachable!("a status word decodes to a body's outcome, not a call's value")
            }
        }
    }

    /// Whether the run entered nothing: its entry contract failed or the cell held the stub, so
    /// the registers are as the run found them.
    #[inline]
    pub fn entered_nothing(self) -> bool {
        matches!(self, Self::Entry | Self::Stub)
    }

    /// Whether a leave at a caller PC is one of `range`'s (a loop's PCs); other leaves are
    /// inside the loop unless they complete or terminate the run.
    pub fn inside(self, range: std::ops::RangeInclusive<u32>) -> bool {
        match self {
            Self::At(pc) => range.contains(&(pc as u32)),
            Self::Returned { .. } | Self::Threw { .. } | Self::Retired { .. } | Self::Terminated => {
                false
            }
            Self::Inlined { .. } | Self::Callee | Self::Entry | Self::Stub => true,
        }
    }

    /// Whether this is a guard's exit of `region`: a leave at one of the loop's own PCs, which the general path
    /// executes, rather than the jump past the loop the lane resumes at. An inlining region's loop ends at the
    /// caller's latch, not at the region's last instruction.
    pub fn is_guard_of(self, region: &LoopRegion) -> bool {
        let latch = region
            .inlining
            .as_ref()
            .map_or(region.backedge, |inlining| inlining.latch);
        matches!(self, Self::At(_)) && self.inside(region.header..=latch)
    }

    /// Whether the lane resumes the general path past `region` at this leave: a jump past the loop, or the completed
    /// activation the region's call returned from. A guard's exit is not a resume.
    pub fn resumes_past(self, region: &LoopRegion) -> bool {
        match self {
            Self::At(_) => !self.is_guard_of(region),
            Self::Returned { .. } => true,
            Self::Inlined { .. }
            | Self::Callee
            | Self::Terminated
            | Self::Threw { .. }
            | Self::Retired { .. }
            | Self::Entry
            | Self::Stub => false,
        }
    }
}

/// How a loop region's run ended: its exit, in the one vocabulary every tier's leave word
/// decodes to, and whether it ended inside the native frames a callee's entry pushed on the lane
/// stack, where the lane reads and continues it (`dispatch_fast::region_left_in_lane`). Whether a
/// leave at a caller PC is a guard inside the loop or the loop's normal continuation is a
/// function of the region (`LaneExit::is_guard_of`), not a second exit vocabulary.
#[derive(Clone, Copy, Debug)]
pub struct RegionRun {
    pub exit: LaneExit,
    pub nested: bool,
    /// Debits made by this activation, including a budget exit.
    pub backedges: u32,
}

impl RegionRun {
    /// Collect the activation's debits once, including when a callee
    /// left the lane nested. The binding table has no execution state.
    pub(super) fn measured(exit: LaneExit, nested: bool, context: &super::CallContext) -> Self {
        Self {
            exit,
            nested,
            backedges: context.backedges.debits_since(super::osr_loop::REGION_BUDGET),
        }
    }

    /// A run that ended in the region's own activation.
    pub const fn own(exit: LaneExit) -> Self {
        Self {
            exit,
            nested: false,
            backedges: 0,
        }
    }

    /// Whether the run entered nothing: its own entry contract failed, so the registers are as it found them. An
    /// entry leave inside a callee's native frame (the callee's contract failed after the run pushed its frame) is
    /// a leave in that frame at its first record, which the lane resumes there.
    pub fn entered_nothing(&self) -> bool {
        !self.nested && self.exit.entered_nothing()
    }

    /// Whether the run left the region before its loop was done: a guard inside the loop, a leave
    /// in an inlined or entered callee, or a call that made its callee's activation.
    pub fn left(&self, region: &LoopRegion) -> bool {
        self.nested
            || matches!(
                self.exit,
                LaneExit::Inlined { .. } | LaneExit::Callee | LaneExit::Retired { .. }
            )
            || self.exit.is_guard_of(region)
    }
}

pub use quench_runtime::vm::engine_types::ExitSig;

pub use quench_runtime::vm::engine_types::ExitSite;

pub use quench_runtime::vm::engine_types::ExitTable;

pub use quench_runtime::vm::engine_types::{ExitFact};

/// The frame facts a leave at `pc` holds: those `leaves` names there, none where it names no leave.
fn leaf_facts(leaves: &[(u32, FrameFacts)], pc: u32) -> FrameFacts {
    leaves
        .binary_search_by_key(&pc, |(at, _)| *at)
        .map_or_else(|_| FrameFacts::default(), |index| leaves[index].1.clone())
}

#[quench_macros::ext(ExitTableOps1)]
impl ExitTable {
    /// The table of a b-jit body over `code`, its function's: a leave at each caller PC, its fact the
    /// instruction's there, and its sig the frame facts `leaves` names at that PC (`Body::leaves`, ascending by PC).
    /// Sigs are interned: PCs whose facts are equal share one. Leaves inside an inlined callee have no site yet
    /// (TOD-2195 step 4b).
    pub fn of_code(
        code: &[quench_runtime::bytecode::WideInstruction],
        leaves: &[(u32, FrameFacts)],
    ) -> Self {
        let mut sigs = vec![ExitSig {
            kind: ExitKind::At,
            live: FrameMap::default(),
            facts: FrameFacts::default(),
        }];
        // Each caller PC is unique and its leave word sorts in PC order.
        let sites = code
            .iter()
            .enumerate()
            .map(|(pc, instruction)| {
                let id = u32::try_from(pc).expect("a function has fewer PCs than a u32 holds");
                let facts = leaf_facts(leaves, id);
                // The index of the signature holding `facts`, interning a new `At` signature when none does.
                let sig = find_or_push(
                    &mut sigs,
                    |existing| existing.facts == facts,
                    || ExitSig {
                        kind: ExitKind::At,
                        live: FrameMap::default(),
                        facts: facts.clone(),
                    },
                );
                ExitSite {
                    word: LaneExit::At(pc).word(),
                    sig: sig as u32,
                    id,
                    unit_pc: id,
                    fact: ExitFact::of(instruction),
                }
            })
            .collect();
        Self { sigs, sites }
    }

    /// The site at the place `exit` leaves, which only a leave at a PC has.
    pub fn site(&self, exit: LaneExit) -> Option<&ExitSite> {
        if !exit.at_place() {
            return None;
        }
        self.sites
            .binary_search_by_key(&exit.word(), |site| site.word)
            .ok()
            .map(|index| &self.sites[index])
    }

    /// The frame facts the leave `exit` holds (its sig's `facts`); none where the table has no leave there.
    pub fn facts_of(&self, exit: LaneExit) -> FrameFacts {
        self.site(exit)
            .map_or_else(FrameFacts::default, |site| self.sigs[site.sig as usize].facts.clone())
    }

    /// The diagnostic name of the leave `exit` (`QUENCH_LANE_BODY`): its site id and, for an
    /// inlined leave, where its sig stores each live value (`slot>scratch`).
    pub fn describe(&self, exit: LaneExit) -> String {
        let Some(site) = self.site(exit) else {
            return String::new();
        };
        let sig = &self.sigs[site.sig as usize];
        let fact = ExitFact::NAMES[site.fact as usize];
        if sig.kind != ExitKind::Inlined {
            return format!(" s{} {fact}", site.id);
        }
        let stores = sig.live.live.iter().map(|&(slot, home)| {
            let Home::Scratch(at) = home;
            format!("{}>{at}", slot.raw())
        });
        format!(
            " s{} {fact} {}",
            site.id,
            stores.collect::<Vec<_>>().join(",")
        )
    }
}

