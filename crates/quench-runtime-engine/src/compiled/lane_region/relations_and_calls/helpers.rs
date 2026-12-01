use super::*;

impl Lowering<'_, '_> {
    /// The first language kind of the known kinds that a value of type `ty` is a subtype of.
    pub(super) fn known_typeof_kind(ty: Type) -> Option<quench_runtime::ValueType> {
        [
            quench_runtime::ValueType::Number,
            quench_runtime::ValueType::Boolean,
            quench_runtime::ValueType::Null,
            quench_runtime::ValueType::Undefined,
            quench_runtime::ValueType::String,
            quench_runtime::ValueType::BigInt,
            quench_runtime::ValueType::Symbol,
        ]
        .into_iter()
        .find(|kind| ty != Type::NEVER && ty.is_subtype(Type::language(*kind)))
    }
}
