use super::*;

/// Writes a global read's `value` to `destination` as a tagged word of a Stable fact of `ty`.
pub(super) fn write_global_read(
    frame: &mut EmitFrame<'_>,
    stage: &mut Emit<'_, '_>,
    destination: Register,
    value: ir::Value,
    ty: Type,
) {
    let fact = if ty == Type::ANY {
        RegisterFact::definition(ty, Representation::Tagged)
    } else {
        RegisterFact::admit(Fact {
            ty,
            representation: Representation::Tagged,
            binding: BindingTime::Stable,
            proof: Proof::Dependency,
            projection: Projection::Exact,
        })
        .expect("a Stable fact's dependency proves any type")
    };
    <EmitFrame<'_> as quench_runtime::staged::Frame<Emit<'_, '_>>>::write(
        frame,
        stage,
        destination,
        value,
        fact,
    );
}
