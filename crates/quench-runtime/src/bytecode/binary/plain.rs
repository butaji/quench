//! The plain records' encodings: each record's writer and reader generated from its fields in
//! wire order, so a record's layout is written once. A record whose reading checks its fields
//! keeps a hand-written pair beside its callers.

use super::*;
use crate::bytecode::{
    DeclaredLocal, DeclaredLocalMember, DeclaredMember, DeclaredParameter, DeclaredParameterClass,
    DeclaredSignature,
};
use crate::bytecode::declared_types::DeclaredDoc;

plain_record! {
    /// A function's declared signature (`DeclaredSignature`).
    write_declared_signature, read_declared_signature => DeclaredSignature {
        start: u32,
        returns: u16,
        rest: u16,
        this: u16,
    }
}

plain_record! {
    /// A declared local binding (`DeclaredLocal`).
    write_declared_local, read_declared_local => DeclaredLocal {
        function: u32,
        name: boxed,
        languages: u16,
        elements: u16,
    }
}

plain_record! {
    /// A property a parameter's type literal declares (`DeclaredMember`).
    write_declared_member, read_declared_member => DeclaredMember {
        function: u32,
        parameter: u16,
        name: boxed,
        languages: u16,
    }
}

plain_record! {
    /// A property a local binding's object annotation declares (`DeclaredLocalMember`).
    write_declared_local_member, read_declared_local_member => DeclaredLocalMember {
        function: u32,
        local: boxed,
        member: boxed,
        languages: u16,
    }
}

plain_record! {
    /// A parameter whose annotation names a class (`DeclaredParameterClass`).
    write_declared_parameter_class, read_declared_parameter_class => DeclaredParameterClass {
        function: u32,
        parameter: u16,
        class: u32,
    }
}

plain_record! {
    /// A parameter whose type names resolve to a language set (`DeclaredParameter`).
    write_declared_parameter, read_declared_parameter => DeclaredParameter {
        function: u32,
        parameter: u16,
        languages: u16,
    }
}

plain_record! {
    /// A JSDoc comment that types a function from outside its text (`DeclaredDoc`).
    write_declared_doc, read_declared_doc => DeclaredDoc {
        function: u32,
        start: u32,
        end: u32,
    }
}

plain_record! {
    /// A method site: its atom, cache site, arguments and receiver path (`MethodSite`).
    write_method_site, read_method_site => MethodSite {
        atom: atom,
        cache_site: u16,
        argument_start: u32,
        argument_count: u16,
        receiver_path: receiver,
    }
}

plain_record! {
    /// A regexp literal site: its constants and whether it only serves as a receiver.
    write_regexp_literal_site, read_regexp_literal_site => RegExpLiteralSite {
        pattern_constant: u32,
        flags_constant: u32,
        receiver: bool,
    }
}
