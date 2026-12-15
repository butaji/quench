//! The frame lens: the interpreter frame a leave rebuilds, described once at compile time and
//! written by one generic `put`.

use super::*;
use super::frame_handle::{Frame, Live, Retired};
use quench_rows::call_facts::ArgFact;
use quench_rows::optics::Lens;
use crate::bytecode::Register;

/// Where a live value is when its leave happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Home {
    /// An inlined callee's register, which the leave stores to this slot of the entry's
    /// scratch window (`BodyRunContext::scratch`).
    Scratch(u16),
}

/// Where a rebuilt frame resumes: the pc it runs, and whether that pc is a saved continuation
/// (`Frame::pc_is_resume`), which a stack capture reads as the call before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resume {
    /// The call at this pc returned: the frame runs the record after it, as a continuation.
    After(u32),
    /// The frame runs this pc itself, as a continuation: a `yield*` step's call record, or the
    /// record a settling activation suspended after.
    At(u32),
    /// The frame runs this exit record, keeping the continuation flag it has.
    Exit(u32),
}

impl Resume {
    /// The pc the frame runs next.
    pub fn pc(self) -> usize {
        match self {
            Self::After(call) => call as usize + 1,
            Self::At(pc) | Self::Exit(pc) => pc as usize,
        }
    }
}

/// The interpreter frame a leave rebuilds, register by register: each live interpreter register
/// with the home its value is in when the leave happens. A register not listed is dead there and
/// keeps the value it has.
///
/// Laws: after `put`, every listed register holds the value its home gave, and `put` writes no
/// other register.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct FrameMap {
    pub live: Box<[(Register, Home)]>,
}

/// What a frame's registers are proved to hold where it meets code: one `ArgFact` per interpreter register, the fact type a
/// call's arguments carry (`quench_facts::call_facts`). A register not listed is unproven. A leaving body that proved a
/// layout carries it here as data, so the target it resumes into needs no entry compare of that layout.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct FrameFacts {
    pub regs: Box<[(u16, ArgFact)]>,
}

impl FrameFacts {
    /// The facts of the registers `regs` names; the rest are unproven.
    pub fn of(regs: impl IntoIterator<Item = (u16, ArgFact)>) -> Self {
        Self {
            regs: regs.into_iter().collect(),
        }
    }

    /// The fact of `register`: unproven where the frame does not list it.
    pub fn at(&self, register: u16) -> ArgFact {
        self.regs
            .iter()
            .find(|(listed, _)| *listed == register)
            .map_or(ArgFact::UNKNOWN, |&(_, fact)| fact)
    }

    /// Whether this frame guarantees every register `wanted` requires: its fact is one `wanted` allows
    /// (`ArgFact::guarantees`, int32 included), and its exact shape is the one `wanted` names (`ExactShape::guarantees`).
    /// Laws: `satisfies(&FrameFacts::default())` holds of every frame, and a frame satisfies itself.
    pub fn satisfies(&self, wanted: &FrameFacts) -> bool {
        wanted.regs.iter().all(|&(register, want)| {
            let have = self.at(register);
            have.guarantees(want)
                && want
                    .shape
                    .is_none_or(|shape| have.shape.is_some_and(|proven| proven.guarantees(shape)))
        })
    }
}

/// The residual a frame with `held` facts enters: the first of `entries` (ordered most specific first, as keyed bodies)
/// whose entry facts `held` satisfies (`FrameFacts::satisfies`), else the interpreter (`Target::Unspecialized`, the
/// `spec(p, ∅)` a frame with no facts always reaches). The interpreter's frames hold no facts, so its leave keeps the
/// entry checks the residual would otherwise drop.
pub fn select<Code: Copy>(entries: &[(FrameFacts, Code)], held: &FrameFacts) -> Target<Code> {
    entries
        .iter()
        .find(|(wanted, _)| held.satisfies(wanted))
        .map_or(Target::Unspecialized, |&(_, code)| Target::Residual(code))
}

/// The frame header a leave rebuilds with its register file: the receiver and environment the
/// frame's context words hold, which a leave resets to what its frame gives (`put_head`).
#[derive(Clone, Copy)]
pub struct FrameHead {
    pub this: Value,
    pub env: Value,
}

/// Writes each live register of `map` into `registers` from its home, as `read` gives it. A home
/// that `read` does not give leaves its register as it is.
pub fn put(map: &FrameMap, read: impl Fn(Home) -> Option<Value>, registers: &mut [Value]) {
    for &(register, home) in map.live.iter() {
        if let Some(value) = read(home) {
            registers[register.index()] = value;
        }
    }
}

/// The compiled frame's home window: `Home::Scratch(i)` is `Scratch(i)`'s word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scratch(pub Box<[Value]>);

/// An interpreter frame's register file, the registers a leave's live values are written into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registers(pub Box<[Value]>);

impl Scratch {
    fn read(&self, home: Home) -> Value {
        match home {
            Home::Scratch(index) => self.0[usize::from(index)],
        }
    }

    fn write(&mut self, home: Home, value: Value) {
        match home {
            Home::Scratch(index) => self.0[usize::from(index)] = value,
        }
    }
}

/// `FrameMap` as a lens over its live values, in `live` order. From the compiled frame's homes, `get` materializes the
/// values and `put` writes them back into the homes. Into the interpreter's registers, `get` reads the listed registers
/// and `put` writes them. A leave's register transfer is `put(registers, get(homes))`.
///
/// Laws hold where each listed home is listed once and each listed register is listed once, so `put` then `get`
/// reads back what was written.
impl Lens<Scratch, Box<[Value]>> for FrameMap {
    fn get(&self, scratch: &mut Scratch) -> Box<[Value]> {
        self.live.iter().map(|&(_, home)| scratch.read(home)).collect()
    }

    fn put(&self, scratch: &mut Scratch, values: Box<[Value]>) {
        for (&(_, home), value) in self.live.iter().zip(values) {
            scratch.write(home, value);
        }
    }
}

impl Lens<Registers, Box<[Value]>> for FrameMap {
    fn get(&self, registers: &mut Registers) -> Box<[Value]> {
        self.live.iter().map(|&(register, _)| registers.0[register.index()]).collect()
    }

    fn put(&self, registers: &mut Registers, values: Box<[Value]>) {
        for (&(register, _), value) in self.live.iter().zip(values) {
            registers.0[register.index()] = value;
        }
    }
}

/// Where a leave's frame continues: `spec(p, facts)` for its entry pc. `Residual` is the published
/// code for the facts now valid; `Unspecialized` is `spec(p, ∅)`, the interpreter, which is the
/// target only when no specialized residual is valid. Law 1, `spec(f, a)(b) = f(a, b)`: both name
/// the same result for the same frame, so a leave may be recovered into either.
///
/// `Code` is the published handle the engine holds (the quench-compiled types are not visible here).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target<Code> {
    /// The published residual code for the current facts, entered at the leave's pc.
    Residual(Code),
    /// `spec(p, ∅)`: the interpreter runs the leave's pc.
    Unspecialized,
}

impl Frame<Retired> {
    /// Transfers the retired frame's leave at `pc` to `target` (lens recovery, law 1), consuming the retired handle
    /// and returning the live one that resumes there with the leave's `Left`. A residual enters at `pc` through
    /// `enter`, which is total: `target` names a residual only where its entry is valid for the facts it was built
    /// over. The interpreter runs `pc` through `interpret`.
    pub fn transfer<Code, Left>(
        self,
        target: Target<Code>,
        pc: usize,
        enter: impl FnOnce(Code, usize) -> Left,
        interpret: impl FnOnce(usize) -> Left,
    ) -> (Frame<Live>, Left) {
        let left = match target {
            Target::Residual(code) => enter(code, pc),
            Target::Unspecialized => interpret(pc),
        };
        (Frame::live(self.index()), left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quench_edge::{LayoutId, ShapeId};
    use quench_rows::call_facts::{ExactShape, UNKNOWN_LANGUAGES};
    use quench_rows::optics::assert_lens_laws;

    const INT: u16 = 1 << 0;
    const STRING: u16 = 1 << 1;

    fn languages(languages: u16) -> ArgFact {
        ArgFact::new(languages, None)
    }

    #[test]
    fn an_empty_requirement_is_met_by_every_frame() {
        let wanted = FrameFacts::default();
        assert!(FrameFacts::default().satisfies(&wanted));
        assert!(FrameFacts::of([(0, languages(INT))]).satisfies(&wanted));
    }

    #[test]
    fn an_unproven_register_meets_only_an_unconstrained_requirement() {
        let unconstrained = FrameFacts::of([(0, ArgFact::UNKNOWN)]);
        let int = FrameFacts::of([(0, languages(INT))]);
        assert!(FrameFacts::default().satisfies(&unconstrained));
        assert!(!FrameFacts::default().satisfies(&int));
        assert!(!FrameFacts::of([(0, ArgFact::new(UNKNOWN_LANGUAGES, None))]).satisfies(&int));
    }

    #[test]
    fn a_language_fact_must_lie_within_the_declared_languages() {
        let wanted = FrameFacts::of([(3, languages(INT | STRING))]);
        assert!(FrameFacts::of([(3, languages(STRING))]).satisfies(&wanted));
        assert!(!FrameFacts::of([(3, languages(INT | 1 << 2))]).satisfies(&wanted));
    }

    #[test]
    fn a_shape_requirement_needs_the_same_shape_and_layout() {
        let shape = ExactShape { shape: ShapeId::from_raw(7), link: None, layout: Some(LayoutId::from_raw(9)) };
        let wanted = FrameFacts::of([(1, ArgFact::new(UNKNOWN_LANGUAGES, Some(shape)))]);
        let held = ExactShape { shape: ShapeId::from_raw(7), link: Some(2), layout: Some(LayoutId::from_raw(9)) };
        assert!(FrameFacts::of([(1, ArgFact::new(UNKNOWN_LANGUAGES, Some(held)))]).satisfies(&wanted));
        let other = ExactShape { layout: Some(LayoutId::from_raw(4)), ..held };
        assert!(!FrameFacts::of([(1, ArgFact::new(UNKNOWN_LANGUAGES, Some(other)))]).satisfies(&wanted));
    }

    #[test]
    fn select_takes_the_first_residual_the_frame_meets_else_the_interpreter() {
        let int = FrameFacts::of([(0, languages(INT))]);
        let any = FrameFacts::default();
        let entries = [(int.clone(), 1u32), (any, 2u32)];
        assert_eq!(select(&entries, &FrameFacts::of([(0, languages(INT))])), Target::Residual(1));
        assert_eq!(select(&entries, &FrameFacts::default()), Target::Residual(2));
        assert_eq!(select::<u32>(&[(int, 1)], &FrameFacts::default()), Target::Unspecialized);
    }

    fn words(bits: &[u64]) -> Box<[Value]> {
        bits.iter().map(|&bits| Value::from_bits(bits)).collect()
    }

    /// Register 0 lives in scratch home 2 and register 2 in home 0: a leave moves the frame's homes into its registers.
    fn leave_map() -> FrameMap {
        FrameMap {
            live: Box::new([
                (Register::from_raw(0), Home::Scratch(2)),
                (Register::from_raw(2), Home::Scratch(0)),
            ]),
        }
    }

    #[test]
    fn a_frame_map_satisfies_the_lens_laws_over_its_homes_and_registers() {
        let homes = [
            (Scratch(words(&[1, 2, 3])), words(&[7, 8])),
            (Scratch(words(&[4, 5, 6])), words(&[0, 9])),
        ];
        assert_lens_laws(&leave_map(), &homes);
        let registers = [
            (Registers(words(&[1, 2, 3, 4])), words(&[7, 8])),
            (Registers(words(&[5, 6, 7, 8])), words(&[0, 9])),
        ];
        assert_lens_laws(&leave_map(), &registers);
    }

    #[test]
    fn a_leave_transfers_its_homes_into_the_registers_it_names() {
        let map = leave_map();
        let mut scratch = Scratch(words(&[10, 20, 30]));
        let mut registers = Registers(words(&[1, 2, 3, 4]));
        let live = Lens::<Scratch, Box<[Value]>>::get(&map, &mut scratch);
        Lens::<Registers, Box<[Value]>>::put(&map, &mut registers, live);
        assert_eq!(registers, Registers(words(&[30, 2, 10, 4])));
    }
}
