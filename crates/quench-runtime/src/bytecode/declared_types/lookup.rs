//! The declared environment's lookups: the declared types, signatures, fields, members and
//! parameter classes a compiled body asks of its program, each by its position and name.

use super::*;

impl DeclaredTypes {
    /// The receiver layout (`DeclaredLayout`) of the base class starting at `class_start`, when
    /// the program declares one.
    #[quench_macros::test_visible]
    pub(crate) fn declared_layout(&self, class_start: u32) -> Option<&[Box<str>]> {
        self.layouts
            .iter()
            .rev()
            .find(|layout| layout.class_start == class_start)
            .map(|layout| &*layout.names)
    }

    /// The folded value of `enumeration.member`, when the program declares one.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the fact store's enum folding reads it next")
    )]
    #[inline]
    pub(crate) fn enum_constant(&self, enumeration: &str, member: &str) -> Option<&EnumConstant> {
        self.enum_constants
            .iter()
            .rev()
            .find(|(name, key, _)| &**name == enumeration && &**key == member)
            .map(|(_, _, value)| value)
    }

    /// The declared signature of the function whose source span starts at `start`, when declared.
    #[inline]
    pub fn declared_signature(&self, start: u32) -> Option<&DeclaredSignature> {
        self.signatures
            .iter()
            .rev()
            .find(|signature| signature.start == start)
    }

    /// The declared language types of local `name` of the function starting at `function`
    /// (`u32::MAX` for the top level), when the program declares one (the last declaration wins).
    pub fn declared_local(&self, function: u32, name: &str) -> Option<u16> {
        self.locals
            .iter()
            .rev()
            .find(|local| {
                local.function == function
                    && &*local.name == name
                    && local.languages != ANY_LANGUAGES
            })
            .map(|local| local.languages)
    }

    /// The declared element language types of local `name` of the function starting at `function`
    /// (`u32::MAX` for the top level), when its annotation is an array type with a closed element
    /// set (the last declaration wins).
    pub(crate) fn declared_local_elements(&self, function: u32, name: &str) -> Option<u16> {
        self.locals
            .iter()
            .rev()
            .find(|local| {
                local.function == function
                    && &*local.name == name
                    && local.elements != ANY_LANGUAGES
            })
            .map(|local| local.elements)
    }

    /// The declared language types of instance field `name` of the class starting at
    /// `class_start`, when the program declares one (the last declaration wins). // AUDIT(TOD-2540 #41) open work order (do it, then delete this comment; never delete it unfixed): Remove this linear name scan; resolve the field's slot from the atom recorded at compile time.
    pub fn declared_field(&self, class_start: u32, name: &str) -> Option<u16> {
        self.fields
            .iter()
            .rev()
            .find(|field| {
                !field.is_static
                    && field.class_start == class_start
                    && &*field.name == name
                    && field.languages != ANY_LANGUAGES
            })
            .map(|field| field.languages)
    }

    /// The declared element language types of instance field `name` of the class starting at
    /// `class_start`, when its annotation is an array type with a closed element set (the last
    /// declaration wins).
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "the object model reads array element types next")
    )]
    pub(crate) fn declared_field_elements(&self, class_start: u32, name: &str) -> Option<u16> {
        self.fields
            .iter()
            .rev()
            .find(|field| {
                !field.is_static
                    && field.class_start == class_start
                    && &*field.name == name
                    && field.elements != ANY_LANGUAGES
            })
            .map(|field| field.elements)
    }

    /// The declared language types of property `name` of parameter `parameter` of the function
    /// starting at `function`, from its type literal, when the program declares one (the last
    /// declaration wins).
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "the fact store reads parameter members next")
    )]
    pub fn declared_member(&self, function: u32, parameter: u16, name: &str) -> Option<u16> {
        self.members
            .iter()
            .rev()
            .find(|member| {
                member.function == function
                    && member.parameter == parameter
                    && &*member.name == name
            })
            .map(|member| member.languages)
    }

    /// The class (its span start) that parameter `parameter` of the function starting at
    /// `function` is declared an instance of, when the program declares one (the last declaration wins).
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "the fact store reads parameter classes next")
    )]
    #[inline]
    pub fn declared_parameter_class(&self, function: u32, parameter: u16) -> Option<u32> {
        self.parameter_classes
            .iter()
            .rev()
            .find(|entry| entry.function == function && entry.parameter == parameter)
            .map(|entry| entry.class)
    }

    /// The declared language types of property `member` of local `local` of the function starting at
    /// `function` (`u32::MAX` for the top level), from its object annotation, when the program declares
    /// one (the last declaration wins).
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "the object model seeds local member reads next")
    )]
    pub(crate) fn declared_local_member(
        &self,
        function: u32,
        local: &str,
        member: &str,
    ) -> Option<u16> {
        self.local_members
            .iter()
            .rev()
            .find(|entry| {
                entry.function == function && &*entry.local == local && &*entry.member == member
            })
            .map(|entry| entry.languages)
    }

    /// The named-resolved language types of parameter `parameter` of the function starting at
    /// `function`, when they differ from the name-free reading (the last declaration wins).
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "the parameter table is read by the tests and the function's declared_parameters"
        )
    )]
    #[inline]
    pub(crate) fn declared_parameter(&self, function: u32, parameter: u16) -> Option<u16> {
        self.parameters
            .iter()
            .rev()
            .find(|entry| entry.function == function && entry.parameter == parameter)
            .map(|entry| entry.languages)
    }
}
