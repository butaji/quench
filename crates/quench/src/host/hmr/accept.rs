//! Which module updates are accepted, by the module itself or by the importers it is part of.

use super::AcceptCallback;
use super::object::{
    ACCEPT_CALLBACKS, DECLINED, DEPENDENCY_ACCEPTS, INVALIDATED, REGISTRATION_CALLBACK,
    REGISTRATION_DEPENDENCIES, REGISTRATION_EXPECTS_ARRAY, SELF_ACCEPTED, flag,
};
use crate::modules::js::Context;
use quench_runtime::{RootId, RootedError};
use rustc_hash::FxHashSet;

/// A module that declined updates or invalidated itself rejects the update being applied;
/// lifecycle callbacks may do either, so it is checked before and after they run.
pub(crate) fn rejected(context: &mut Context<'_>, hot: RootId) -> Result<bool, RootedError> {
    Ok(flag(context, hot, DECLINED)? || flag(context, hot, INVALIDATED)?)
}

/// `hot`'s own accept callbacks, when it accepted itself.
fn self_accept_callbacks(
    context: &mut Context<'_>,
    hot: RootId,
) -> Result<Option<Vec<AcceptCallback>>, RootedError> {
    if !flag(context, hot, SELF_ACCEPTED)? {
        return Ok(None);
    }
    let callbacks = context.get_named_property_rooted(hot, ACCEPT_CALLBACKS)?;
    Ok(Some(
        context
            .array_like_values_rooted(callbacks)?
            .into_iter()
            .map(|callback| AcceptCallback {
                callback,
                arguments: quench_runtime::ModuleAcceptArguments::Namespace,
            })
            .collect(),
    ))
}

/// The callbacks an importer's `hot` registered for a dependency it imports by
/// `specifiers`; none unless every one of those specifiers is accepted.
fn dependency_accept_callbacks(
    context: &mut Context<'_>,
    hot: RootId,
    specifiers: &[String],
) -> Result<Option<Vec<AcceptCallback>>, RootedError> {
    if specifiers.is_empty() {
        return Ok(None);
    }
    let registrations = context.get_named_property_rooted(hot, DEPENDENCY_ACCEPTS)?;
    let mut callbacks = Vec::new();
    let mut accepted = FxHashSet::default();
    for registration in context.array_like_values_rooted(registrations)? {
        callbacks.extend(registration_callback(
            context,
            registration,
            specifiers,
            &mut accepted,
        )?);
    }
    Ok(specifiers
        .iter()
        .all(|specifier| accepted.contains(specifier))
        .then_some(callbacks))
}

/// The callback one importer registration contributes for the imported `specifiers`, which
/// it marks in `accepted`; none when the callback is absent or accepts none of them.
fn registration_callback(
    context: &mut Context<'_>,
    registration: RootId,
    specifiers: &[String],
    accepted: &mut FxHashSet<String>,
) -> Result<Option<AcceptCallback>, RootedError> {
    let dependencies =
        context.get_named_property_rooted(registration, REGISTRATION_DEPENDENCIES)?;
    let dependencies = context.array_like_values_rooted(dependencies)?;
    let callback = context.get_named_property_rooted(registration, REGISTRATION_CALLBACK)?;
    let expects_array = flag(context, registration, REGISTRATION_EXPECTS_ARRAY)?;
    let updated_indices = accepted_indices(context, &dependencies, specifiers, accepted)?;
    if updated_indices.is_empty() || !context.is_callable_rooted(callback)? {
        return Ok(None);
    }
    let arguments = accept_arguments(expects_array, dependencies.len(), updated_indices);
    Ok(Some(AcceptCallback {
        callback,
        arguments,
    }))
}

/// The indices of `dependencies` that name one of `specifiers`; each such name is marked in
/// `accepted`.
fn accepted_indices(
    context: &mut Context<'_>,
    dependencies: &[RootId],
    specifiers: &[String],
    accepted: &mut FxHashSet<String>,
) -> Result<Vec<usize>, RootedError> {
    let mut indices = Vec::new();
    for (index, dependency) in dependencies.iter().enumerate() {
        let Some(dependency) = context.string_text(*dependency)? else {
            continue;
        };
        if specifiers.contains(&dependency) {
            accepted.insert(dependency);
            indices.push(index);
        }
    }
    Ok(indices)
}

/// The namespace an accept callback receives: the module itself, or an array of the
/// `length` dependencies' namespaces with the updated ones filled in.
fn accept_arguments(
    expects_array: bool,
    length: usize,
    updated_indices: Vec<usize>,
) -> quench_runtime::ModuleAcceptArguments {
    if expects_array {
        quench_runtime::ModuleAcceptArguments::NamespaceArray {
            length,
            updated_indices,
        }
    } else {
        quench_runtime::ModuleAcceptArguments::Namespace
    }
}

/// How an update reaches the program: the module accepts itself, or its importers accept it.
pub(crate) struct AcceptPlan {
    pub(crate) callbacks: Vec<AcceptCallback>,
    /// The accepting importers' hot objects, rechecked for rejection after the update.
    pub(crate) importer_hots: Vec<RootId>,
}

/// Which loader's update semantics apply. A CommonJS importer holds the old `exports`
/// object itself, so its update needs a callback that can rebind it; an ES importer keeps
/// its own bindings, so a self-accepting module needs no importer participation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModuleSystem {
    CommonJs,
    Module,
}

/// Whether and how the update of the module with `hot` is accepted. `importers` pairs
/// each loaded importer's hot object (none when it has no hot API) with its specifiers.
pub(crate) fn accept_plan(
    context: &mut Context<'_>,
    system: ModuleSystem,
    hot: Option<RootId>,
    importers: &[(Option<RootId>, Vec<String>)],
) -> Result<Option<AcceptPlan>, RootedError> {
    if hot_rejects(context, hot)? {
        return Ok(None);
    }
    let self_callbacks = own_callbacks(context, hot)?;
    let Some(importers_needed) = needs_importers(system, self_callbacks.as_deref()) else {
        return Ok(self_callbacks.map(|callbacks| AcceptPlan {
            callbacks,
            importer_hots: Vec::new(),
        }));
    };
    if self_callbacks.is_none() && importers.is_empty() {
        return Ok(None);
    }
    accept_through_importers(
        context,
        system,
        self_callbacks.unwrap_or_default(),
        importers,
        importers_needed,
    )
}

fn hot_rejects(context: &mut Context<'_>, hot: Option<RootId>) -> Result<bool, RootedError> {
    match hot {
        Some(hot) => rejected(context, hot),
        None => Ok(false),
    }
}

fn own_callbacks(
    context: &mut Context<'_>,
    hot: Option<RootId>,
) -> Result<Option<Vec<AcceptCallback>>, RootedError> {
    match hot {
        Some(hot) => self_accept_callbacks(context, hot),
        None => Ok(None),
    }
}

/// Whether importers must take part, given the module's own callbacks; `None` when those
/// callbacks alone accept an ES module's update.
fn needs_importers(
    system: ModuleSystem,
    self_callbacks: Option<&[AcceptCallback]>,
) -> Option<bool> {
    match (self_callbacks, system) {
        (None, _) => Some(true),
        (Some(_), ModuleSystem::Module) => None,
        // CommonJS importers keep the old exports unless the module's own callback runs.
        (Some(callbacks), ModuleSystem::CommonJs) => Some(callbacks.is_empty()),
    }
}

/// One importer's part in an update, as the plan needs it.
enum ImporterPart {
    /// The importer rejects the update, so the whole update is.
    Rejected,
    /// The importer has no usable callbacks for the update.
    Absent,
    Accepted(Vec<AcceptCallback>),
}

fn importer_part(
    context: &mut Context<'_>,
    system: ModuleSystem,
    importer_hot: Option<RootId>,
    specifiers: &[String],
) -> Result<ImporterPart, RootedError> {
    let Some(hot) = importer_hot else {
        return Ok(ImporterPart::Absent);
    };
    if rejected(context, hot)? {
        return Ok(ImporterPart::Rejected);
    }
    match dependency_accept_callbacks(context, hot, specifiers)? {
        Some(callbacks) if system == ModuleSystem::Module || !callbacks.is_empty() => {
            Ok(ImporterPart::Accepted(callbacks))
        }
        _ => Ok(ImporterPart::Absent),
    }
}

fn accept_through_importers(
    context: &mut Context<'_>,
    system: ModuleSystem,
    mut callbacks: Vec<AcceptCallback>,
    importers: &[(Option<RootId>, Vec<String>)],
    importers_needed: bool,
) -> Result<Option<AcceptPlan>, RootedError> {
    let mut importer_hots = Vec::new();
    for (importer_hot, specifiers) in importers {
        match importer_part(context, system, *importer_hot, specifiers)? {
            ImporterPart::Rejected => return Ok(None),
            ImporterPart::Accepted(importer_callbacks) => {
                callbacks.extend(importer_callbacks);
                importer_hots.extend(*importer_hot);
            }
            ImporterPart::Absent if importers_needed => return Ok(None),
            ImporterPart::Absent => {}
        }
    }
    Ok(Some(AcceptPlan {
        callbacks,
        importer_hots,
    }))
}
