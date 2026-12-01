use super::*;

/// The store of a dense capture when its site is held at the frame's own depth, else the jump to `slow`; a held store joins at `join`.
pub(super) fn dense_capture_store(
    builder: &mut FunctionBuilder<'_>,
    site: &CaptureSite,
    at: (u16, u16),
    value: ir::Value,
    (slow, join): (ir::Block, ir::Block),
) {
    match site.dense {
        Dense::Held(values, len, stores) if at.0 == 0 => {
            let mut stage = Emit {
                builder: &mut *builder,
                property_values: None,
                gate: None,
                payload: None,
            };
            quench_runtime::staged::environment::dense_immediate_capture_store(
                &mut stage,
                (values, len, stores),
                at.1,
                value,
                slow,
            )
            .expect("the emit stage continues past its guards");
            emit(builder).goto(join, &[]);
        }
        _ => {
            emit(builder).goto(slow, &[]);
        }
    }
}
