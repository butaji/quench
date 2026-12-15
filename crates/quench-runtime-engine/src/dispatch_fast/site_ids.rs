//! Field and call site identifiers: the own-site table a record names its form by.

use super::*;

/// The opcode of the catalog's field leaf read (`Traits::FIELD_LEAF`), whose generated row
/// (`generated_row`) an own-field read's record runs once its hint is bound (`own_formed_handler`).
pub(super) const FIELD_LEAF_READ: u16 = {
    let mut index = 0;
    loop {
        match Op::from_index(index) {
            Some(op)
                if op
                    .traits()
                    .has(quench_runtime::bytecode::Traits::FIELD_LEAF) =>
            {
                break index as u16;
            }
            Some(_) => index += 1,
            None => panic!("the catalog names a field leaf read"),
        }
    }
};

/// The site facts of a keyed access of a typed array's element, one per native kind
/// (`typed_elements::native_kind_at`; `requicken_typed`): the row proves the array's view for
/// the kind its site fixes (`LaneFrame::kept_view`) and reads or stores the element inline with
/// no dispatch on the kind; a miss takes the host path (the general step, `row_index_write`),
/// which records the kind again.
pub(super) const TYPED_KIND_SITES: [u8; quench_runtime::staged::typed_elements::NATIVE_KINDS] = {
    const FORMS: [usize; quench_runtime::staged::typed_elements::NATIVE_KINDS] =
        [26, 27, 28, 29, 51, 52, 53, 54, 55];
    let mut sites = [0; quench_runtime::staged::typed_elements::NATIVE_KINDS];
    let mut index = 0;
    while index < FORMS.len() {
        sites[index] = own_site(false, OWN_FORMS.len() + FORMS[index]);
        index += 1;
    }
    sites
};

pub(super) const FIELD_STORE: u16 = field_store_opcode(StoreReceiver::Register, false);

pub(super) const FIELD_STORE_STRICT: u16 = field_store_opcode(StoreReceiver::Register, true);

pub(super) const THIS_FIELD_STORE: u16 = field_store_opcode(StoreReceiver::This, false);

pub(super) const THIS_FIELD_STORE_STRICT: u16 = field_store_opcode(StoreReceiver::This, true);

/// The storage forms a store's own-field instance fixes, as `own_site` form indexes that `own_site_form`
/// decodes: the flat run (`0`), packed inline values (`INLINE_FORM`) and values behind extras
/// (`STORE_EXTRAS`). The first two's sites (41 to 44) are below
/// the returning sites and clash with no `FLAG_*` value, and no other site fact uses these indexes.
pub(super) const STORE_FLAT: usize = OWN_FORMS.len() + 11;

pub(super) const STORE_INLINE: usize = OWN_FORMS.len() + 12;

/// The store instance of values behind extras (`EXTRAS_FORM`), as a Lua object with a metatable
/// keeps them: sites 45 and 46, a free form index next to the other store forms.
pub(super) const STORE_EXTRAS: usize = OWN_FORMS.len() + 13;

/// The store instance of packed inline values extras displaced (`EXTRAS_FORM | INLINE_FORM`), as a
/// Lua object literal keeps them once it takes a metatable: sites 57 and 58, a free form index.
pub(super) const STORE_EXTRAS_INLINE: usize = OWN_FORMS.len() + 19;

/// The storage forms an own-field read's hint fixes, by index: the generated row's site fact
/// (`own_site`) names one, so the row folds the layout it reads (`concrete_hinted_own_field_hit`).
/// `HINTED_FORM` reads the hint layout's own bits.
pub(super) const OWN_FORMS: [u32; 9] = {
    use quench_runtime::staged::TAGGED_SLOTS;
    use quench_runtime::value_vec::{EXTRAS_FORM, INLINE_FORM, NARROW_FORM};
    [
        HINTED_FORM,
        0,
        EXTRAS_FORM,
        INLINE_FORM,
        EXTRAS_FORM | INLINE_FORM,
        NARROW_FORM,
        TAGGED_SLOTS,
        EXTRAS_FORM | TAGGED_SLOTS,
        EXTRAS_FORM | INLINE_FORM | TAGGED_SLOTS,
    ]
};

/// The site facts of a generated read through a prototype hint (`IcOp::Held`), of `this` and of
/// a register: past every own-field site.
pub(crate) const HELD_SITE_THIS: u8 = own_site(true, OWN_FORMS.len());

pub(crate) const HELD_SITE_REGISTER: u8 = own_site(false, OWN_FORMS.len());

/// The site facts of the held read of a receiver other than a direct object (an array, function
/// or ordinary builtin, as `a.push` or `f.call`), which a held site's miss takes: its object part
/// is resolved out of line (`RecordPlan::other`).
/// One instantiation for both bases: the base is a runtime test (`runtime_base`), as these rows are cold.
pub(crate) const HELD_OTHER_THIS: u8 = own_site(false, OWN_FORMS.len() + 1);

pub(crate) const HELD_OTHER_REGISTER: u8 = HELD_OTHER_THIS;

/// The site fact of a string register's read through a `String.prototype` hint
/// (`IcOp::HeldString`), as `s.charCodeAt`.
pub(crate) const STRING_SITE: u8 = own_site(false, OWN_FORMS.len() + 2);

/// The site fact of a held read at a site whose receivers live outside the object records, as
/// `a.push` or `f.call` (`FieldSiteTier::Holder` of a cell): the held-other read from the first,
/// whose miss takes the site's holder entry (`row_get_field_holder_cell_refresh`).
pub(crate) const HELD_CELL_REGISTER: u8 = own_site(false, OWN_FORMS.len() + 3);

/// The site facts of a read through the record's inherited hint, a method beyond the immediate
/// prototype (`FieldSiteTier::Inherited`): of a direct object, then of any receiver's object
/// part, each of `this` and of a register.
pub(crate) const INHERITED_THIS: u8 = own_site(true, OWN_FORMS.len() + 4);

pub(crate) const INHERITED_REGISTER: u8 = own_site(false, OWN_FORMS.len() + 4);

pub(crate) const INHERITED_OTHER_THIS: u8 = own_site(false, OWN_FORMS.len() + 5);

pub(crate) const INHERITED_OTHER_REGISTER: u8 = INHERITED_OTHER_THIS;

/// The site fact of an own read of a receiver outside the object records, as a function's static
/// field (`Strength.REQUIRED`): the record's hint is the receiver's layout id and slot
/// (`Vm::cell_own_hint`), guarded by one compare of the function's record (`IcOp::GuardLayout`);
/// one instantiation per base: the register one (`A.x`) is the common read, and a fixed base
/// saves the base test (5 Ir per read).
pub(crate) const CELL_OWN_THIS: u8 = own_site(true, OWN_FORMS.len() + 6);

pub(crate) const CELL_OWN_REGISTER: u8 = own_site(false, OWN_FORMS.len() + 6);

/// The cell-own sites whose hint layout keeps its slots in an arena run of tagged words: the row
/// reads the slot untested, as an own-field site of that form does (`OWN_FORMS`), so the read
/// is the slot load past the layout guard.
pub(crate) const CELL_RUN_THIS: u8 = own_site(true, OWN_FORMS.len() + 7);

pub(crate) const CELL_RUN_REGISTER: u8 = own_site(false, OWN_FORMS.len() + 7);

/// The cell-own sites of a run with an extras block where slots hold tagged words: the slot load past the layout guard.
pub(crate) const CELL_EXTRAS_THIS: u8 = own_site(true, OWN_FORMS.len() + 33);

pub(crate) const CELL_EXTRAS_REGISTER: u8 = own_site(false, OWN_FORMS.len() + 33);

/// The site fact of a `GetField` of a local slot's row (`local_field_handler`): an own-field read of a
/// plain local, whose hint the record binds like an own read's. Own-form index 30, a
/// free one below the returning sites.
pub(crate) const LOCAL_FIELD_SITE: u8 = own_site(false, OWN_FORMS.len() + 30);

/// The site fact of a register read of one object's own constant (`IcOp::OwnConstant`): the
/// record's hint names an own-constant hint (`OWN_CONSTANT_HINT`, `Vm::own_constant_operands`).
pub(crate) const OWN_CONSTANT_REGISTER: u8 = own_site(false, OWN_FORMS.len() + 8);

/// The site facts of a register's `length`: an array's (`IcOp::ArrayLength`) and a string's
/// (`IcOp::StringLength`); a miss takes `row_length_other`.
pub(crate) const ARRAY_LENGTH_SITE: u8 = own_site(false, OWN_FORMS.len() + 9);

pub(crate) const STRING_LENGTH_SITE: u8 = own_site(false, OWN_FORMS.len() + 10);

/// The site facts of a read the VM's geometry or length answers from the receiver's word, which no
/// record addresses (`FieldPlan::Length`, `FieldPlan::Geometry`): a register's `length` of an
/// arguments object, a user function or a typed view (`TYPED_LENGTH_SITE`, a miss to the array row),
/// and any geometry name of a typed view, DataView, Map or Set (`GEOMETRY_SITE`, a miss to the
/// general read).
pub(crate) const TYPED_LENGTH_SITE: u8 = own_site(false, OWN_FORMS.len() + 20);

pub(crate) const GEOMETRY_SITE: u8 = own_site(false, OWN_FORMS.len() + 21);

/// The site fact of a number receiver's read through a `Number.prototype` hint (`IcOp::HeldNumber`),
/// as `n.toFixed`: own-form index 14.
pub(crate) const NUMBER_SITE: u8 = own_site(false, OWN_FORMS.len() + 14);

/// The site facts of a read that met a getter whose hint returns an own field of the receiver
/// (`IcOp::GetterOwn`, baked by `bake_hint_answer`), of `this` and of a register; a miss takes the
/// getter's refresh, which makes the hint (`row_get_field_getter_refresh`).
pub(crate) const GETTER_THIS: u8 = own_site(true, OWN_FORMS.len() + 15);

pub(crate) const GETTER_REGISTER: u8 = own_site(false, OWN_FORMS.len() + 15);

/// The site fact of a nested read `a.b.c` of two own entries (`get_field_nested_miss`'s steps):
/// the record's hint is the first step's entry, the site's second entry the second; the row runs
/// them as a chain of two own hops (`RecordPlan::nested`), and its miss takes the hand read that
/// refreshes the hint.
pub(crate) const NESTED_SITE: u8 = own_site(false, OWN_FORMS.len() + 16);

/// The formed nested sites: `NESTED_SITE`'s row with each hop's storage form fixed, the first hop's
/// (the record's hint) and the second's (the intermediate object's), each a flat run or packed inline
/// values (`nested_hop_class`). Indexes 43 to 46 are below the returning sites (from 59) and no other
/// site fact uses them.
pub(super) const NESTED_PAIR_BASE: usize = OWN_FORMS.len() + 34;

pub(crate) const NESTED_FLAT_FLAT: u8 = own_site(false, NESTED_PAIR_BASE);

pub(crate) const NESTED_FLAT_INLINE: u8 = own_site(false, NESTED_PAIR_BASE + 1);

pub(crate) const NESTED_INLINE_FLAT: u8 = own_site(false, NESTED_PAIR_BASE + 2);

pub(crate) const NESTED_INLINE_INLINE: u8 = own_site(false, NESTED_PAIR_BASE + 3);

/// The site facts of the general read (`FieldPlan::Host`): the record names no plan the row
/// runs, so its hit is the VM's cached read of the atom through the site's cache
/// (`general_field_read`, the value `lane_get_field` made), of `this` and of a register. Its miss
/// is `general_step_in_lane`, the general read's activation path.
pub(crate) const GENERAL_THIS: u8 = own_site(true, OWN_FORMS.len() + 18);

pub(crate) const GENERAL_REGISTER: u8 = own_site(false, OWN_FORMS.len() + 18);

/// The site fact of a named store that may add its property (`StorePlan::Add`, `RecordPlan::own_add`):
/// its row runs the VM's adds, and a refused add takes the general cached write.
pub(crate) const ADD_SITE: u8 = own_site(false, OWN_FORMS.len() + 17);

/// The site fact of a named store whose own hint is a narrow run (`StorePlan::Hinted`, `narrow`):
/// the row stores the value's narrow form in place (`hinted_narrow_field_store_hit`); a refusal
/// takes the VM's own-field store, and a store whose object is no longer narrow moves back.
pub(crate) const NARROW_SITE: u8 = own_site(false, OWN_FORMS.len() + 22);

/// The site fact of a named store on a runtime whose arena keeps slot representations
/// (`Heap::tracks_slot_representations`): the row stores through the record's hint in place of
/// the untracked own store (`StorePlan::Hinted`, `hinted_primary_field_store_hit::<true>`).
pub(crate) const TRACKED_SITE: u8 = own_site(false, OWN_FORMS.len() + 23);

/// The site fact of a named store into the own fields of an array (`StorePlan::Cell`), as a Lua
/// table with named keys keeps them: the layout guard, the array's barrier and the slot store in
/// the row. A store instance (`store_formed_site`): a refusal retires it to the plain row.
pub(crate) const CELL_STORE_SITE: u8 = own_site(false, OWN_FORMS.len() + 26);

/// The site fact of a named store past one shape (`StorePlan::Polymorphic`): the record's hint,
/// the site's polymorphic entries, then the proved add, all inside the row; a refusal takes
/// `GENERAL_SITE`'s activation path.
pub(crate) const POLY_SITE: u8 = own_site(false, OWN_FORMS.len() + 24);

/// The site fact of a named store the general cached write completes (`StorePlan::Host`): the VM's
/// cached store or add inside the row, a private name's or a refusal's activation path after it
/// (`row_set_field_miss_path`).
pub(crate) const GENERAL_SITE: u8 = own_site(false, OWN_FORMS.len() + 25);

/// The site facts of a field read whose value is the callee of a Math call the record after it
/// makes (`native_calls::install_math_field_call`): one argument, a register second argument,
/// and a constant second argument. The row runs the call past its read (`math_row_resume`), the
/// function's identity read by the VM (`PropertyFrame::math_call`).
pub(crate) const MATH_CALL_SITE: u8 = own_site(false, OWN_FORMS.len() + 44);

pub(crate) const MATH_CALL2_SITE: u8 = own_site(false, OWN_FORMS.len() + 45);

pub(crate) const MATH_CALL2_CONST_SITE: u8 = own_site(false, OWN_FORMS.len() + 46);

/// The site fact of a nested read that stores its value to `this` (`this.a = this.b.c`), the
/// read's flag `SET_THIS_REGISTER` its row's store (`PropertyFrame::sink_store`).
pub(crate) const SINK_SITE: u8 = own_site(false, OWN_FORMS.len() + 47);

/// The site facts of the generated entry reads (`FieldPlan::Hinted`, `FieldPlan::Entry`): each
/// one hit shape of the VM's entry lookups, which the row calls by the kind it names
/// (`LaneFrame::field_entry`).
/// Of `this` and of a register alike (`runtime_base`).
/// The polymorphic read: the record's own hint, then the site's inline entries (`row_polymorphic_miss` past them).
pub(crate) const POLYMORPHIC_SITE: u8 = own_site(false, OWN_FORMS.len() + 38);

/// The site's hashed entries past the inline ones (`Vm::polymorphic_field_hit`), the polymorphic read's miss.
pub(crate) const HASHED_SITE: u8 = own_site(false, OWN_FORMS.len() + 39);

/// The site's primary holder entry, of a direct object or of any receiver in a heap cell (`Vm::primary_holder_field_hit`,
/// `Vm::cell_holder_field_hit`), which holds no hint.
pub(crate) const HOLDER_SITE: u8 = own_site(false, OWN_FORMS.len() + 40);

/// The site's inherited entry walked past the immediate prototype (`Vm::inherited_field_entry_hit`), whose answer
/// becomes the record's inherited hint.
pub(crate) const INHERITED_WALK_SITE: u8 = own_site(false, OWN_FORMS.len() + 41);

/// The site facts of a private name's read of `this` and of a register (`FieldPlan::Private`):
/// the record's private field at its own address (`LaneFrame::private_value`). A method, accessor
/// or missing field takes `get_private_field_miss`, the general read.
pub(crate) const PRIVATE_FIELD_THIS: u8 = own_site(true, OWN_FORMS.len() + 48);

pub(crate) const PRIVATE_FIELD_REGISTER: u8 = own_site(false, OWN_FORMS.len() + 48);

/// The site facts of a read the VM's cache answers, of `this` and of a register (`FieldPlan::Host`):
/// the cached read of the site's atom (`LaneFrame::cached_read`). A miss takes `lane_get_field`,
/// the general read, which runs the getter and the data lookups.
pub(crate) const CACHED_FIELD_THIS: u8 = own_site(true, OWN_FORMS.len() + 42);

pub(crate) const CACHED_FIELD_REGISTER: u8 = own_site(false, OWN_FORMS.len() + 42);

/// The site facts of a returning own-field read (`RETURNING_FIELD_OWN`'s row, k 50 up: the topmost site facts): the record's own
/// hint, for `this` and a register, at each leaf form the record returns from (`LeafForm`). The
/// row completes the return with its leaf form's completion, so the leaf forms are const site
/// facts of one family: `returning_site(this, leaf)`.
pub(super) const RETURNING_FORM: usize = OWN_FORMS.len() + 50;

pub(super) const RETURNING_BASE: u8 = own_site(false, RETURNING_FORM);
