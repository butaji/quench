//! Opcode-free bytecode builder for front-ends targeting the shared `quench-runtime` VM.

#[path = "builder/emit.rs"]
mod emit;
#[path = "builder/lower.rs"]
mod lower;
#[path = "builder/params.rs"]
mod params;

use super::atoms::{CompilerAtoms, NoAtomPrefix};
use super::{MethodSiteSpec, *};
use crate::bytecode::{
    Atom, Constant, FieldSite, Handler, Instr, ObjectSite, Op, Register, ResidualProgram,
    Superinstruction, WideInstruction,
};
use oxc_ast::ast::{BinaryOperator, UnaryOperator};
use rustc_hash::FxHashMap;

/// Register index inside a compiled function frame.
pub type Reg = u16;

/// Handle for a compiled or forward-declared function in a [`ProgramBuilder`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FuncId(pub u32);

/// Declared frame-local slot inside a [`FunctionBuilder`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Local(pub u16);

/// Jump target label inside a [`FunctionBuilder`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Label(u32);

/// Constant value interned into the program constant pool.
#[derive(Clone, Debug, PartialEq)]
pub enum IrConst {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    Str(String),
}

/// Binary operator lowered onto `Op::Binary` / `Op::JumpBinaryFalse`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IrBinOp {
    Add = 0,
    Sub = 1,
    Mul = 2,
    Div = 3,
    Rem = 4,
    Pow = 5,
    Eq = 6,
    StrictEq = 7,
    Ne = 8,
    StrictNe = 9,
    Lt = 10,
    Le = 11,
    Gt = 12,
    Ge = 13,
    BitAnd = 14,
    BitOr = 15,
    BitXor = 16,
    Shl = 17,
    Shr = 18,
    UShr = 19,
}

/// Unary operator lowered onto `Op::Unary`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IrUnOp {
    Neg = 0,
    Plus = 1,
    Not = 2,
    BitNot = 3,
    Typeof = 4,
}

const BIN_OPS: [BinaryOperator; 20] = [
    BinaryOperator::Addition,
    BinaryOperator::Subtraction,
    BinaryOperator::Multiplication,
    BinaryOperator::Division,
    BinaryOperator::Remainder,
    BinaryOperator::Exponential,
    BinaryOperator::Equality,
    BinaryOperator::StrictEquality,
    BinaryOperator::Inequality,
    BinaryOperator::StrictInequality,
    BinaryOperator::LessThan,
    BinaryOperator::LessEqualThan,
    BinaryOperator::GreaterThan,
    BinaryOperator::GreaterEqualThan,
    BinaryOperator::BitwiseAnd,
    BinaryOperator::BitwiseOR,
    BinaryOperator::BitwiseXOR,
    BinaryOperator::ShiftLeft,
    BinaryOperator::ShiftRight,
    BinaryOperator::ShiftRightZeroFill,
];

const UN_OPS: [UnaryOperator; 5] = [
    UnaryOperator::UnaryNegation,
    UnaryOperator::UnaryPlus,
    UnaryOperator::LogicalNot,
    UnaryOperator::BitwiseNot,
    UnaryOperator::Typeof,
];

impl IrBinOp {
    #[inline]
    pub(super) fn to_ast(self) -> BinaryOperator {
        BIN_OPS[self as usize]
    }
}

impl IrUnOp {
    #[inline]
    pub(super) fn to_ast(self) -> UnaryOperator {
        UN_OPS[self as usize]
    }
}

#[derive(Hash, PartialEq, Eq)]
enum ConstKey {
    Undefined,
    Null,
    Bool(bool),
    Number(u64),
    Str(String),
}

struct JumpPatch {
    pc: usize,
    label: Label,
}

struct HandlerPatch {
    start: Label,
    end: Label,
    target: Label,
    catch_local: Option<Local>,
}

/// Builder for a whole [`ResidualProgram`] and its function table.
pub struct ProgramBuilder<'a> {
    source_name: String,
    atoms: CompilerAtoms<'a>,
    constants: Vec<Constant>,
    const_index: FxHashMap<ConstKey, u32>,
    functions: Vec<Option<BcFunction>>,
    cache_sites: u16,
    name_shared_sites: FxHashMap<(bool, Atom), u16>,
    field_sites: Vec<FieldSite>,
    object_sites: Vec<ObjectSite>,
    method_sites: Vec<MethodSiteSpec>,
    superinstructions: Vec<Superinstruction>,
}

/// Builder for a single function body targeting a [`ProgramBuilder`].
pub struct FunctionBuilder<'p, 'a> {
    program: &'p mut ProgramBuilder<'a>,
    id: FuncId,
    parent: Option<u32>,
    name: Option<Atom>,
    params: u16,
    rest: bool,
    local_atoms: Vec<Atom>,
    declared_functions: Vec<u16>,
    undefined_register: Option<Register>,
    next_reg: Reg,
    high_water_reg: Reg,
    code: Vec<Instr>,
    wide: Vec<WideInstruction>,
    labels: Vec<Option<u32>>,
    jump_patches: Vec<JumpPatch>,
    handler_patches: Vec<HandlerPatch>,
    packed_error: bool,
}

static EMPTY_ATOM_PREFIX: NoAtomPrefix = NoAtomPrefix;
const INITIAL_ATOM_CAPACITY: usize = 64;

impl ProgramBuilder<'static> {
    /// Starts building a standalone [`ResidualProgram`] named `source_name`.
    pub fn new(source_name: impl Into<String>) -> Self {
        Self::with_atom_prefix(source_name, &EMPTY_ATOM_PREFIX)
    }
}

impl<'a> ProgramBuilder<'a> {
    /// Starts building a [`ResidualProgram`] whose atom ids extend `prefix`.
    pub(crate) fn with_atom_prefix(
        source_name: impl Into<String>,
        prefix: &'a dyn AtomPrefix,
    ) -> Self {
        let mut builder = Self {
            source_name: source_name.into(),
            atoms: CompilerAtoms::new(prefix, INITIAL_ATOM_CAPACITY),
            constants: Vec::new(),
            const_index: FxHashMap::default(),
            functions: Vec::new(),
            cache_sites: 0,
            name_shared_sites: FxHashMap::default(),
            field_sites: Vec::new(),
            object_sites: Vec::new(),
            method_sites: Vec::new(),
            superinstructions: Vec::new(),
        };
        let undef_idx = builder.constant(IrConst::Undefined);
        debug_assert_eq!(undef_idx, 0);
        builder
    }

    /// Interns an atom in the program's atom table.
    pub fn atom(&mut self, name: &str) -> Atom {
        self.atoms.intern(name)
    }

    /// Interns a constant into the program constant pool and returns its index.
    pub fn constant(&mut self, value: IrConst) -> u32 {
        let key = match &value {
            IrConst::Undefined => ConstKey::Undefined,
            IrConst::Null => ConstKey::Null,
            IrConst::Bool(b) => ConstKey::Bool(*b),
            IrConst::Number(n) => ConstKey::Number(n.to_bits()),
            IrConst::Str(s) => ConstKey::Str(s.clone()),
        };
        if let Some(&idx) = self.const_index.get(&key) {
            return idx;
        }
        let idx = self.constants.len() as u32;
        self.constants.push(to_runtime_constant(value));
        self.const_index.insert(key, idx);
        idx
    }

    /// Appends a contiguous slice of constants into the pool and returns the start index.
    pub(super) fn constant_run(&mut self, values: &[IrConst]) -> u32 {
        let start = self.constants.len() as u32;
        self.constants
            .extend(values.iter().cloned().map(to_runtime_constant));
        start
    }

    /// Reserves a function slot ahead of constructing its body.
    pub fn reserve_function(&mut self) -> FuncId {
        let id = self.functions.len() as u32;
        self.functions.push(None);
        FuncId(id)
    }

    /// Begins constructing the function `id`, automatically reserving the trailing rest local when `rest_param` is `Some`.
    pub fn begin_function(
        &mut self,
        id: FuncId,
        parent: Option<FuncId>,
        name: Option<&str>,
        fixed_params: &[&str],
        rest_param: Option<&str>,
    ) -> FunctionBuilder<'_, 'a> {
        let fn_name = name.map(|n| self.atom(n));
        let rest = rest_param.is_some();
        let total_params = fixed_params.len() + usize::from(rest);
        let mut local_atoms = Vec::with_capacity(total_params);
        for param in fixed_params {
            local_atoms.push(self.intern_safe_local_atom(param));
        }
        if let Some(rest_name) = rest_param {
            local_atoms.push(self.intern_safe_local_atom(rest_name));
        }
        FunctionBuilder {
            program: self,
            id,
            parent: parent.map(|p| p.0),
            name: fn_name,
            params: total_params as u16,
            rest,
            local_atoms,
            declared_functions: Vec::new(),
            undefined_register: None,
            next_reg: 0,
            high_water_reg: 0,
            code: Vec::new(),
            wide: Vec::new(),
            labels: Vec::new(),
            jump_patches: Vec::new(),
            handler_patches: Vec::new(),
            packed_error: false,
        }
    }

    pub(super) fn intern_safe_local_atom(&mut self, name: &str) -> Atom {
        if name == "arguments" || name.starts_with('\0') {
            self.atom(&format!("$lua_{name}"))
        } else {
            self.atom(name)
        }
    }

    pub(super) fn alloc_cache_site(&mut self) -> u16 {
        if self.cache_sites < crate::bytecode::UNIQUE_CACHE_SITES {
            self.cache_sites += 1;
            return self.cache_sites - 1;
        }
        self.cache_sites = crate::bytecode::SHARED_UNCACHED_SITE + 1;
        crate::bytecode::SHARED_UNCACHED_SITE
    }

    pub(super) fn name_shared_site(&mut self, store: bool, atom: Atom) -> u16 {
        const SHARED: u16 = crate::bytecode::SHARED_UNCACHED_SITE;
        if let Some(&site) = self.name_shared_sites.get(&(store, atom)) {
            return site;
        }
        if self.cache_sites < SHARED {
            let site = self.cache_sites;
            self.cache_sites += 1;
            self.name_shared_sites.insert((store, atom), site);
            site
        } else {
            self.cache_sites = SHARED + 1;
            SHARED
        }
    }
}

fn to_runtime_constant(value: IrConst) -> Constant {
    match value {
        IrConst::Undefined => Constant::Undefined,
        IrConst::Null => Constant::Null,
        IrConst::Bool(b) => Constant::Boolean(b),
        IrConst::Number(n) => Constant::Number(n),
        IrConst::Str(s) => Constant::String(s.into()),
    }
}
