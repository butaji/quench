//! The builtin globals and methods a closed world knows exactly: their effects are local and
//! typed, so a call or construction of one is proven, never an unknown escape sink.
//!
//! A name is admitted only while nothing else can answer for it: the program stores no property of
//! that name (`Census`: a user `Math.random` is a closure, not the builtin), and the global it names
//! is one the closed world keeps (`Hosts::of`). The proof is a name plus a receiver fact, never a
//! per-use guard: a call classified here is a proven call in the audit (`AotFacts::host_calls`).

use super::census::Census;
use super::value::{Fact, Key, Origin};
use crate::bytecode::ResidualProgram;
use crate::typed_ir::Type;

/// A builtin global whose properties the closed world knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Host {
    Math,
    Date,
    Console,
    Print,
    Number,
    String,
    Array,
    Error,
}

/// What a known host operation yields, and whether it writes an array.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HostOp {
    /// A Number (`Math.log`, `Date.now`, `charCodeAt`).
    Number,
    /// A String (`toFixed`, `concat`).
    String,
    /// An object of no class (`new Date`, `new Error`).
    Object,
    /// An array whose length a constant argument fixes (`new Array(n)`).
    Array,
    /// An array or string length.
    Length,
    /// `Array.prototype.push`: the new length, storing its argument into the array.
    Push,
    /// A call whose value is `undefined` (`console.log`, `print`).
    Void,
}

impl HostOp {
    /// The type a register holding this operation's result takes.
    pub(super) const fn result(self) -> Type {
        match self {
            Self::Number | Self::Length | Self::Push => Type::NUMBER,
            Self::String => Type::language(crate::ValueType::String),
            Self::Object | Self::Array => Type::DIRECT_OBJECT_FAMILY,
            Self::Void => Type::language(crate::ValueType::Undefined),
        }
    }

    /// Whether the call stores its first argument into its receiver's array (`Push`).
    pub(super) const fn pushes(self) -> bool {
        matches!(self, Self::Push)
    }
}

/// The program's builtin names, resolved to the atoms they intern to, and the properties it stores
/// itself (which therefore name no builtin method).
pub(super) struct Hosts {
    /// The atom of each admitted builtin global, to the global it is.
    globals: Vec<(u32, Host)>,
    /// The atoms of the properties the program stores: a host property is none of these.
    written: std::collections::BTreeSet<u32>,
    /// The atoms of the host methods the closed world types.
    number_methods: std::collections::BTreeSet<u32>,
    string_methods: std::collections::BTreeSet<u32>,
    console_methods: std::collections::BTreeSet<u32>,
    date_methods: std::collections::BTreeSet<u32>,
    length: Option<u32>,
    push: Option<u32>,
    to_fixed: Option<u32>,
    to_precision: Option<u32>,
    char_code_at: Option<u32>,
    concat: Option<u32>,
}

impl Hosts {
    /// No host names: the untyped pass, which resolves no callee and reads no array.
    pub(super) fn empty() -> Self {
        Self { globals: Vec::new(), written: Default::default(), number_methods: Default::default(), string_methods: Default::default(),
            console_methods: Default::default(), date_methods: Default::default(), length: None, push: None, to_fixed: None, to_precision: None,
            char_code_at: None, concat: None }
    }

    /// The host names `program` uses, each admitted only while no write reaches its global or a
    /// property of its name (`census`).
    pub(super) fn of(program: &ResidualProgram, census: &Census) -> Self {
        let atom = |text: &str| program.atoms.iter().position(|name| name == text).map(|atom| atom as u32);
        let global = |text: &str, host: Host| atom(text).filter(|atom| !census.writes_global(*atom)).map(|atom| (atom, host));
        let methods = |names: &[&str]| names.iter().filter_map(|name| atom(name)).filter(|atom| !census.writes_member(*atom)).collect();
        Self {
            globals: [("Math", Host::Math), ("Date", Host::Date), ("console", Host::Console), ("print", Host::Print),
                ("Number", Host::Number), ("String", Host::String), ("Array", Host::Array), ("Error", Host::Error)]
                .into_iter().filter_map(|(text, host)| global(text, host)).collect(),
            written: census.written_members().clone(),
            number_methods: methods(&["log", "pow", "sqrt", "floor", "abs", "min", "max", "round"]),
            string_methods: methods(&["charCodeAt", "fromCharCode", "slice", "substring", "indexOf"]),
            console_methods: methods(&["log", "error", "warn", "info"]),
            date_methods: methods(&["now", "getTime", "valueOf"]),
            length: atom("length").filter(|atom| !census.writes_member(*atom)),
            push: atom("push").filter(|atom| !census.writes_member(*atom)),
            to_fixed: atom("toFixed").filter(|atom| !census.writes_member(*atom)),
            to_precision: atom("toPrecision").filter(|atom| !census.writes_member(*atom)),
            char_code_at: atom("charCodeAt").filter(|atom| !census.writes_member(*atom)),
            concat: atom("concat").filter(|atom| !census.writes_member(*atom)),
        }
    }

    /// The builtin global `atom` names.
    pub(super) fn global(&self, atom: u32) -> Option<Host> {
        self.globals.iter().find(|(name, _)| *name == atom).map(|(_, host)| *host)
    }

    /// The construction `new atom(...)` is, where the global is a host constructor.
    pub(super) fn construct(&self, atom: u32) -> Option<HostOp> {
        match self.global(atom)? {
            Host::Array => Some(HostOp::Array),
            Host::Date | Host::Console | Host::Number | Host::String | Host::Error => Some(HostOp::Object),
            Host::Math | Host::Print => None,
        }
    }

    /// The host operation a call through `callee` on `receiver` is, where the name is a builtin's.
    pub(super) fn call(&self, callee: Option<Origin>, receiver: Fact) -> Option<HostOp> {
        match callee? {
            Origin::Binding(Key::Global(atom)) => self.global_call(atom),
            Origin::Member(atom) | Origin::MemberOn { atom, .. } => self.member_call(atom, receiver),
            _ => None,
        }
    }

    /// The host operation a direct global call is: a constructor, or `print`.
    fn global_call(&self, atom: u32) -> Option<HostOp> {
        self.construct(atom).or_else(|| (self.global(atom) == Some(Host::Print)).then_some(HostOp::Void))
    }

    /// The host operation a member call is: on a builtin global's object, or on a typed receiver.
    fn member_call(&self, atom: u32, receiver: Fact) -> Option<HostOp> {
        if let Some(Origin::Binding(Key::Global(global))) = receiver.origin
            && let Some(host) = self.global(global)
        {
            return self.on_global(host, atom);
        }
        self.typed_member(atom, receiver)
    }

    /// The host operation a member call on a String or array is.
    fn typed_member(&self, atom: u32, receiver: Fact) -> Option<HostOp> {
        if receiver.array.is_some() {
            if Some(atom) == self.length { return Some(HostOp::Length); }
            if Some(atom) == self.push { return Some(HostOp::Push); }
        }
        self.string_member(atom, receiver)
    }

    /// The host operation a member call on a String or a Number's formatting method is.
    fn string_member(&self, atom: u32, receiver: Fact) -> Option<HostOp> {
        let string = receiver.ty.is_subtype(Type::language(crate::ValueType::String));
        if Some(atom) == self.length && string { return Some(HostOp::Length); }
        if Some(atom) == self.char_code_at && string { return Some(HostOp::Number); }
        if Some(atom) == self.concat && string { return Some(HostOp::String); }
        if Some(atom) == self.to_fixed || Some(atom) == self.to_precision {
            return receiver.ty.is_subtype(Type::NUMBER).then_some(HostOp::String);
        }
        None
    }

    /// The host operation `atom` is on `host`'s object.
    fn on_global(&self, host: Host, atom: u32) -> Option<HostOp> {
        match host {
            Host::Math if self.number_methods.contains(&atom) => Some(HostOp::Number),
            Host::Date if self.date_methods.contains(&atom) => Some(HostOp::Number),
            Host::Number if self.to_fixed == Some(atom) || self.to_precision == Some(atom) => Some(HostOp::String),
            Host::String if self.string_methods.contains(&atom) || self.concat == Some(atom) => Some(HostOp::String),
            Host::Console if self.console_methods.contains(&atom) => Some(HostOp::Void),
            _ => None,
        }
    }
}
