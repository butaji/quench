//! `Module.prototype`, which every CommonJS record inherits from its creation, so the main entry
//! runs without the `module` builtin. The object exists before the builtin does: its members are
//! one lazy group, installed on the first read of any of them, and the builtin's constructor takes
//! this object as its `prototype`.

use super::install::{install_prototype_accessors, install_prototype_methods};
use super::*;
use crate::modules::js::{Context, Outcome};

const PROTOTYPE_KEY: &str = "\0native:Module.prototype";
const PARENTS_KEY: &str = "\0native:Module.parents";

/// The members of the prototype group, in the order its initializer installs them.
const MEMBERS: &[&str] = &["constructor", "parent", "require", "_compile"];

/// The public `Module.prototype`, one object per realm.
pub(crate) fn module_prototype(context: &mut Context<'_>) -> Outcome {
    crate::modules::js::memo(context, PROTOTYPE_KEY, |context| {
        let prototype = context.object_rooted()?;
        let initializer =
            context.host_function_with_data(operation!("modulePrototypeInitialize"), prototype)?;
        let keys: Vec<RootId> = MEMBERS.iter().map(|name| context.string_rooted(name)).collect();
        let members: Vec<(RootId, bool, bool)> = keys.iter().map(|&key| (key, false, true)).collect();
        context.define_lazy_members_rooted(prototype, &members, initializer)?;
        for key in keys {
            context.release_root(key);
        }
        context.release_root(initializer);
        Ok(prototype)
    })
}

/// The parent map of the `Module` records: the weak map `module.parent` reads and writes.
pub(crate) fn module_parents(context: &mut Context<'_>) -> Outcome {
    crate::modules::js::memo(context, PARENTS_KEY, |context| {
        let global = context.global_root()?;
        let weak_map = get(context, global, "WeakMap")?;
        context.construct_rooted(weak_map, weak_map, &[])
    })
}

/// The prototype group's initializer: installs its members on the prototype it was given.
pub(crate) fn initialize(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let prototype = context.host_function_data()?;
    let parents = module_parents(context)?;
    install_prototype_accessors(context, prototype, parents)?;
    install_prototype_methods(context, prototype)?;
    Ok(context.undefined())
}
