//! A field row carries its opcode and site in its image. Select it once from the observed
//! layout, then publish the encoded fact through the same edge as arithmetic quickening.
use super::*;
use quench_rows::Dep;

#[derive(Clone, Copy)]
pub(super) struct FieldForm(LaneRow);

impl FieldForm {
    pub(super) const fn new<const OP: u16, const SITE: u8>() -> Self {
        assert!(SITE != FLAG_UNREAD);
        Self(lane_row!(generated_row; OP, ACC_NONE, SITE))
    }

    pub(super) fn project(self, at: FieldSite, dependency: Dep) -> Option<LaneRow> {
        let Some(LeafRow::Generated { op, flag, .. }) = self.0.kind().leaf() else {
            unreachable!("a field form is a generated row")
        };
        quicken_site(at, self.0, op, flag, dependency)
    }
}

/// The read and write forms for each native typed-array kind.
macro_rules! typed_forms {
    ($($index:literal)*) => {
        [$( [
            FieldForm::new::<ELEMENT_READ, { TYPED_KIND_SITES[$index] }>(),
            FieldForm::new::<ELEMENT_WRITE, { TYPED_KIND_SITES[$index] }>(),
        ], )*]
    };
}

pub(super) const TYPED_FORMS: [[FieldForm; 2]; quench_runtime::staged::typed_elements::NATIVE_KINDS] =
    typed_forms!(0 1 2 3 4 5 6 7 8);

pub(super) const fn plain_field_row(op: u16) -> LaneRow {
    macro_rules! plain {
        ($($op:ident),*) => {
            match op {
                $($op => lane_row!(generated_row; $op, ACC_NONE, FLAG_UNREAD),)*
                _ => panic!("a field store opcode"),
            }
        };
    }
    store_opcodes!(plain)
}

/// The same opcode domain generates the initial and specialized rows.
macro_rules! store_opcodes {
    ($emit:ident) => {
        $emit!(FIELD_STORE, FIELD_STORE_STRICT, THIS_FIELD_STORE, THIS_FIELD_STORE_STRICT)
    };
}
use store_opcodes;

pub(super) const fn store_form(op: u16, form: usize) -> Option<FieldForm> {
    macro_rules! row {
        ($op:ident, $storage:ident) => {
            FieldForm::new::<$op, { own_site(this_store_op($op), $storage) }>()
        };
    }
    macro_rules! formed {
        ($($op:ident),*) => {
            match op {
                $($op => match form {
                    PLAIN_TAGGED_FORM_INDEX => Some(row!($op, STORE_FLAT)),
                    INLINE_FORM_INDEX => Some(row!($op, STORE_INLINE)),
                    EXTRAS_TAGGED_FORM_INDEX => Some(row!($op, STORE_EXTRAS)),
                    HINTED_TAGGED_FORM_INDEX => Some(row!($op, STORE_EXTRAS_INLINE)),
                    _ => None,
                },)*
                _ => None,
            }
        };
    }
    store_opcodes!(formed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(row: LaneRow, op: u16, flag: u8) {
        assert_eq!(row.kind().leaf(), Some(LeafRow::Generated { op, acc: ACC_NONE, flag }));
        assert_eq!(row.kind().quickened_leaf().is_some(), flag != FLAG_UNREAD);
    }

    #[test]
    fn field_forms_preserve_kind_and_access_direction() {
        for (index, [read, write]) in TYPED_FORMS.into_iter().enumerate() {
            let site = TYPED_KIND_SITES[index];
            assert_eq!(typed_site_kind(site), Some(index as u32));
            check(read.0, ELEMENT_READ, site);
            check(write.0, ELEMENT_WRITE, site);
        }
    }

    #[test]
    fn field_forms_preserve_receiver_strictness_and_layout() {
        for receiver in [StoreReceiver::This, StoreReceiver::Register] {
            for strict in [false, true] {
                let op = field_store_opcode(receiver, strict);
                check(plain_field_row(op), op, FLAG_UNREAD);
                assert!(store_form(op, NARROW_FORM_INDEX).is_none());
                for (form, storage) in [
                    (PLAIN_TAGGED_FORM_INDEX, STORE_FLAT),
                    (INLINE_FORM_INDEX, STORE_INLINE),
                    (EXTRAS_TAGGED_FORM_INDEX, STORE_EXTRAS),
                    (HINTED_TAGGED_FORM_INDEX, STORE_EXTRAS_INLINE),
                ] {
                    let site = own_site(matches!(receiver, StoreReceiver::This), storage);
                    check(store_form(op, form).expect("supported layout").0, op, site);
                }
            }
        }
        assert!(store_form(ELEMENT_READ, INLINE_FORM_INDEX).is_none());
    }
}
