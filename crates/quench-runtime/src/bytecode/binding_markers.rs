//! The compiler's hidden binding names and the rules that read them: the markers of the bindings the
//! compiler renames apart, and whether a name must live in its function's environment.
use super::*;

/// Infix of the compiler's hidden atom for a named function expression's own binding:
/// `{name}{SELF_BINDING_MARKER}{function id}`.
pub(crate) const SELF_BINDING_MARKER: &str = "\0quench:self-binding:";
/// Prefix of the compiler's hidden local for a block-scoped binding renamed apart from a
/// same-named binding of its function: `{BLOCK_BINDING_MARKER}{name}`.
pub(crate) const BLOCK_BINDING_MARKER: &str = "\0quench:block-binding:";
/// Prefix of a compiler temporary only its own function's code addresses through its slot (a loop's
/// iterator, a `finally` block's pending completion, a destructured catch value): no runtime lookup
/// names it, so it needs no environment slot beside the closures its function makes.
pub(crate) const FRAME_TEMPORARY_PREFIX: &str = "\0quench:frame:";
/// Separates the count `hidden_local` appends to a repeated hidden name; no source name has it.
pub(crate) const HIDDEN_LOCAL_SUFFIX: char = '\0';
/// The name a hidden renamed block binding has in source; other names are unchanged.
pub(crate) fn source_binding_name(name: &str) -> &str {
    name.strip_prefix(BLOCK_BINDING_MARKER)
        .map_or(name, |name| {
            name.split(HIDDEN_LOCAL_SUFFIX).next().unwrap_or(name)
        })
}
/// Whether a local named `name` must live in its function's environment whatever its
/// captures: other hidden bindings (lexical `this`, `new.target`, home objects, private
/// names, ...) are reached by name, not only through capture slots. A renamed block binding
/// a hidden argument slot (`HIDDEN_PARAMETER_PREFIX`) and a frame temporary (`FRAME_TEMPORARY_PREFIX`)
/// are reached only through their slots.
pub(crate) fn local_name_requires_environment(name: &str) -> bool {
    name.starts_with('\0')
        && !name.starts_with(BLOCK_BINDING_MARKER)
        && !name.starts_with(HIDDEN_PARAMETER_PREFIX)
        && !name.starts_with(FRAME_TEMPORARY_PREFIX)
}
/// The prefix of a class's home-object binding, which private brand checks and `super`
/// resolve by name through the enclosing environments.
pub(crate) const HOME_BINDING_PREFIX: &str = "\0quench:home:";
/// Whether the runtime finds local `name` by name from outside its own activation, so a
/// closure that never captures it may still read it: a home object (`HOME_BINDING_PREFIX`),
/// or a compiler binding its function's environment declares (`declares_environment_atom`),
/// which by-name loads of compiler bindings resolve (asked lazily: it scans the atoms).
pub(crate) fn local_name_read_by_name(
    name: &str,
    declared_in_environment: impl FnOnce() -> bool,
) -> bool {
    name.starts_with(HOME_BINDING_PREFIX)
        || (local_name_requires_environment(name) && declared_in_environment())
}
