//! Matches a shared Wasm value against the expected result of a wast directive.

use quench_runtime::{WasmType, WasmValue};
use wast::core::WastRetCore;

use super::Store;
use crate::wast_values::scalar_matches;

impl Store {
    pub(crate) fn matches_result(&self, got: &WasmValue, want: &WastRetCore<'_>) -> bool {
        use wasmparser::AbstractHeapType as Heap;
        let kind = match want {
            WastRetCore::Either(options) => {
                return options.iter().any(|want| self.matches_result(got, want));
            }
            WastRetCore::RefHost(id) | WastRetCore::RefExtern(Some(id)) => {
                return self.host_reference_matches(want, got, id);
            }
            WastRetCore::RefI31 => Heap::I31,
            WastRetCore::RefStruct => Heap::Struct,
            WastRetCore::RefArray => Heap::Array,
            WastRetCore::RefEq => Heap::Eq,
            WastRetCore::RefAny => Heap::Any,
            _ => return scalar_matches(want, *got),
        };
        self.runtime.wasm_value_matches_type(
            *got,
            WasmType::Reference {
                kind: quench_runtime::WasmReferenceKind::Internal(kind),
                nullable: false,
            },
        )
    }

    /// Whether `got` is the host reference that `want` names by its script token `id`.
    fn host_reference_matches(&self, want: &WastRetCore<'_>, got: &WasmValue, id: &u32) -> bool {
        let expected = self
            .host_references
            .get(id)
            .and_then(|&root| self.runtime.rooted_value(root));
        let actual = match (want, got) {
            (WastRetCore::RefExtern(_), WasmValue::ExternRef(value)) => Some(*value),
            (WastRetCore::RefHost(_), WasmValue::GcRef(_)) => {
                self.runtime.externalize_wasm_reference(*got).ok()
            }
            _ => None,
        };
        expected.is_some() && actual == expected
    }
}
