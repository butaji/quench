//! The generated getter read past its hint, and the answer it writes.

use super::*;

/// The getter read of `row_get_field_getter_refresh` at `ip`: its answer written to `i.a`, the record after it
/// continuing. `None` after the record requickens to the getter-miss form, which `get_field_getter_miss` takes.
fn getter_refresh_resumed(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction) -> Option<Resumed> {
    let base = unsafe { field_base_in_lane(cx, r, quench_runtime::bytecode::FieldBase(i.b)) };
    let accessor = AccessorCall::of(cx);
    let held = base.and_then(|base| {
        let (site, getter) = unsafe { accessor.site_getter(i, base) }?;
        let mut answer = LaneGetterAnswer { cx, memo: GetterMemo::Off };
        let value = step_getter_answer_of(&mut read_stage(cx), &mut answer, getter, base)?;
        accessor.hold_field_hint(ip, i, site, getter, base);
        Some(value)
    });
    let Some(value) = held else {
        requicken(cx, ip, protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::ELEMENT | protocol_misses::element::GET_FIELD_GETTER as u16 }>(), crate::dispatch_fast::rewrite::Why::WIDEN);
        return None;
    };
    r.set(Register::from_raw(i.a), value);
    Some(Resumed::At(r, following(ip), Carried::script(cx)))
}

miss_projection! { @script
    /// The generated getter read (`GETTER_THIS`, `GETTER_REGISTER`) past its hint: the read the
    /// getter's answer makes (`step_getter_answer_of`), whose getter's own field becomes the
    /// hint (`AccessorCall::hold_field_hint`). A getter the answer declines takes `get_field_getter_miss`.
    #[inline(never)]
    pub(crate) fn row_get_field_getter_refresh<>(cx, r, ip, i, view) chain [
        let Some(resumed) = getter_refresh_resumed(cx, r, ip, i), else sibling!(get_field_getter_miss);
        resume resumed
    ]
}
