//! The inputs a planned call takes from its layout: the helper row's address, the proven argument
//! words, the method read of its receiver and the image's record names (`plan_call`). Planning only.

use super::*;
use quench_runtime::vm::pinned::Pinned;
use crate::compiled::Refusal;
use quench_rows::guard::{Assumes, Shape};

/// The helper address a call's row runs: the ending's call helper for a plain call, the form's own otherwise.
pub(super) fn call_helper_address(
    layout: &Layout,
    shape: CallShape,
    helpers: LaneHelpers,
) -> Result<call_plan::HelperPlace, Refusal> {
    let helper = if shape.form == CallForm::Plain {
        layout.ending.call_helper()
    } else {
        shape.form.helper()
    };
    let address = call_plan::helper_address(helpers, helper).ok_or(Refusal::NoHelper)?;
    Ok(address)
}

/// The argument words a call's callee proves, when the call has a callee to prove them for.
pub(super) fn proven_call_args(layout: &Layout, shape: CallShape, pc: u32) -> u64 {
    if layout.inlined(pc) || layout.callees(shape.call_pc).is_empty() {
        0
    } else {
        layout.proven_args.at(shape.call_pc as usize)
    }
}

/// The method read of a call's receiver and the chain of reads behind it. The chain's holders are
/// subscribed to, so a change of their values retires the body.
pub(super) fn method_reads(
    layout: &Layout,
    shape: CallShape,
) -> Result<
    (
        Option<(&'static Stencil, [u64; HOLES])>,
        Vec<call_plan::ChainRead>,
    ),
    Refusal,
> {
    let read = shape
        .method
        .map(|method| super::plan::method_read(shape.this, method.cache_site, method.scratch))
        .transpose()?;
    let chain = shape.method.map_or_else(
        || Ok(Vec::new()),
        |method| {
            super::plan::chain_reads(
                layout,
                shape.this,
                method.cache_site,
                method.scratch,
                Assumes::NONE.check::<Shape>(),
            )
        },
    )?;
    layout
        .holders
        .borrow_mut()
        .extend(chain.iter().map(|read| read.holder));
    Ok((read, chain))
}

/// An image's direct rows name the site's record (`name_records`).
pub(super) fn name_image_records(
    layout: &Layout,
    shape: CallShape,
    helpers: LaneHelpers,
    parts: &mut [CallPart],
    record: &[Pinned<quench_facts::call_record::CallRecord>],
) {
    if helpers != LaneHelpers::Ahead {
        return;
    }
    if let Some(callee) = layout.callees(shape.call_pc).first() {
        name_records(
            parts,
            record,
            crate::aot_image::Symbol::CallRecord {
                function: layout.id,
                pc: shape.call_pc,
                callee: callee.function,
            },
        );
    }
}
