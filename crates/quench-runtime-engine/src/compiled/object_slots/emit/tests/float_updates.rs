//! Emitted object slot tests: float updates.

use super::*;

/// A field update over raw-double slots (nbody's `a.vx -= dx * b.m * mag`) is a `load.f64` per
/// operand, the arithmetic and one store, with no tag test or box, and it computes what the
/// interpreter's reads and writes of the same slots do.
#[test]
fn a_float_slot_update_is_loads_arithmetic_and_a_store() {
    with_float_slots(|| {
        let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
        let (memory, clif) = compiled_float_update(&*isa);
        assert_eq!(clif.matches("load.f64").count(), 2, "{clif}");
        assert_eq!(clif.matches("fmul").count(), 2, "{clif}");
        assert_eq!(clif.matches("fsub").count(), 1, "{clif}");
        assert_eq!(clif.matches("store").count(), 1, "{clif}");
        assert!(!clif.contains("bitcast"), "{clif}");
        let mut heap = Heap::new();
        heap.track_slot_representations(&[(0, None), (3, None)]);
        let object = heap.alloc_object_with_properties(
            Value::NULL,
            1,
            &[Value::number(1.5), Value::number(2.0), Value::number(0.25)],
        );
        let record = heap.object(object).unwrap() as *const Object as u64;
        // SAFETY: the function reads and writes the record's arena run, which is live.
        let run = unsafe {
            std::mem::transmute::<*mut u8, unsafe extern "C" fn(u64, u64, f64, f64)>(
                memory.pointer(),
            )
        };
        unsafe { run(record, heap.property_values_base() as u64, 0.5, 4.0) };
        let read = |slot| heap.property_get(heap.object(object).unwrap(), slot);
        assert_eq!(
            (read(0), read(1), read(2)),
            (
                Some(Value::number(-2.5)),
                Some(Value::integer(2)),
                Some(Value::number(0.25))
            )
        );
    });
}
