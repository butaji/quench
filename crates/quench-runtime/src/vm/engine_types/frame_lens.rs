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
#[path = "frame_lens/tests.rs"]
mod tests;
