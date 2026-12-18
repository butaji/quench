//! The host objects a closed program reads its input through, as sites of the solve: `process`
//! and its `argv`, an array of the run's argument strings. They are the program's edges: what the
//! solve knows of them is what the host guarantees (each argument is a string; there are at least
//! the executable's and the entry's), so a value read from them is typed at the edge and trusted
//! past it.

use crate::bytecode::Atom;
use super::abstract_program::Location;
use super::Allocation;
use super::abstract_frame::{Effect, Slot};
use super::abstract_objects::{ELEMENTS, Position};
use super::abstract_stage::Abstract;
use super::abstract_word::AbstractWord;
use super::host_rows::HostRow;
use super::program_set::{ProgramSet};
use quench_facts::ids::{TextId};
use crate::ValueType;
use crate::typed_ir::{IntRange, Type};

pub(in crate::staged) mod callbacks;
pub(super) mod numbers;
pub(super) mod slices;
mod replace;

/// A host object the solve models.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HostObject {
    /// The bare realm and a host operation declared by its installation table.
    Globals,
    Operation(u32, HostRow),
    Library(&'static str),
    /// The console and its line writer are host values, like the argument vector.
    Console,
    ConsoleLog,
    /// `process`.
    Process,
    /// `process.argv`.
    Arguments,
    /// A fresh dense copy. Its elements may be read through the input
    /// while the source and this allocation are both unchanged.
    ArgumentSlice { at: (u32, u32), start: u32, end: u32 },
    /// A global table starting with the script name, without the executable.
    ScriptArguments,
}

/// An input the host guarantees at this access. Argument indices are in
/// process order (executable, script, then user arguments).
#[derive(Clone, Copy, Debug)]
pub enum Input {
    Count,
    Argument(crate::bytecode::Operand),
    FixedArgument(u32),
}

type HostBindings = std::collections::HashMap<&'static str, HostObject>;

/// The bare host supplies the global object's name and the same operation
/// descriptors that install its functions in the concrete realm.
#[derive(Clone, Default)]
pub(super) struct Bare {
    bodies: &'static [crate::bytecode::GlobalBody],
    installed: std::collections::HashMap<&'static str, u32>,
    strings: &'static [(&'static str, &'static str)],
    literals: std::collections::HashMap<&'static str, TextId>,
    methods: std::collections::HashMap<&'static str, HostBindings>,
    globals: HostBindings,
}

impl Bare {
    /// Keep only declarations with a staged row. A table can also have
    /// other members, so an unrecognized field remains unknown.
    fn install_methods(&mut self, host: &impl crate::Host) {
        host.global_methods(&mut |table, key, id| {
            if let Some(row) = host.function_row(id.0 as usize) {
                self.globals.insert(table, HostObject::Library(table));
                self.methods.entry(table).or_default()
                    .insert(key, HostObject::Operation(id.0, row));
            }
        });
    }
}

/// The host globals, by name.
const HOST_GLOBALS: [(Atom, HostObject); 2] = [
    (crate::vm::static_atoms::static_atom!("process"), HostObject::Process),
    (crate::vm::static_atoms::static_atom!("console"), HostObject::Console),
];

/// Resolve a name through the host-global table used by the abstract realm.
pub(crate) fn named_global(name: &str) -> Option<HostObject> {
    HOST_GLOBALS.iter().find_map(|(candidate, object)| {
        (crate::vm::static_atoms::name_text(*candidate) == name).then_some(*object)
    })
}

/// The fewest elements `process.argv` holds: the executable's path and the entry's.
const LEAST_ARGUMENTS: i64 = 2;

impl HostObject {
    pub(crate) fn named_member(self, name: &str) -> Option<Self> {
        match (self, name) {
            (Self::Process, "argv") => Some(Self::Arguments),
            (Self::Console, "log") => Some(Self::ConsoleLog),
            _ => None,
        }
    }

    fn ty(self) -> Type {
        Type::language(match self {
            Self::ConsoleLog | Self::Operation(..) => ValueType::Function,
            Self::Globals { .. } |
            Self::Library { .. } |
            Self::Console { .. } |
            Self::Process { .. } |
            Self::Arguments { .. } |
            Self::ArgumentSlice { .. } |
            Self::ScriptArguments { .. } => ValueType::Object,
        })
    }
}

impl Abstract {
    /// The stage of a closed program whose host binds exactly the global names `names` (its
    /// global object's own names, the realm's included).
    #[cold]
    pub fn close_host(&mut self, names: impl IntoIterator<Item = String>) {
        let mut names: Vec<Box<str>> = names.into_iter().map(String::into_boxed_str).collect();
        names.sort_unstable();
        // An empty inventory cannot certify absence in an ECMAScript
        // realm. Bare hosts supply their own declarations separately.
        self.host_names = (!names.is_empty()).then_some(names);
    }

    /// A bare realm has no ECMAScript holders. Track the names even
    /// of bindings without a row so unknown values never imply absence.
    #[cold]
    pub fn bare_host(host: &impl crate::Host, alias: &'static str) -> Self {
        let mut globals = std::collections::HashMap::new();
        let mut names = host.additional_globals();
        for binding in crate::HostGlobals::for_host(host).iter() {
            let id = binding.id();
            let index = id.0 as usize;
            let name = binding.key();
            if let Some(row) = host.function_row(index) {
                globals.insert(name, HostObject::Operation(id.0, row));
            } else if let Some(names) = &mut names {
                names.push(name);
            }
        }
        if let Some(name) = host.script_arguments() {
            globals.insert(name, HostObject::ScriptArguments);
        }
        globals.insert(alias, HostObject::Globals);
        let mut bare = Bare {
            globals,
            strings: host.global_strings(),
            bodies: host.global_bodies(),
            ..Bare::default()
        };
        bare.install_methods(host);
        let mut stage = Self::default();
        if let Some(mut names) = names {
            names.extend(bare.globals.keys().copied());
            names.extend(bare.strings.iter().map(|&(name, _)| name));
            names.extend(bare.bodies.iter().map(|body| body.name));
            stage.close_host(names.into_iter().map(str::to_owned));
        }
        stage.bare = Some(bare);
        stage
    }

    /// Match only declared bindings. A literal chunk has no parent and
    /// can never impersonate an installed closure with the same name.
    #[cold]
    pub(super) fn bind_globals(&mut self, set: &ProgramSet<'_>) {
        let Some(bare) = &mut self.bare else { return };
        bare.installed.clear();
        let count = set.function_count() as u32;
        for body in bare.bodies {
            let found = (0..count).rev().find(|&global| {
                let file = set.file(global);
                let header = set.header(global);
                header.parent == Some(0)
                    && header.name.is_some_and(|atom| {
                        &*set.names()[set.atom(file, atom.index() as u32).index()] == body.name
                    })
            });
            if let Some(index) = found {
                bare.installed.insert(body.name, index);
            }
        }
        bare.literals.clear();
        for &(name, text) in bare.strings {
            if let Some(index) = set.find_text(text) {
                bare.literals.insert(name, index);
            }
        }
    }

    /// The host object every record of `site` is, where its site is a host object's.
    pub fn host(&self, site: super::abstract_stage::Site) -> Option<HostObject> {
        match self.sites.get(site as usize)?.0 {
            Position::Host(object) => Some(object),
            Position::Allocation { .. } |
            Position::Construction { .. } |
            Position::Chunk { .. } |
            Position::Prototype { .. } |
            Position::Intrinsic { .. } |
            Position::Native { .. } |
            Position::Arguments { .. } |
            Position::Installed { .. } |
            Position::Rest { .. } |
            Position::View(..) |
            Position::Backing(_) => None,
        }
    }

    /// The host object global `name` names, if the host binds one there. Solve-time only: a global name is
    /// resolved once where the solve reads it.
    #[cold]
    pub(super) fn host_global(&mut self, name: &str) -> Option<Slot> {
        if let Some(bare) = &self.bare {
            if let Some(&function) = bare.installed.get(name) {
                let site = self.site_at(Position::Installed(function), Allocation::Closure { function });
                let value = self.record_of(site, AbstractWord::TOP);
                return Some(Slot { value, ty: Type::language(ValueType::Function) });
            }
            if let Some(&index) = bare.literals.get(name) {
                let mut slot = Slot::of_type(Type::language(ValueType::String));
                slot.value.points = super::abstract_stage::Points::string(index);
                return Some(slot);
            }
            let object = *bare.globals.get(name)?;
            return Some(self.host_object(object));
        }
        Some(self.host_object(named_global(name)?))
    }

    /// The host object `object` as a value: its one site's record.
    pub(super) fn host_object(&mut self, object: HostObject) -> Slot {
        let allocation = match object {
            HostObject::Globals
            | HostObject::Library(_)
            | HostObject::Operation(..)
            | HostObject::Process
            | HostObject::Console
            | HostObject::ConsoleLog => Allocation::Empty,
            HostObject::Arguments | HostObject::ArgumentSlice { .. } | HostObject::ScriptArguments => Allocation::Array {
                length: 0,
                numbers: false,
                one_based: object == HostObject::ScriptArguments,
            },
        };
        let site = self.site_at(Position::Host(object), allocation);
        let value = self.record_of(site, AbstractWord::TOP);
        Slot {
            value,
            ty: object.ty(),
        }
    }

    /// A host identity is usable only if every path holds that value.
    pub fn host_value(&self, slot: Slot) -> Option<HostObject> {
        // A host object has exactly one interned site (Position::Host).
        let &[site] = self.sites(slot.value) else {
            return None;
        };
        self.host(site).filter(|object| slot.ty == object.ty())
    }

    /// Keep the resolved callee unless the exact host operation is known.
    pub(super) fn call_effect(&self, callee: Slot, args: &[Slot], direct: bool) -> Effect {
        if direct && self.line_call(callee, args) {
            Effect::Line
        } else {
            Effect::Callee(callee)
        }
    }

    /// Which calls reduce to writing a line without further host steps.
    #[cold]
    fn line_call(&self, callee: Slot, args: &[Slot]) -> bool {
        match self.host_value(callee) {
            Some(HostObject::ConsoleLog) => true,
            Some(HostObject::Operation(_, HostRow::AsciiOrIntegerLine))
                if matches!(args, [arg] if arg.ty.int_range().is_some_and(|r| r.fits_int32())) => true,
            Some(HostObject::Operation(_, row)) => row.ascii_line(args, |slot| {
                slot.ty == Type::language(ValueType::String)
                    && (slot.value.points == super::abstract_stage::Points::ASCII
                        || self.string_indices(&slot.value).is_some_and(|indices| {
                        !indices.is_empty()
                            && indices.iter().all(|&i| {
                                self.objects.text_of(i).is_some_and(|text| text.is_ascii())
                            })
                    }))
            }),
            None |
            Some(HostObject::Globals) |
            Some(HostObject::Library { .. }) |
            Some(HostObject::Console) |
            Some(HostObject::Process) |
            Some(HostObject::Arguments) |
            Some(HostObject::ArgumentSlice { .. }) |
            Some(HostObject::ScriptArguments) => false,
        }
    }

    /// The result of a known host call. Its arguments can escape to the host.
    pub(super) fn host_result(
        &mut self,
        callee: Slot,
        arguments: impl Iterator<Item = Slot>,
    ) -> Option<Slot> {
        match self.host_value(callee)? {
            HostObject::ConsoleLog | HostObject::Operation(_, HostRow::AsciiLine | HostRow::AsciiOrIntegerLine) => {
                self.release(arguments);
                Some(super::abstract_objects::undefined())
            }
            HostObject::Globals |
            HostObject::Operation { .. } |
            HostObject::Library { .. } |
            HostObject::Console |
            HostObject::Process |
            HostObject::Arguments |
            HostObject::ArgumentSlice { .. } |
            HostObject::ScriptArguments => None,
        }
    }

    /// A host input is valid only before any program store, including
    /// through aliases or unknown keys. The abstract store is flow-insensitive.
    fn input_source(&mut self, base: Slot, atom: Atom) -> Option<HostObject> {
        let object = self.host_value(base)?;
        let &[site] = self.sites(base.value) else {
            return None;
        };
        self.watch(Location::Object(site));
        self.unmodified_field(site, atom)?;
        Some(object)
    }

    /// Fetching an original host binding executes no guest code. The
    /// dependency on the host site invalidates the proof on replacement.
    pub(super) fn silent_host_read(&mut self, base: Slot, atom: Atom) -> bool {
        matches!(self.input_source(base, atom), Some(HostObject::Globals | HostObject::Console))
    }

    /// A closed host identity alone cannot rule out a replaced property.
    pub(super) fn unmodified_field(&self, site: super::abstract_stage::Site, atom: Atom) -> Option<()> {
        let objects = &self.objects;
        if self.escaped()
            || objects.released.contains(site as usize)
            || objects.cells.contains_key(&(site, atom))
            || objects
                .cells
                .contains_key(&(site, super::abstract_keys::ANY_KEY))
            || objects.links.contains_key(&site)
        {
            return None;
        }
        Some(())
    }

    pub(super) fn field_read(
        &mut self,
        base: Slot,
        atom: Atom,
        destination: crate::bytecode::Register,
        read: Slot,
    ) -> Effect {
        if let Some(bare) = &self.bare
            && let Some(name) = self.objects.names.get(atom.index())
            && let Some(&index) = bare.literals.get(&**name)
            && self.input_source(base, atom) == Some(HostObject::Globals)
        {
            return Effect::Literal(index);
        }
        if atom == self.objects.length
            && self.input_source(base, atom) == Some(HostObject::Arguments)
        {
            return Effect::Input(Input::Count);
        }
        // The exact native is held by the realm. Reading it from a primitive
        // needs no object record while the implicit holder stays pristine.
        if base.ty == Type::language(ValueType::String) && self.realm_held(read) {
            let holder = self.holder_site(crate::vm::native_rows::Holder::StringPrototype);
            if self.pristine(holder) {
                return Effect::Virtual;
            }
        }
        // Consume the joined read, including releases and stores. The receiver
        // must be a single realm record before the lookup can disappear.
        if let Some(number) = numbers::exact_number(read) && self.realm_held(base) {
            return Effect::Constant(number);
        }
        Effect::Field {
            base,
            atom,
            access: super::abstract_frame::Access::Read(destination, read.number_held()),
        }
    }

    /// Shift only proven positive script indices. Index zero is the script
    /// spelling supplied by the host, which need not be a canonical path.
    pub(super) fn argument_read(
        &mut self,
        base: Slot,
        key: Slot,
        index: crate::bytecode::Operand,
    ) -> Option<Effect> {
        let input = match self.input_source(base, ELEMENTS)? {
            HostObject::Arguments if key.ty.is_subtype(Type::NUMBER) => Input::Argument(index),
            HostObject::ArgumentSlice { start, end, .. } => {
                let offset = start.checked_add(slices::fixed_index(key)?)?;
                if offset >= end {
                    return None;
                }
                Input::FixedArgument(offset)
            }
            HostObject::ScriptArguments => {
                let index = slices::fixed_index(key)?;
                if index == 0 {
                    return None;
                }
                Input::FixedArgument(index.checked_add(1)?)
            }
            HostObject::Globals |
            HostObject::Operation { .. } |
            HostObject::Library { .. } |
            HostObject::Console |
            HostObject::ConsoleLog |
            HostObject::Process |
            HostObject::Arguments => return None,
        };
        Some(Effect::Input(input))
    }

    /// The values installed on the host objects.
    pub(super) fn host_own(&mut self, object: HostObject, atom: Atom, name: &str) -> Option<Slot> {
        match object {
            HostObject::Arguments | HostObject::ArgumentSlice { .. } | HostObject::ScriptArguments if atom == ELEMENTS => {
                Some(Slot::of_type(Type::language(ValueType::String)))
            }
            HostObject::ScriptArguments => Some(super::abstract_objects::undefined()),
            HostObject::Globals if self.host_lacks(atom) => Some(super::abstract_objects::undefined()),
            HostObject::Globals => Some(self.host_global(name).unwrap_or(Slot::ANY)),
            HostObject::Library(table) => {
                let method = self.bare.as_ref()?.methods.get(table)?.get(name).copied();
                Some(method.map_or(Slot::ANY, |op| self.host_object(op)))
            }
            object @ (HostObject::Console | HostObject::Process) => object
                .named_member(name)
                .map(|member| self.host_object(member)),
            HostObject::Arguments if name == "length" => {
                IntRange::bounds(LEAST_ARGUMENTS, i64::from(i32::MAX)).map(Slot::of_ints)
            }
            HostObject::ConsoleLog
            | HostObject::Operation(..)
            | HostObject::Arguments
            | HostObject::ArgumentSlice { .. } => None,
        }
    }
}
