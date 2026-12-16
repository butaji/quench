//! The allocation rows whose operands the instruction alone fixes: an empty object, an object
//! literal over a register window or of two registers, a constant array, a closure, a literal
//! template and a string concatenation. Each makes a
//! heap value, so the frame's heap decides how (`AllocationFrame::allocate_value`): the interpreter
//! allocates in place, a specializer calls out to an allocator that leaves for a due
//! collection first.

use quench_facts::ids::ConstantId;
#[cfg(not(stencil_build))]
use crate::bytecode::{AllocationRoute, WideInstruction};
use crate::bytecode::{Register, RegisterList, RegisterWindow};

/// What an allocation row makes. Every operand is static: the registers it reads are named by
/// a window, never passed as words, so each tier reads them from its own register homes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Allocation {
    /// An empty ordinary object (`Vm::object`).
    Empty,
    /// An array of `length` holes (`Vm::hole_array`); its elements, defined after it, are
    /// stores of their own. `numbers`: the literal's binding is declared an array of Numbers, so
    /// an empty one starts with a double backing (`Vm::make_array`); a tier that makes it as any
    /// other array is as exact, the backing turning double at its first Number that is no int32.
    Array {
        length: u32,
        numbers: bool,
        one_based: bool,
    },
    /// An array holding the values of `elements`, in order (`Vm::literal_array`): the literal
    /// whose `DefineArrayElement` records follow its `MakeArray` back to back, made at once as
    /// their definitions into its holes would leave it. A fresh array needs no write barrier.
    ArrayOf {
        elements: RegisterList,
        one_based: bool,
    },
    /// A fresh object of regexp literal `site`'s compiled template: the matcher program is the
    /// site's, its state is fresh. A pattern that fails to compile raises at the instruction.
    /// `callee`: the register holding the callee of the `replace`/`match`/`search`/`split` call
    /// the literal is the first argument of (`CreateRegExpLiteral`'s field B), read where the
    /// tier keeps it: while that callee is the realm's String method the site may answer its one
    /// shared object (`Vm::regexp_literal_argument_of`), keyed by the activation that evaluates it.
    RegExp { site: u32, callee: Option<Register> },
    /// The array of the `count` program constants from constant `constant` (its file's, once `in_set`).
    ConstArray { constant: ConstantId, count: u16 },
    /// An ordinary object of literal `site`'s shape holding registers `first` and `second`.
    ObjectPair {
        site: u32,
        first: Register,
        second: Register,
    },
    /// An ordinary object of literal `site`'s shape holding the registers of `window`.
    ObjectLiteral { site: u32, window: RegisterWindow },
    /// The closure of function `function` over the activation's environment, which the first
    /// closure promotes (`Vm::promote_frame_environment`).
    Closure { function: u32 },
    /// The value literal template `template` builds from its steps.
    Template { template: u32 },
    /// ToString of each register of `window`, concatenated in order.
    Concat { window: RegisterWindow },
}

#[cfg(not(stencil_build))]
/// The element registers of the array literal `make` makes when the `following` instructions
/// begin with its definitions, one per index in order and none of the array itself; `None` for
/// an array of holes, a literal past the window, or one whose definitions do not follow.
fn literal_elements(make: WideInstruction, following: &[WideInstruction]) -> Option<RegisterList> {
    let (array, length) = (make.result_register(), make.array_length());
    let defines = following
        .get(..length)
        .filter(|defines| !defines.is_empty())?;
    let mut ordered = true;
    let elements = RegisterList::collect(length, |index| {
        let define = defines[index];
        ordered &= define.op().is_define_array_element()
            && define.register_b() == array
            && define.register_a() != array
            && define.imm() as usize == index;
        define.register_a()
    })?;
    ordered.then_some(elements)
}

#[cfg(not(stencil_build))]
/// The elements array literal `make` holds once its definitions in `following` have run: its `array_length`
/// when they define every index below it before code may write its register again, else none (an elision
/// leaves a hole). `following` ends where control may leave the straight line (a block's end): no code
/// observes the literal before its definitions, which hold its one reference. Solve-time only: the coverage
/// of a literal's definitions, read once per literal the solve decodes.
#[cold]
pub fn literal_defined(make: WideInstruction, following: &[WideInstruction]) -> Option<u32> {
    let (array, length) = (make.result_register(), make.array_length());
    let mut defined = crate::bitset::BitSet::new(length);
    for next in following {
        if next.op().is_define_array_element() && next.register_b() == array {
            defined.checked_insert(next.imm() as usize);
        } else if next.written_registers().any(|written| written == array) {
            break;
        }
    }
    (defined.iter().count() == length).then(|| u32::try_from(length).ok()).flatten()
}

/// The empty allocations both JIT tiers make inline from a space's cursor and captured template.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InlineEmpty {
    /// `Allocation::Empty`: an empty ordinary object.
    Object,
    /// `Allocation::Array { length: 0 }`: a zero-length array, whose elements are the static empty header.
    Array,
}

impl Allocation {
    /// Whether this allocation constructs an object literal (`ObjectLiteral` or `ObjectPair`).
    pub const fn is_object_literal(self) -> bool {
        matches!(self, Self::ObjectLiteral { .. } | Self::ObjectPair { .. })
    }

    /// No element or field needs initialization. Index origin matters to
    /// an array backing, but not to storage of ordinary named properties.
    pub fn empty_kind(self) -> Option<InlineEmpty> {
        match self {
            Self::Empty => Some(InlineEmpty::Object),
            Self::Array { length: 0, .. } => Some(InlineEmpty::Array),
            Self::Array { .. } |
            Self::ArrayOf { .. } |
            Self::RegExp { .. } |
            Self::ConstArray { .. } |
            Self::ObjectPair { .. } |
            Self::ObjectLiteral { .. } |
            Self::Closure { .. } |
            Self::Template { .. } |
            Self::Concat { .. } => None,
        }
    }

    /// Only zero-based arrays can use the inline array template.
    pub fn inline_empty(self) -> Option<InlineEmpty> {
        match self {
            Self::Array { one_based: true, .. } => None,
            Self::Empty { .. } |
            Self::Array { .. } |
            Self::ArrayOf { .. } |
            Self::RegExp { .. } |
            Self::ConstArray { .. } |
            Self::ObjectPair { .. } |
            Self::ObjectLiteral { .. } |
            Self::Closure { .. } |
            Self::Template { .. } |
            Self::Concat { .. } => self.empty_kind(),
        }
    }

    #[cfg(not(stencil_build))]
    /// The allocation with the ids its decoding file numbers locally made global: a closure's function,
    /// an object row's site and a constant array's constant, in the file that defines global function
    /// `source` of `owner`'s set. Without a set the ids are the program's own.
    pub fn in_set(self, owner: Option<(&super::program_set::ProgramSet<'_>, u32)>) -> Self {
        let Some((set, source)) = owner else {
            return self;
        };
        let file = set.file(source);
        match self {
            Self::Closure { function } => Self::Closure {
                function: set.sibling(source, function),
            },
            Self::ConstArray { constant, count } => Self::ConstArray {
                constant: set.constant(file, constant.raw()),
                count,
            },
            Self::ObjectPair { site, first, second } => Self::ObjectPair {
                site: set.object_site(file, site),
                first,
                second,
            },
            Self::ObjectLiteral { site, window } => Self::ObjectLiteral {
                site: set.object_site(file, site),
                window,
            },
            other => other,
        }
    }

    #[cfg(not(stencil_build))]
    /// The register `instruction` defines and the allocation it makes, given the instructions
    /// `following` it (an array literal's element definitions); `None` for an opcode that makes
    /// no such value.
    pub fn decode(
        instruction: WideInstruction,
        following: &[WideInstruction],
    ) -> Option<(Register, Self)> {
        let allocation = match instruction.op().allocation_route() {
            AllocationRoute::Empty => Self::Empty,
            AllocationRoute::Array => Self::decode_array(instruction, following)?,
            AllocationRoute::ObjectPair => Self::ObjectPair {
                site: u32::try_from(instruction.object_site_index()).ok()?,
                first: instruction.register_b(),
                second: instruction.register_c(),
            },
            AllocationRoute::ObjectLiteral => Self::ObjectLiteral {
                site: u32::try_from(instruction.object_site_index()).ok()?,
                window: instruction.register_window(),
            },
            AllocationRoute::Closure => Self::Closure {
                function: instruction.closure_function_index(),
            },
            AllocationRoute::Concat => Self::Concat {
                window: instruction.register_window(),
            },
            AllocationRoute::RegExp
            | AllocationRoute::ConstArray
            | AllocationRoute::Template
            | AllocationRoute::Other => Self::decode_site_backed(instruction)?,
        };
        Some((instruction.result_register(), allocation))
    }

    #[cfg(not(stencil_build))]
    fn decode_array(
        instruction: WideInstruction,
        following: &[WideInstruction],
    ) -> Option<Self> {
        let one_based = instruction.boolean_field(crate::bytecode::InstructionField::C)?;
        Some(match literal_elements(instruction, following) {
            Some(elements) => Self::ArrayOf { elements, one_based },
            None => Self::Array {
                length: u32::try_from(instruction.array_length()).ok()?,
                numbers: instruction.boolean_field(crate::bytecode::InstructionField::B)?,
                one_based,
            },
        })
    }

    #[cfg(not(stencil_build))]
    /// The allocations whose value a table the function carries describes: a regular expression
    /// literal, a constant array and a literal template.
    fn decode_site_backed(instruction: WideInstruction) -> Option<Self> {
        Some(match instruction.op().allocation_route() {
            AllocationRoute::RegExp => Self::RegExp {
                site: u32::try_from(instruction.regexp_literal_site_index()).ok()?,
                callee: instruction.optional_register_b(),
            },
            AllocationRoute::ConstArray => Self::ConstArray {
                constant: ConstantId::from_raw(u32::try_from(instruction.constant_index()).ok()?),
                count: instruction.element_count(),
            },
            AllocationRoute::Template => Self::Template {
                template: u32::try_from(instruction.literal_template_index()).ok()?,
            },
            AllocationRoute::Empty
            | AllocationRoute::Array
            | AllocationRoute::ObjectPair
            | AllocationRoute::ObjectLiteral
            | AllocationRoute::Closure
            | AllocationRoute::Concat
            | AllocationRoute::Other => return None,
        })
    }
}

#[cfg(test)]
mod tests;
