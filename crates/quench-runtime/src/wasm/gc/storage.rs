use super::*;

pub(crate) fn storage_subtype(
    source: StorageType,
    source_owner: &super::super::WasmTypes,
    destination: StorageType,
    destination_owner: &super::super::WasmTypes,
) -> bool {
    match (source, destination) {
        (StorageType::I8, StorageType::I8) | (StorageType::I16, StorageType::I16) => true,
        (StorageType::Val(source), StorageType::Val(destination)) => {
            match (
                source_owner.callable_value_type(source),
                destination_owner.callable_value_type(destination),
            ) {
                (Some(source), Some(destination)) => {
                    source_owner.value_subtype(source, destination_owner, destination)
                }
                _ => false,
            }
        }
        _ => false,
    }
}
