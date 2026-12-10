//! The TypeErrors of private-name access, in V8's wording. A refused access is classified once
//! from what its name denotes on the class (`PrivateKind`) and whether the target carries the
//! brand; that classification is a `PrivateRefusal`, and its message is the one table here. The
//! name is shown as `#label` (`private_identity_label`), never as the internal identity.

use crate::heap::PrivateBrand;
use crate::vm::property_key::PropertyKey;
use crate::vm::{Atom, JsError, ResidualProgram, Value, Vm};

/// The access a private name meets: a read, or a write (a store, or the brand check that
/// precedes a destructuring target's store).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::vm) enum PrivateAccess {
    Read,
    Write,
}

/// The element a private name denotes on its class. A field lives on each instance; a method or
/// accessor's function lives on the class, its home, which is where the name's element is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PrivateKind {
    Field,
    Method,
    Accessor { getter: bool, setter: bool },
}

/// The facts a refusal reads, gathered once per refused access.
struct PrivateSite {
    name: String,
    class: String,
    kind: PrivateKind,
    /// Whether the class itself carries the brand, which only a static method or accessor does.
    is_static: bool,
    /// Whether the target carries the brand of the name.
    declared: bool,
}

/// A refused private access or declaration, named by what V8 reports for it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum PrivateRefusal {
    UndeclaredField { name: String, access: PrivateAccess },
    Receiver { is_static: bool, class: String },
    MissingGetter { name: String },
    MissingSetter { name: String },
    NotWritable { name: String },
    DuplicateField { name: String },
    DuplicateMethods { class: String },
    InNonObject { name: String, value: String },
}

impl PrivateSite {
    /// The refusal `access` meets here; the element accepts every other access.
    fn refusal(&self, access: PrivateAccess) -> PrivateRefusal {
        let name = self.name.clone();
        match (self.declared, self.kind, access) {
            (false, PrivateKind::Field, _) => PrivateRefusal::UndeclaredField { name, access },
            (false, _, _) => PrivateRefusal::Receiver {
                is_static: self.is_static,
                class: self.class.clone(),
            },
            (true, PrivateKind::Accessor { getter: false, .. }, PrivateAccess::Read) => {
                PrivateRefusal::MissingGetter { name }
            }
            (true, PrivateKind::Accessor { setter: false, .. }, PrivateAccess::Write) => {
                PrivateRefusal::MissingSetter { name }
            }
            (true, PrivateKind::Method, PrivateAccess::Write) => {
                PrivateRefusal::NotWritable { name }
            }
            // A declared field, or an element the access accepts: a caller reaches this only
            // when the element refused the access, so the field message is the fallback.
            _ => PrivateRefusal::UndeclaredField { name, access },
        }
    }
}

impl PrivateRefusal {
    fn message(&self) -> String {
        match self {
            Self::DuplicateField { name } => {
                format!("Cannot initialize {name} twice on the same object")
            }
            Self::DuplicateMethods { class } => format!(
                "Cannot initialize private methods of class {class} twice on the same object"
            ),
            Self::InNonObject { name, value } => {
                format!("Cannot use 'in' operator to search for '{name}' in {value}")
            }
            _ => self.access_message(),
        }
    }

    fn access_message(&self) -> String {
        match self {
            Self::UndeclaredField {
                name,
                access: PrivateAccess::Read,
            } => format!(
                "Cannot read private member {name} from an object whose class did not declare it"
            ),
            Self::UndeclaredField {
                name,
                access: PrivateAccess::Write,
            } => format!(
                "Cannot write private member {name} to an object whose class did not declare it"
            ),
            Self::Receiver {
                is_static: true,
                class,
            } => format!("Receiver must be class {class}"),
            Self::Receiver {
                is_static: false,
                class,
            } => format!("Receiver must be an instance of class {class}"),
            Self::MissingGetter { name } => format!("'{name}' was defined without a getter"),
            Self::MissingSetter { name } => format!("'{name}' was defined without a setter"),
            Self::NotWritable { name } => format!("Private method '{name}' is not writable"),
            Self::DuplicateField { .. }
            | Self::DuplicateMethods { .. }
            | Self::InNonObject { .. } => {
                unreachable!("declaration refusals are messaged by `message`")
            }
        }
    }
}

impl Vm {
    /// The display name `#label` of private name `atom`. A name that is no identity (the
    /// compiler's overrides) shows as it is.
    fn private_display_name(&self, atom: Atom) -> String {
        let name = self.atom_name(atom);
        let label = crate::bytecode::private_identity_label(name).unwrap_or(name);
        format!("#{}", label.trim_start_matches('#'))
    }

    /// The class `home` declares, as V8 names it in messages: its creation name, so a `name`
    /// the class redefines does not change it, and `anonymous` for a class without one. An
    /// instance name's home is the prototype (the constructor's home object), whose class is its
    /// own `constructor` slot; a static name's home is the class itself.
    fn private_class_name(&self, home: Value) -> String {
        let class = match self.heap.function(home) {
            Some(_) => Some(home),
            None => self.own_property(home, self.atom.runtime.constructor),
        };
        class
            .and_then(|class| self.original_debug_name(class))
            .map(|name| name.host_string().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "anonymous".to_owned())
    }

    /// The element `atom` denotes on `home`, read from the home's own properties.
    fn private_kind(&self, home: Value, atom: Atom) -> PrivateKind {
        match self.property_attributes(home, PropertyKey::string(atom)) {
            None => PrivateKind::Field,
            Some(attributes) if attributes.accessor => PrivateKind::Accessor {
                getter: attributes.getter.is_some(),
                setter: attributes.setter.is_some(),
            },
            Some(_) => PrivateKind::Method,
        }
    }

    /// The site of private name `atom` as `target` reaches it, from the running frame's home.
    fn private_site(&mut self, p: &ResidualProgram, target: Value, atom: Atom) -> PrivateSite {
        let name = self.private_display_name(atom);
        let Some(home) = self.private_name_home(p, atom) else {
            return PrivateSite {
                name,
                class: String::new(),
                kind: PrivateKind::Field,
                is_static: false,
                declared: false,
            };
        };
        let brand = PrivateBrand { home, name: atom };
        PrivateSite {
            name,
            class: self.private_class_name(home),
            kind: self.private_kind(home, atom),
            is_static: self.has_private_name(home, brand),
            declared: self.has_private_name(target, brand),
        }
    }

    /// The TypeError of a refused `access` to private name `atom` of `target`.
    pub(in crate::vm) fn private_access_error(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        atom: Atom,
        access: PrivateAccess,
    ) -> JsError {
        let refusal = self.private_site(p, target, atom).refusal(access);
        self.type_error(p, refusal.message())
    }

    /// The TypeError of reading an accessor, named `atom`, that has no getter.
    pub(in crate::vm) fn private_missing_getter_error(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
    ) -> JsError {
        let name = self.private_display_name(atom);
        self.type_error(p, PrivateRefusal::MissingGetter { name }.message())
    }

    /// The TypeError of initializing private field `atom` on an object that has it.
    pub(in crate::vm) fn duplicate_private_field_error(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
    ) -> JsError {
        let name = self.private_display_name(atom);
        self.type_error(p, PrivateRefusal::DuplicateField { name }.message())
    }

    /// The TypeError of branding an object already branded with a method of class `home`.
    pub(in crate::vm) fn duplicate_private_methods_error(
        &mut self,
        p: &ResidualProgram,
        home: Value,
    ) -> JsError {
        let class = self.private_class_name(home);
        self.type_error(p, PrivateRefusal::DuplicateMethods { class }.message())
    }

    /// The TypeError of `#name in value` where `value` is not an object.
    pub(in crate::vm) fn private_in_error(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
        value: Value,
    ) -> JsError {
        let name = self.private_display_name(atom);
        let value = self.detail_string(value);
        self.type_error(p, PrivateRefusal::InNonObject { name, value }.message())
    }
}

/// Returns Node's TypeError message for reading undeclared private member `name` (e.g. `"#signal"`).
pub fn undeclared_private_read_message(name: &str) -> String {
    PrivateRefusal::UndeclaredField {
        name: name.to_owned(),
        access: PrivateAccess::Read,
    }
    .message()
}

/// Returns Node's TypeError message requiring receiver to be an instance of `class`.
pub fn receiver_instance_message(class: &str) -> String {
    PrivateRefusal::Receiver {
        class: class.to_owned(),
        is_static: false,
    }
    .message()
}
