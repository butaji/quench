//! The projection's refusals as data. A function refuses at the instruction its rows could not project, if one did;
//! a program refuses by a whole-program rule (`Rule`) or by the functions whose rows refuse. Each cause names the fact
//! the projection lacks, and its `Display` is the text the `.refused` file and the Jones verdict carry.
use quench_layers::engine::closed::Rep;
use quench_runtime::bytecode::{Decoder, Op, Register};
use quench_runtime::staged::lifetime::HeldLifetime;
use quench_runtime::staged::thrown::Thrown;
use std::fmt;

/// Why a function's rows refuse it: the fact a row lacks, or the one a whole function lacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Missing {
    /// The solve does not reach function `function`, so it has no rows.
    NotReached { function: u32 },
    /// A callee the solve does not reach.
    CalleeNotReached,
    /// A reached function with no declaration to call or define.
    Undeclared,
    /// No closed row realizes an instruction of this opcode family.
    NoClosedRow { family: Option<Decoder> },
    /// A row's guard is open: the facts leave it undecided.
    OpenGuard,
    /// A call forwards a dynamic argument list, so its arguments have no static count.
    Forwarding,
    /// A callee the facts name, but of no one function.
    AmbiguousCallee,
    /// A call whose callee the facts do not resolve.
    UnresolvedCallee,
    /// A call whose caller takes no `this` for the callee's `this`.
    NoThis,
    /// A store of `name` into an Error record: its printer reads the record's class word where the name would be.
    ErrorClassName,
    /// A parameter the call does not pass.
    UnpassedParameter,
    /// A construction whose site keeps no unique layout.
    NoLayout,
    /// A construction whose result no later instruction reads.
    Unread,
    /// A fused return with no normal result to return.
    NoReturnValue,
    /// A throw of a value no throw edge prints (`Thrown::Other`), or a call of a callee that throws one.
    ThrowOf(Thrown),
    /// A handler whose thrown values mix a Number with another kind: the payload's kind is needed at run time, and the
    /// closed homes hold no boxed value to pass it in (`Thrown::Mixed`).
    MixedCatch,
    /// A handler a Number reaches in a program whose call edges test a declared type: a failed test throws a TypeError
    /// the solve does not type as a thrown kind, so the payload may be a pointer the Number binding misreads.
    EdgeTestCatch,
    /// A handler whose `finally` a generator's `return()` resumes inside the handler's range (`return_target` with a
    /// suspension in range), or one that unwinds `with` scopes (`with_depth`): dynamic exception flow the image does
    /// not lower.
    Finally,
    /// A catch whose binding the solve does not prove a word where the handler enters, or that binds a frame local.
    CatchBinding,
    /// A catch whose target no block starts, though the solve reaches it.
    CatchTarget,
    /// A branch table: multi-way control flow the image does not lower.
    BranchTable,
    /// A call whose argument the closed solve tests against a declared parameter type (`EdgeCheck`) in a test the closed
    /// word encoding does not make yet (a record's class, a static value), or in a representation with no word.
    UntestedEdge { argument: u16 },
    /// A line's argument of a representation the line cannot write.
    LineOutput(Option<Rep>),
    /// A value of representation `held` passed where `rep` is required, which no conversion reaches.
    Conversion { held: Rep, rep: Rep },
    /// An operand no word holds.
    NoWordOperand,
    /// A register with no home for a value of representation `rep`.
    NoHome { register: Register, rep: Rep },
    /// A register whose home holds `held`, written as `rep`.
    HomeClash { register: Register, held: Rep, rep: Rep },
    /// An array that grows, which the image's storage does not hold.
    GrowingArray,
    /// A field access of a value that may be no record.
    NotRecord { name: String },
    /// A field whose value keeps no word the access can use.
    NoWordField { name: String },
    /// A field's place the storage could not give, with the storage's reason.
    Place { name: String, why: String },
    /// A field of a record kept in variables that its allocation declared no variable for.
    NoRegisterField { name: String },
    /// A field store whose value's lifetime the object's home may not hold (`StoreProof`).
    StoreHome { name: String },
    /// A record of lifetime `held` that the row would let leave its activation via `via` (a return, a call argument, a
    /// constructed receiver), where the solve's answer does not permit it (`HeldLifetime::returnable` and `passable`).
    Escapes { via: &'static str, held: HeldLifetime },
    /// Parameter `at` whose representation the solve cannot give.
    Parameter { at: usize, why: Box<Missing> },
    /// The return whose representation the solve cannot give.
    Return(Box<Missing>),
    /// An instruction of opcode `op` refused for `why`; the refusal's `pc` names which one.
    Instruction { op: Op, why: Box<Missing> },
    /// The closed layer's representation of a value, as it reports it.
    Representation(String),
    /// The closed layer's parameter homes, as it reports them.
    Parameters(String),
    /// The closed layer's storage cell, as it reports it.
    Storage(String),
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotReached { function } => write!(f, "function {function} is not reached"),
            Self::CalleeNotReached => f.write_str("a callee the solve does not reach"),
            Self::Undeclared => f.write_str("a function without its declaration"),
            Self::NoClosedRow { family } => write!(f, "no closed row ({family:?})"),
            Self::OpenGuard => f.write_str("its row leaves a guard the facts do not decide"),
            Self::Forwarding => f.write_str("a call forwarding a dynamic argument list"),
            Self::AmbiguousCallee => f.write_str("a callee the facts name no one function of"),
            Self::UnresolvedCallee => f.write_str("a call without a resolved target"),
            Self::NoThis => f.write_str("a `this` the caller takes none of"),
            Self::ErrorClassName => f.write_str("a store of `name` into an Error record, whose printer reads its class word"),
            Self::UnpassedParameter => f.write_str("a parameter its call does not pass"),
            Self::NoLayout => f.write_str("a construction without a unique layout"),
            Self::Unread => f.write_str("a construction whose result no instruction reads"),
            Self::NoReturnValue => f.write_str("a fused return without a normal result"),
            Self::ThrowOf(kind) => write!(f, "a throw of a {kind:?}, which no throw edge prints"),
            Self::MixedCatch => f.write_str("a catch whose thrown values mix a Number with another kind"),
            Self::EdgeTestCatch => f.write_str("a catch a Number reaches in a program with typed call edges"),
            Self::Finally => f.write_str("a finally a generator resumes at a suspension, or a handler that unwinds with scopes"),
            Self::CatchBinding => f.write_str("a catch binding the solve does not prove a word at its handler"),
            Self::CatchTarget => f.write_str("a catch whose target no block starts"),
            Self::BranchTable => f.write_str("a branch table"),
            Self::UntestedEdge { argument } => {
                write!(f, "argument {argument} of a call tested against its declared type by no closed test")
            }
            Self::LineOutput(rep) => write!(f, "line output of a {rep:?}"),
            Self::Conversion { held, rep } => write!(f, "a {held:?} passed as a {rep:?}"),
            Self::NoWordOperand => f.write_str("an operand no word holds"),
            Self::NoHome { register, rep } => write!(f, "register {register} has no home for a {rep:?}"),
            Self::HomeClash { register, held, rep } => {
                write!(f, "register {register} holds {held:?}, written {rep:?}")
            }
            Self::GrowingArray => f.write_str("a growing array"),
            Self::NotRecord { name } => write!(f, "a field access of a value that may be no record (`{name}`)"),
            Self::NoWordField { name } => write!(f, "a field that keeps no word used as one (`{name}`)"),
            Self::Place { name, why } => write!(f, "{why} (`{name}`)"),
            Self::NoRegisterField { name } => write!(f, "a field no variable of its record holds (`{name}`)"),
            Self::StoreHome { name } => write!(f, "a store its object's home may not hold (`{name}`)"),
            Self::Escapes { via, held } => write!(f, "a {held:?} record leaving its activation by {via}"),
            Self::Parameter { at, why } => write!(f, "parameter {at}: {why}"),
            Self::Return(why) => write!(f, "its return: {why}"),
            Self::Instruction { op, why } => write!(f, "{op:?}: {why}"),
            Self::Representation(text) | Self::Parameters(text) | Self::Storage(text) => f.write_str(text),
        }
    }
}

/// A function's refusal at the instruction its rows could not project, if one did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub pc: Option<u32>,
    pub reason: Missing,
}

impl Refused {
    /// The refusal of the instruction at `pc`, running `op`, for `why`.
    pub fn at_instruction(pc: usize, op: Op, why: Missing) -> Self {
        Self { pc: Some(pc as u32), reason: Missing::Instruction { op, why: Box::new(why) } }
    }
}

impl From<Missing> for Refused {
    fn from(reason: Missing) -> Self {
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
    pub reason: Missing,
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
        write!(f, "{}", self.reason)
    }
}

/// A whole-program rule that refuses a program, before any of its functions is looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    /// The target has no bare support object to link against.
    NoBareSupport,
    /// The solve has no fact to specialize the program on.
    NoFactToSpecialize,
    /// A combinator alone is no closed program.
    CombinatorAlone,
    /// A region alone is no closed program.
    RegionAlone,
    /// The program's world is open, so it is no closed program.
    OpenWorld,
    /// The program is larger than an online projection may take.
    OverOnlineBudget,
    /// The program constructs code at run time, named by its construct.
    DynamicCode(String),
    /// The target's instruction set, as the emitter reports it.
    Isa(String),
    /// The emitter's object, as it reports the failure.
    Emit(String),
    /// The residual keeps `guards` guard exits, so it is no Jones-optimal image.
    GuardExits { guards: u64 },
    /// The front end's read or compile of the entry, as it reports it.
    Frontend(String),
    /// The program's storage layout, as the closed layer reports it.
    Storage(String),
    /// The module graph's linking, which the image cannot lower yet.
    Link(String),
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoBareSupport => f.write_str("no bare support object on this target"),
            Self::NoFactToSpecialize => f.write_str("no fact to specialize on"),
            Self::CombinatorAlone => f.write_str("a combinator alone is no closed program"),
            Self::RegionAlone => f.write_str("a region alone is no closed program"),
            Self::OpenWorld => f.write_str("an open world"),
            Self::OverOnlineBudget => f.write_str("program exceeds the online projection budget"),
            Self::DynamicCode(construct) => {
                write!(f, "{construct} constructs code at run time: outside the image contract")
            }
            Self::GuardExits { guards } => write!(f, "{guards} guard exits: not Jones-optimal"),
            Self::Isa(text) | Self::Emit(text) | Self::Frontend(text) | Self::Storage(text) | Self::Link(text) => {
                f.write_str(text)
            }
        }
    }
}

/// Why the projection refuses a program: a whole-program rule, or the functions whose rows refuse, each of which a
/// later step may link to the engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProgramRefusal {
    Program(Rule),
    Functions(Vec<FunctionRefusal>),
}

impl From<Rule> for ProgramRefusal {
    fn from(rule: Rule) -> Self {
        Self::Program(rule)
    }
}

impl fmt::Display for ProgramRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Program(rule) => write!(f, "{rule}"),
            Self::Functions(refusals) => {
                let texts: Vec<String> = refusals.iter().map(ToString::to_string).collect();
                f.write_str(&texts.join("; "))
            }
        }
    }
}
