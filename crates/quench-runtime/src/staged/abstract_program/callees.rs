//! The callees a call's callee word names: the closures its sites make, the one function a closure value alone
//! names, and the static argument a call is keyed by (`Calls::summary`). The solve resolves each call by these.

use super::super::abstract_flow::Solved;
use super::super::abstract_frame::{Effect, Slot};
use super::super::abstract_objects::records;
use super::super::abstract_stage::Abstract;
use crate::typed_ir::{Lattice, Type};
use quench_facts::ids::TextId;

/// The closures `slot` names: the function of each site it names, where every site is a closure; `None` where any
/// site makes no closure. An empty slot names no closure, so `Some(vec![])`. Solve-time only: each call's callees are
/// read once when the call is resolved.
#[cold]
pub(in crate::staged) fn closures(stage: &Abstract, slot: Slot) -> Option<Vec<u32>> {
    stage
        .sites(slot.value)
        .iter()
        .map(|&site| match stage.allocation(site) {
            crate::staged::Allocation::Closure { function } => Some(function),
            _ => None,
        })
        .collect()
}

/// The global functions a call effect enters, as the solve names them: the source of the one body a `Direct` call
/// enters, or the closures a `Callee` slot names when it is only records (`records`), since any other value may be
/// code the solve does not see. `None` where the effect names no such set; a caller treats that as an escape.
#[cold]
pub(in crate::staged) fn callees_of(
    stage: &Abstract,
    solved: &[Option<Solved>],
    effect: Option<Effect>,
) -> Option<Vec<u32>> {
    match effect? {
        Effect::Direct(body) | Effect::Super(body) => {
            Some(vec![solved.get(body as usize)?.as_ref()?.source])
        }
        Effect::Callee(slot) => {
            let functions = closures(stage, slot)?;
            (!functions.is_empty() && records(stage, slot)).then_some(functions)
        }
        _ => None,
    }
}

/// The one function a value names where the solve proves it a closure of one function alone: the build holds it
/// whole (its environment is the program's own), so no word carries it.
#[cold]
pub fn closure(stage: &Abstract, slot: Slot) -> Option<u32> {
    if slot.ty == Type::NEVER
        || !slot
            .ty
            .is_subtype(Type::language(crate::ValueType::Function))
    {
        return None;
    }
    let mut functions = stage
        .sites(slot.value)
        .iter()
        .map(|&site| match stage.allocation(site) {
            crate::staged::Allocation::Closure { function } => Some(function),
            crate::staged::Allocation::Empty
            | crate::staged::Allocation::Array { .. }
            | crate::staged::Allocation::ArrayOf { .. }
            | crate::staged::Allocation::RegExp { .. }
            | crate::staged::Allocation::ConstArray { .. }
            | crate::staged::Allocation::ObjectPair { .. }
            | crate::staged::Allocation::ObjectLiteral { .. }
            | crate::staged::Allocation::Template { .. }
            | crate::staged::Allocation::Concat { .. } => None,
        });
    let first = functions.next()??;
    functions
        .all(|function| function == Some(first))
        .then_some(first)
}

/// A direct call edge, independent of the number of arguments it carries.
pub(in crate::staged) struct CallEdge<'a> {
    pub at: (u32, u32),
    pub arguments: &'a [Slot],
    pub origins: &'a [super::Stored],
}

/// One static argument partitions incoming frames. A record key also
/// distinguishes marker payloads without specializing on their truth.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Argument {
    Origin { caller: u32, pc: u32 },
    Private { caller: u32, pc: u32 },
    Boolean {
        position: usize,
    },
    Text {
        position: usize,
        literal: TextId,
    },
    Record {
        position: usize,
        sites: super::super::abstract_stage::SiteSet,
        marker: Option<usize>,
    },
}

impl Argument {
    #[cold]
    pub(super) fn of(stage: &Abstract, edge: CallEdge<'_>) -> Option<Self> {
        let CallEdge { at, arguments: args, origins } = edge;
        // Keep capacity calls and bounded integer tuples distinct by edge.
        // Joining unrelated fields can widen a bounded product to a double.
        // The per-source version limit also bounds recursive contexts.
        if origins.iter().any(|cell| matches!(cell, super::Stored::ArgumentField(_))) {
            let caller = stage.readers.summary().unwrap_or(at.0);
            return Some(Self::Private { caller, pc: at.1 });
        }
        if stage.typed_keys() && Self::numeric_origin(args) {
            let caller = stage.readers.summary().unwrap_or(at.0);
            return Some(Self::Origin { caller, pc: at.1 });
        }
        let boolean_type = Type::language(crate::ValueType::Boolean);
        let mut view = None;
        let mut boolean = None;
        for (position, slot) in args.iter().enumerate() {
            if let Some(literal) = text_literal(stage, slot) {
                return Some(Self::Text { position, literal });
            }
            // Marker arguments and reference payloads cannot share a
            // storage class. Both truth values enter one summary.
            if boolean.is_none() && slot.ty == boolean_type {
                boolean = Some(position);
            }
            // Preserve the correlation between a view and its other arguments.
            // Key by allocation site, never by a runtime object or index.
            if view.is_none() && view_site(stage, slot).is_some() {
                view = Some(Self::Record { position, sites: slot.value.points.set(), marker: None });
            }
        }
        view.or_else(|| Self::record(stage, args, boolean))
            .or_else(|| boolean.map(|position| Self::Boolean { position }))
    }

    /// Separate calls in one factory must not spend each other's context
    /// budget. Group by lexical instruction, never by a recursive summary.
    fn origin(self, sources: &[u32]) -> Option<(u32, u32)> {
        match self {
            Self::Origin { caller, pc } | Self::Private { caller, pc } => Some((sources[caller as usize], pc)),
            Self::Record { .. } | Self::Boolean { .. } | Self::Text { .. } => None,
        }
    }

    pub(super) fn fits(self, versions: &[(Self, u32)], sources: &[u32]) -> bool {
        use super::MAX_VARIANTS;
        if versions.len() < MAX_VARIANTS {
            return true;
        }
        // Consecutive private updates depend on the preceding edge's
        // result. Pool spare contexts across these edges, while bounding
        // both the source and recursion at any one lexical instruction.
        if versions.len() >= MAX_VARIANTS * MAX_VARIANTS {
            return false;
        }
        let origin = self.origin(sources);
        let mut groups = smallvec::SmallVec::<[_; MAX_VARIANTS]>::new();
        let mut count = 0;
        for &(key, _) in versions {
            let group = key.origin(sources);
            if group == origin {
                count += 1;
            } else if !matches!(key, Self::Private { .. }) && !groups.contains(&group) {
                groups.push(group);
            }
        }
        count < MAX_VARIANTS
            && (matches!(self, Self::Private { .. }) || groups.len() < MAX_VARIANTS)
    }

    fn numeric_origin(args: &[Slot]) -> bool {
        match args {
            [] => true,
            [size] => size.ty != Type::NEVER && size.ty.is_subtype(Type::NUMBER),
            fields => fields.iter().all(|field| field.ty.is_int32()),
        }
    }

    /// Partition by one interned set of possible receiver layouts.
    /// An optional receiver can only complete the lookup on its table
    /// alternatives. Preserve the receiver even when storing a marker.
    fn record(stage: &Abstract, args: &[Slot], marker: Option<usize>) -> Option<Self> {
        if !stage.typed_keys() {
            return None;
        }
        let object = Type::language(crate::ValueType::Object).join(Type::NULLISH);
        for (position, slot) in args.iter().enumerate() {
            let sites = stage.sites(slot.value);
            if slot.ty.is_subtype(object) && !sites.is_empty()
                && sites.iter().all(|&site| stage.typed_table(site))
            {
                return Some(Self::Record { position, sites: slot.value.points.set(), marker });
            }
        }
        None
    }
}

/// The literal a string-typed argument names, when it names exactly one string constant.
#[cfg_attr(stencil_build, inline(always))]
pub(in crate::staged) fn text_literal(stage: &Abstract, slot: &Slot) -> Option<TextId> {
    if slot.ty != Type::language(crate::ValueType::String) {
        return None;
    }
    match stage.string_indices(&slot.value) {
        Some(&[literal]) => Some(literal),
        _ => None,
    }
}

/// The allocation site of an object-typed argument, when that site is a tracked view.
#[cfg_attr(stencil_build, inline(always))]
fn view_site(stage: &Abstract, slot: &Slot) -> Option<super::super::abstract_stage::Site> {
    if slot.ty != Type::language(crate::ValueType::Object) || stage.objects.views.is_empty() {
        return None;
    }
    match stage.sites(slot.value) {
        &[site] if stage.objects.views.contains_key(&site) => Some(site),
        _ => None,
    }
}
