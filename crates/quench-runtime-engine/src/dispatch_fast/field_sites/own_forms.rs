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
    } else {
        HINTED_FORM
    }
}

/// Whether the word own-field site `site` reads is a slot word to decode (`decode_staged_word`):
/// every form but a fixed tagged one and packed or narrow values, which hold no raw double.
pub(crate) const fn own_site_decodes(site: u8) -> bool {
    // A formed nested read's hops are flat runs of tagged words or packed values (`nested_hop_class`).
    if nested_site(site) && site != NESTED_SITE {
        return false;
    }
    if reads_no_slot_word(site) {
        return false;
    }
    let form = own_site_form(site);
    form == HINTED_FORM
        || (form & quench_runtime::staged::TAGGED_SLOTS == 0
            && form != quench_runtime::value_vec::INLINE_FORM
            && form != quench_runtime::value_vec::NARROW_FORM)
}

/// Whether own-field site `site` reads a word that holds no slot to decode: a held, string, number,
/// inherited, constant, length, host, private or cached read.
const fn reads_no_slot_word(site: u8) -> bool {
    held_site(site)
        || site == STRING_SITE
        || site == NUMBER_SITE
        || inherited_site(site)
        || own_constant_site(site)
        || length_site(site)
        || host_read_site(site)
        || private_field_site(site)
        || cached_field_site(site)
}

/// The value of slot word `word` an own-field read at a decoding site took: a fixed untagged form holds raw
/// doubles (`own_formed_handler`), decoded untested; an unfixed form tests (`decode_staged_word`).
#[inline(always)]
pub(crate) fn own_site_decode(site: u8, word: u64) -> Value {
    if own_site_form(site) == HINTED_FORM {
        quench_runtime::value_vec::decode_staged_word(word)
    } else {
        quench_runtime::value_vec::decode_float_word(word)
    }
}

/// The `OWN_FORMS` index of the storage form layout id `hint` names (`0`, the hinted form, for none).
/// A narrow run's hint names neither inline values nor extras, so those tests fold away; packed and
/// narrow slots never hold a raw double, and the other forms skip the decode where float slots are off.
pub(crate) fn own_form_index(hint: Option<u32>) -> usize {
    use quench_runtime::value_vec::{EXTRAS_FORM, INLINE_FORM, NARROW_FORM};
    let tagged = !quench_runtime::vm::switches::float_slots();
    // The hint is a layout id; its form bits are its entry's (`layouts::auxiliary`).
    match hint.map(quench_runtime::tier_surface::layouts::auxiliary) {
        None => 0,
        Some(hint) if hint & NARROW_FORM != 0 => NARROW_FORM_INDEX,
        Some(hint) => match (hint & (INLINE_FORM | EXTRAS_FORM), tagged) {
            (0, true) => PLAIN_TAGGED_FORM_INDEX,
            (0, false) => PLAIN_UNTAGGED_FORM_INDEX,
            (EXTRAS_FORM, true) => EXTRAS_TAGGED_FORM_INDEX,
            (EXTRAS_FORM, false) => EXTRAS_UNTAGGED_FORM_INDEX,
            (INLINE_FORM, _) => INLINE_FORM_INDEX,
            (_, true) => HINTED_TAGGED_FORM_INDEX,
            (_, false) => HINTED_UNTAGGED_FORM_INDEX,
        },
    }
}

fn own_site_handlers() -> [*const (); OWN_FORMS.len() * (SITES_PER_FORM as usize)] {
    if cfg!(not(feature = "lane")) {
        return [std::ptr::null(); OWN_FORMS.len() * (SITES_PER_FORM as usize)];
    }
    macro_rules! row {
        ($site:expr) => {
            generated_row!(FIELD_LEAF_READ, ACC_NONE, $site) as *const ()
        };
    }
    own_sites!(row)
}

/// Whether `handler` is an own-field read row (either `this` or a register).
pub(crate) fn is_own_bound_handler(handler: *const ()) -> bool {
    own_site_handlers().contains(&handler)
}

/// Whether `handler` is a register-based own-field read row (`!THIS`).
pub(crate) fn is_register_own_handler(handler: *const ()) -> bool {
    own_site_handlers()[1..]
        .iter()
        .step_by(usize::from(SITES_PER_FORM))
        .any(|&candidate| candidate == handler)
}

/// The generated own-field read (`generated_row` at an `own_site`) for the base `THIS` names and the
/// storage form the layout id `hint`'s form bits name (`own_form_index`): an arena run, extras or packed
/// inline values, whose layout it then reads untested; `None` for the form of no particular hint.
pub(crate) fn own_formed_handler<const THIS: bool>(hint: Option<u32>) -> Handler {
    macro_rules! row {
        ($site:expr) => {
            generated_row!(FIELD_LEAF_READ, ACC_NONE, $site) as Handler
        };
    }
    own_sites!(row)[own_form_index(hint) * usize::from(SITES_PER_FORM) + usize::from(!THIS)]
}
