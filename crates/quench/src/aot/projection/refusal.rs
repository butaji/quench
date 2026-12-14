//! The projection's refusals as data. A function refuses at the instruction its rows could not project, if one did;
//! a program refuses by a whole-program rule (ISA, storage, emit, dynamic code) or by the functions whose rows refuse.
use std::fmt;

/// Why a function's rows refuse it, at the instruction they refused at, if one did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub pc: Option<u32>,
    pub reason: String,
}

impl Refused {
    /// The refusal of the instruction at `pc`, running `op`, for `why`.
    pub fn at_instruction(pc: usize, op: impl fmt::Debug, why: String) -> Self {
        Self { pc: Some(pc as u32), reason: format!("{op:?}: {why}") }
    }
}

impl From<String> for Refused {
    fn from(reason: String) -> Self {
        Self { pc: None, reason }
    }
}

/// A function the projection refuses: its index, its source name if it has one, the instruction it refused at if
/// one did, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionRefusal {
    pub function: u32,
    pub name: Option<String>,
    pub pc: Option<u32>,
    pub reason: String,
}

impl fmt::Display for FunctionRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "function {}", self.function)?;
        if let Some(name) = &self.name {
            write!(f, " ({name})")?;
        }
        f.write_str(": ")?;
        if let Some(pc) = self.pc {
            write!(f, "pc {pc} ")?;
        }
        f.write_str(&self.reason)
    }
}

/// Why the projection refuses a program: a whole-program rule, or the functions whose rows refuse, each of which a
/// later step may link to the engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProgramRefusal {
    Program(String),
    Functions(Vec<FunctionRefusal>),
}

impl From<String> for ProgramRefusal {
    fn from(reason: String) -> Self {
        Self::Program(reason)
    }
}

impl fmt::Display for ProgramRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Program(reason) => f.write_str(reason),
            Self::Functions(refusals) => {
                let texts: Vec<String> = refusals.iter().map(ToString::to_string).collect();
                f.write_str(&texts.join("; "))
            }
        }
    }
}
