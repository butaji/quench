//! dispatch_fast: the storage forms an own-field read or store of a site fixes (`OWN_FORMS`): which form a site
//! names, the form of a layout, and the decode and row each form takes.
use super::*;

/// Whether own-field or held site `site` reads `this`.
pub(crate) const fn own_site_this(site: u8) -> bool {
    site.wrapping_sub(1) & 1 == 1
}

/// The storage form own-field site `site` fixes (`OWN_FORMS`); `HINTED_FORM` for none.
pub(crate) const fn own_site_form(site: u8) -> u32 {
    let index = (site.wrapping_sub(1) / SITES_PER_FORM) as usize;
    if index < OWN_FORMS.len() {
        OWN_FORMS[index]
    } else if index == OWN_FORMS.len() + TAGGED_SLOTS_OFFSET {
        quench_runtime::staged::TAGGED_SLOTS
    } else if index == OWN_FORMS.len() + UNFORMED_OFFSET {
        0
    } else if index == OWN_FORMS.len() + EXTRAS_OFFSET {
        quench_runtime::value_vec::EXTRAS_FORM
    } else if index == OWN_FORMS.len() + EXTRAS_TAGGED_OFFSET {
        quench_runtime::value_vec::EXTRAS_FORM | quench_runtime::staged::TAGGED_SLOTS
    } else if index == STORE_FLAT {
        0
    } else if index == STORE_INLINE {
        quench_runtime::value_vec::INLINE_FORM
    } else if index == STORE_EXTRAS {
        quench_runtime::value_vec::EXTRAS_FORM
    } else if index == STORE_EXTRAS_INLINE {
        quench_runtime::value_vec::EXTRAS_FORM | quench_runtime::value_vec::INLINE_FORM
    } else {
        HINTED_FORM
    }
}

/// The `OWN_FORMS` index of the storage form layout id `hint` names (`0`, the hinted form, for none).
/// A narrow run's hint names neither inline values nor extras, so those tests fold away.
pub(crate) fn own_form_index(hint: Option<LayoutId>) -> usize {
    use quench_runtime::value_vec::{EXTRAS_FORM, INLINE_FORM, NARROW_FORM};
    // The hint is a layout id; its form bits are its entry's (`layouts::auxiliary`).
    match hint.map(quench_runtime::tier_surface::layouts::auxiliary) {
        None => 0,
        Some(hint) if hint & NARROW_FORM != 0 => NARROW_FORM_INDEX,
        Some(hint) => match hint & (INLINE_FORM | EXTRAS_FORM) {
            0 => PLAIN_TAGGED_FORM_INDEX,
            EXTRAS_FORM => EXTRAS_TAGGED_FORM_INDEX,
            INLINE_FORM => INLINE_FORM_INDEX,
            _ => HINTED_TAGGED_FORM_INDEX,
        },
    }
}

/// The generated own-field read (`generated_row` at an `own_site`) for the base `THIS` names and the
/// storage form the layout id `hint`'s form bits name (`own_form_index`): an arena run, extras or packed
/// inline values, whose layout it then reads untested; `None` for the form of no particular hint.
pub(crate) fn own_formed_handler<const THIS: bool>(hint: Option<LayoutId>) -> LaneRow {
    macro_rules! row {
        ($site:expr) => {
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, $site, false)
        };
    }
    own_sites!(row)[own_form_index(hint) * usize::from(SITES_PER_FORM) + usize::from(!THIS)]
}
