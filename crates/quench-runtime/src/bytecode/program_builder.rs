//! Public builder for constructing validated `ResidualProgram` instances from any frontend.

use super::{
    Atom, AtomTable, Constant, DispatchClass, EnvironmentClones, Function, Handler, KeyRule,
    LocalRegister, MethodSite, ObjectSite, ProgramKind, ProgramSource, Register, ResidualProgram,
    SHARED_UNCACHED_SITE, SourceOffset, SourcePositions, SourcePositionsBuilder, SourceText,
    WideInstruction,
};
use rustc_hash::FxHashMap;
use smallvec::SmallVec;
use std::rc::Rc;

/// Specification of a single compiled function to append into `ProgramBuilder`.
#[derive(Clone, Debug, Default)]
pub struct FunctionDraft {
    pub parent: Option<u32>,
    pub name: Option<Atom>,
    pub params: u16,
    pub locals: u16,
    pub registers: u16,
    /// A shared read-only register initialized to undefined at frame entry.
    pub undefined_register: Option<Register>,
    pub rest: bool,
    pub strict: bool,
    pub parameter_atoms: Vec<Atom>,
    pub local_atoms: Vec<Atom>,
    pub local_registers: Vec<LocalRegister>,
    pub environment_atoms: Vec<Atom>,
    pub selective_capture_slots: Option<Vec<u16>>,
    pub environment_clones: EnvironmentClones,
    pub handlers: Vec<Handler>,
    pub source_offsets: Vec<(u32, u32)>,
    pub code: Vec<super::Instr>,
    pub wide: Vec<WideInstruction>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct FloatBits(u64);

/// A capture-free global closure supplied as ordinary guest bytecode.
/// The same builder supplies the installed closure and its program body.
pub struct GlobalBody {
    pub name: &'static str,
    pub draft: fn(&mut ProgramBuilder) -> FunctionDraft,
}

/// Incremental builder for frontend-agnostic `ResidualProgram` bytecode chunks.
pub struct ProgramBuilder {
    key_rule: KeyRule,
    source_name: String,
    source: Option<ProgramSource>,
    atoms: Vec<Rc<str>>,
    atom_ids: FxHashMap<String, Atom>,
    constants: Vec<Constant>,
    int_constants: FxHashMap<i64, u32>,
    float_constants: FxHashMap<FloatBits, u32>,
    str_constants: FxHashMap<String, u32>,
    bool_constants: [Option<u32>; 2],
    undef_constant: Option<u32>,
    functions: Vec<Option<Function>>,
    cache_sites: u16,
    method_sites: Vec<MethodSite>,
    method_arguments: Vec<Register>,
    object_sites: Vec<ObjectSite>,
}

impl ProgramBuilder {
    /// Creates an empty builder configured with `key_rule` and `source_name`.
    pub fn new(key_rule: KeyRule, source_name: impl Into<String>) -> Self {
        Self {
            key_rule,
            source_name: source_name.into(),
            source: None,
            atoms: Vec::new(),
            atom_ids: FxHashMap::default(),
            constants: Vec::new(),
            int_constants: FxHashMap::default(),
            float_constants: FxHashMap::default(),
            str_constants: FxHashMap::default(),
            bool_constants: [None, None],
            undef_constant: None,
            functions: Vec::new(),
            cache_sites: 0,
            method_sites: Vec::new(),
            method_arguments: Vec::new(),
            object_sites: Vec::new(),
        }
    }

    /// Attaches source text for mapping bytecode `source_offsets` back to line/column locations.
    pub fn set_source_text(&mut self, text: impl Into<String>) {
        self.source = Some(ProgramSource {
            text: SourceText::Owned(Rc::new(text.into())),
            typescript: false,
            base: 0,
            line_offset: 0,
            column_offset: 0,
            layout: Default::default(),
            call_sites: Default::default(),
        });
    }

    /// Interns `name` in the program atom table and returns its index.
    pub fn intern(&mut self, name: &str) -> Atom {
        if let Some(&id) = self.atom_ids.get(name) {
            return id;
        }
        let id = Atom::from_raw(u32::try_from(self.atoms.len()).expect("atom table capacity exceeded"));
        self.atoms.push(Rc::from(name));
        self.atom_ids.insert(name.to_owned(), id);
        id
    }

    /// Give referenced host strings the same literal identity as source
    /// strings. An atom alone never proves a binding still holds its value.
    pub fn intern_global_strings(&mut self, bindings: &[(&str, &str)]) {
        for &(name, text) in bindings {
            if self.atom_ids.contains_key(name) {
                self.const_str(text);
            }
        }
    }

    /// Append only referenced host bodies after the source functions.
    /// The host reserves these direct children of the wrapper by name.
    pub fn intern_global_bodies(&mut self, bindings: &[GlobalBody]) {
        for binding in bindings {
            if let Some(&atom) = self.atom_ids.get(binding.name) {
                let mut body = (binding.draft)(self);
                body.name = Some(atom);
                self.add_function(body);
            }
        }
    }

    /// Allocates the next inline cache site index, saturating at `SHARED_UNCACHED_SITE`.
    pub fn next_cache_site(&mut self) -> u16 {
        if self.cache_sites < SHARED_UNCACHED_SITE {
            let site = self.cache_sites;
            self.cache_sites += 1;
            site
        } else {
            SHARED_UNCACHED_SITE
        }
    }

    /// Registers a static object literal key layout and returns its object site index.
    pub fn add_object_site(&mut self, atoms: &[Atom]) -> u32 {
        let index = u32::try_from(self.object_sites.len()).expect("object site count exceeded");
        let list: SmallVec<_> = atoms.iter().copied().collect();
        self.object_sites.push(ObjectSite { atoms: list });
        index
    }

    /// Deduplicates and interns an exact 64-bit integer constant.
    pub fn const_exact_int(&mut self, value: i64) -> u32 {
        if let Some(&idx) = self.int_constants.get(&value) {
            return idx;
        }
        let idx = self.push_constant(Constant::ExactInt64(value));
        self.int_constants.insert(value, idx);
        idx
    }

    /// Deduplicates and interns an IEEE-754 binary64 constant.
    pub fn const_float(&mut self, value: f64) -> u32 {
        let bits = FloatBits(value.to_bits());
        if let Some(&idx) = self.float_constants.get(&bits) {
            return idx;
        }
        let idx = self.push_constant(Constant::Float64(value));
        self.float_constants.insert(bits, idx);
        idx
    }

    /// Deduplicates and interns a UTF-8 string constant.
    pub fn const_str(&mut self, text: &str) -> u32 {
        if let Some(&idx) = self.str_constants.get(text) {
            return idx;
        }
        let idx = self.push_constant(Constant::String(Rc::from(text)));
        self.str_constants.insert(text.to_owned(), idx);
        idx
    }

    /// Interns a WTF-16 / Latin-1 code-unit string constant without deduplicating across non-UTF-8 sequences.
    pub fn const_units(&mut self, units: Vec<u16>) -> u32 {
        self.push_constant(Constant::StringUnits(units.into_boxed_slice()))
    }

    /// The constant of raw string bytes. ASCII text is also an atom: under typed-value keys a string key names the
    /// property of its text (`KeyRule::classify`), so a projection that holds the key Static names that field.
    pub fn const_bytes(&mut self, bytes: &[u8]) -> u32 {
        if bytes.iter().all(u8::is_ascii) {
            let s = std::str::from_utf8(bytes).expect("verified ascii");
            self.intern(s);
            self.const_str(s)
        } else {
            self.const_units(bytes.iter().map(|&b| u16::from(b)).collect())
        }
    }

    /// Deduplicates and interns a boolean constant.
    pub fn const_bool(&mut self, value: bool) -> u32 {
        let slot = usize::from(value);
        if let Some(idx) = self.bool_constants[slot] {
            return idx;
        }
        let idx = self.push_constant(Constant::Boolean(value));
        self.bool_constants[slot] = Some(idx);
        idx
    }

    /// Deduplicates and interns the undefined constant.
    pub fn const_undefined(&mut self) -> u32 {
        if let Some(idx) = self.undef_constant {
            return idx;
        }
        let idx = self.push_constant(Constant::Undefined);
        self.undef_constant = Some(idx);
        idx
    }

    fn push_constant(&mut self, value: Constant) -> u32 {
        let idx = u32::try_from(self.constants.len()).expect("constant pool exceeded");
        self.constants.push(value);
        idx
    }

    /// Reserves a function slot so forward closure references can emit its index before completion.
    pub fn reserve_function(&mut self) -> u32 {
        let idx = u32::try_from(self.functions.len()).expect("function table exceeded");
        self.functions.push(None);
        idx
    }

    /// Fills a previously reserved function slot with `draft`.
    pub fn define_function(&mut self, id: u32, draft: FunctionDraft) {
        let slot = self
            .functions
            .get_mut(id as usize)
            .expect("reserved function id out of bounds");
        *slot = Some(assemble_function(draft));
    }

    /// Reserves and immediately defines a function slot, returning its index.
    pub fn add_function(&mut self, draft: FunctionDraft) -> u32 {
        let id = self.reserve_function();
        self.define_function(id, draft);
        id
    }

    /// Finalizes the `ResidualProgram` without validating.
    pub fn build(self) -> ResidualProgram {
        let functions = self
            .functions
            .into_iter()
            .map(|entry| entry.expect("reserved function slot left undefined").into())
            .collect::<Vec<_>>();
        ResidualProgram {
            specialized: true,
            kind: ProgramKind::Script,
            key_rule: self.key_rule,
            module_requests: Vec::new(),
            module_imports: Vec::new(),
            module_link_plan: None,
            declared_types: None,
            source_name: self.source_name,
            source: self.source,
            atoms: AtomTable::from_rcs(&self.atoms),
            constants: self.constants.into(),
            functions: functions.into(),
            cache_sites: self.cache_sites.into(),
            method_sites: self.method_sites.into(),
            method_arguments: self.method_arguments.into(),
            field_sites: vec![].into(),
            object_sites: self.object_sites.into(),
            regexp_literal_sites: vec![].into(),
            literal_templates: Vec::new().into(),
            superinstructions: vec![].into(),
            rewrite_ranges: Default::default(),
            replay: None,
            template_sites: 0,
            first_call_scopes: Default::default(),
            encoded_records: None,
            validated: Default::default(),
            undefined_constant: Default::default(),
            load_encoding: Default::default(),
            closure_reads: None,
            wasm_lazy: None,
        }
    }

    /// Validates the built program and establishes its `ValidationProof`.
    pub fn build_validated(self) -> Result<ResidualProgram, String> {
        let mut program = self.build();
        program.validate()?;
        program.validated.establish();
        Ok(program)
    }
}

const SOURCE_POSITION_CAPACITY_FACTOR: usize = 2;

fn freeze_source_positions(offsets: &[(u32, u32)]) -> SourcePositions {
    let mut builder =
        SourcePositionsBuilder::with_capacity(offsets.len() * SOURCE_POSITION_CAPACITY_FACTOR);
    let mut prev_pc: Option<u32> = None;
    for &(pc, offset) in offsets {
        if prev_pc.is_none_or(|prev| pc > prev) {
            builder.push(SourceOffset { pc, offset });
            prev_pc = Some(pc);
        }
    }
    builder.freeze()
}

/// The function a draft states. A body whose environment holds every local (`locals_use_environment`,
/// no selective layout) addresses them as environment locals, as the capture layout lays out a
/// compiled one (`locals_to_environment`).
fn assemble_function(draft: FunctionDraft) -> Function {
    let mut function = draft_function(draft);
    if function.selective_capture_slots.is_none() && function.locals_use_environment() {
        super::locals_to_environment(&mut function.code, &mut function.wide);
    }
    function
}

fn draft_function(draft: FunctionDraft) -> Function {
    let source_positions = freeze_source_positions(&draft.source_offsets);
    Function {
        parent: draft.parent,
        name: draft.name,
        params: draft.params,
        length: draft.params.saturating_sub(u16::from(draft.rest)),
        parameter_atoms: draft.parameter_atoms.into(),
        rest: draft.rest,
        simple_parameters: !draft.rest,
        strict: draft.strict,
        locals: draft.locals,
        local_atoms: draft.local_atoms.into(),
        local_registers: draft.local_registers.into(),
        environment_atoms: draft.environment_atoms.into(),
        selective_capture_slots: draft.selective_capture_slots.map(Into::into),
        environment_clones: draft.environment_clones,
        code: draft.code,
        wide: draft.wide,
        registers: draft.registers,
        undefined_register: draft.undefined_register,
        // Final bytecode has the same lazy liveness derivation as a lowered function.
        register_roots: super::RegisterRoots::new(true),
        dispatch: DispatchClass::General,
        handlers: draft.handlers.into(),
        source_positions,
        ..Function::default()
    }
}
