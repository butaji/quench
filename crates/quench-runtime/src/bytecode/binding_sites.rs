//! Binding sites, eval and lexical binding kinds, and dispatch classes.

#[allow(unused_imports)]
use super::*;

/// Scoped binding projections at an instruction resume PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingSite {
    pub(crate) resume_pc: u32,
    pub(crate) bindings: Vec<EvalBinding>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct EvalBinding {
    pub(crate) atom: Atom,
    pub(crate) location: EvalBindingLocation,
    /// Active with scopes outside this declaration, relative to its activation.
    pub(crate) with_depth: u16,
    pub(crate) kind: LexicalBindingKind,
    pub(crate) declaration: EvalBindingDeclaration,
}

impl EvalBinding {
    /// Canonical atom order for construction, scope projection and decoding.
    #[inline]
    pub(crate) fn sort_by_atom(bindings: &mut [Self]) {
        bindings.sort_unstable_by_key(|binding| binding.atom);
    }
    #[inline]
    pub(crate) fn conflicts_with_var(self) -> bool {
        matches!(self.location, EvalBindingLocation::Local(_))
            && self.declaration == EvalBindingDeclaration::Lexical
            && self.kind != LexicalBindingKind::FunctionName
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub(crate) enum EvalBindingDeclaration {
    Lexical = 0,
    CatchParameter = 1,
    Variable = 2,
}

impl EvalBindingDeclaration {
    #[inline]
    pub(crate) fn from_binary_tag(tag: u8) -> Result<Self, String> {
        [Self::Lexical, Self::CatchParameter, Self::Variable]
            .into_iter()
            .find(|declaration| *declaration as u8 == tag)
            .ok_or_else(|| "invalid eval binding declaration".into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum EvalBindingLocation {
    Local(u16),
    Capture { depth: u16, slot: u16 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub(crate) enum LexicalBindingKind {
    Mutable = 0,
    Immutable = 1,
    FunctionName = 2,
    PrivateName = 3,
}

impl LexicalBindingKind {
    pub(crate) const ALL: [Self; 4] = [
        Self::Mutable,
        Self::Immutable,
        Self::FunctionName,
        Self::PrivateName,
    ];

    #[inline]
    pub(crate) fn capture_prefix(self) -> &'static str {
        match self {
            Self::Mutable => "\0quench:lexical-capture:",
            Self::Immutable => "\0quench:immutable-capture:",
            Self::FunctionName => "\0quench:function-name-capture:",
            Self::PrivateName => "\0quench:private-name-capture:",
        }
    }

    #[inline]
    pub(crate) fn from_binary_tag(tag: u8) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|kind| *kind as u8 == tag)
            .ok_or_else(|| "invalid lexical binding kind".into())
    }
}

#[inline]
pub(crate) fn private_identity_label(identity: &str) -> Option<&str> {
    let identity = identity.strip_prefix("\0quench:private:")?;
    let (_, label) = identity.rsplit_once(':')?;
    (!label.is_empty()).then_some(label)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum DispatchClass {
    /// The class a function without a numeric body takes, and a lowering's default.
    #[default]
    General,
    Numeric,
}
