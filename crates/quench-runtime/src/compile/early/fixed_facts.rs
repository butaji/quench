use super::*;

pub(in crate::compile) fn fixed_register_local_facts<'a>(
    body: &[Statement<'a>],
    expression: Option<&Expression<'a>>,
) -> FixedRegisterLocalFacts<'a> {
    // What the body's functions and classes reach is read only for a safe body that reads its
    // `arguments` (`arguments_mapping_unobserved`), which few do: walking every nested function
    // again for each body that encloses it was most of this pass. Such a body is walked again,
    // gathering the reach.
    let mut facts = Facts::new(false).walk(body, expression);
    // A body with a loop is walked again too: its parameters may stay in registers where no
    // function it makes names them (`closures_spare`), which keeps its loops compilable.
    if facts.safe
        && facts.closures.is_some()
        && (matches!(facts.arguments, ArgumentsUse::Reads) || facts.loops_seen)
    {
        facts = Facts::new(true).walk(body, expression);
    }
    FixedRegisterLocalFacts {
        // Promotion keeps every local of a body that makes no function or class.
        safe: facts.safe && facts.closures.is_none(),
        body_safe: facts.safe,
        arguments: facts.arguments,
        first_pass: facts.first_pass.filter(|_| !facts.unordered),
        last_references: facts.last_references,
        bound_names: facts.bound_names,
        nested_written_names: facts.nested_written_names,
        reached: facts.reaches,
        closures: facts.closures,
    }
}

impl FixedRegisterLocalFacts<'_> {
    /// Whether the body makes functions or classes and promotion is sound but for them: no
    /// direct eval or `with` in it, and its `arguments` use as `safe` allows.
    pub(in crate::compile) fn makes_closures_only(&self) -> bool {
        !self.safe && self.body_safe && self.closures.is_some()
    }

    /// Whether no function or class the body makes names any of `parameters`, nor observes the
    /// body's `arguments` or binds dynamically: each parameter is then the body's alone, and
    /// stays in a register as in a body that makes none. Known only for a walk that gathered
    /// what they reach.
    pub(in crate::compile) fn closures_spare(
        &self,
        mut parameters: impl Iterator<Item = impl AsRef<str>>,
    ) -> bool {
        self.closures.as_ref().is_some_and(|reach| {
            self.reached
                && !reach.observes_arguments
                && parameters.all(|parameter| {
                    !reach.referenced.contains(parameter.as_ref())
                        && !reach.assigned.contains(parameter.as_ref())
                })
        })
    }

    /// Whether a sloppy body that rebinds no parameter cannot observe its `arguments`
    /// mapping: it only reads the object while no function it makes assigns a parameter,
    /// or, making none, it passes the object on after its last reference to any parameter,
    /// so what writes the object's elements finds no parameter read after it.
    pub(in crate::compile) fn arguments_mapping_unobserved(
        &self,
        mut parameters: impl Iterator<Item = impl AsRef<str>>,
    ) -> bool {
        if !self.body_safe {
            return false;
        }
        match self.arguments {
            // Only a write to a parameter could make a read differ from the value passed:
            // the functions the body makes may not assign one, nor observe the binding.
            ArgumentsUse::Reads => self.closures.as_ref().is_none_or(|reach| {
                !reach.observes_arguments
                    && parameters.all(|parameter| !reach.assigned.contains(parameter.as_ref()))
            }),
            // A function the body makes may read a parameter at any later time.
            ArgumentsUse::Passes => {
                self.closures.is_none()
                    && self.first_pass.is_some_and(|pass| {
                        parameters.into_iter().all(|parameter| {
                            self.last_references
                                .get(parameter.as_ref())
                                .is_none_or(|&reference| reference < pass)
                        })
                    })
            }
            ArgumentsUse::None | ArgumentsUse::Escapes => false,
        }
    }
}
