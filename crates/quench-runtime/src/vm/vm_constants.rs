/// The codes of the dictionary triggers `ShapeFacts` keeps in its bits, past the zero for none.
pub(super) const DICTIONARY_TRIGGER_DELETION_PATTERN: u16 = 2;
pub(super) const DICTIONARY_TRIGGER_PROTOTYPE_USE: u16 = 3;
pub(super) const DICTIONARY_TRIGGER_MODULE_NAMESPACE: u16 = 4;
/// The closure and descriptor shape caches of a realm: one slot per way.
pub(super) const CLOSURE_SHAPE_SLOTS: usize = 2;
pub(super) const DESCRIPTOR_SHAPE_SLOTS: usize = 2;
/// The rows of the register-width report: the most dispatching functions it names.
#[cfg(feature = "profile-aggregate")]
pub(super) const REPORTED_DISPATCH_ROWS: usize = 15;
/// The argument positions the natives read by meaning (`args.get(position)`), shared by the
/// natives that take the same argument at the same position.
pub(super) const ARGUMENTS_LIST_ARGUMENT: usize = 2;
pub(super) const RECEIVER_ARGUMENT: usize = 2;
pub(super) const SET_RECEIVER_ARGUMENT: usize = 3;
pub(super) const SUPER_STRICT_ARGUMENT: usize = 4;
pub(super) const VALUE_ARGUMENT: usize = 2;
pub(super) const NEW_TARGET_ARGUMENT: usize = 2;
pub(super) const END_ARGUMENT: usize = 2;
pub(super) const MAP_THIS_ARGUMENT: usize = 2;
pub(super) const THIS_ARG_ARGUMENT: usize = 2;
pub(super) const ITEMS_START_ARGUMENT: usize = 2;
pub(super) const SPLICE_WINDOW_ARGUMENTS: usize = 2;
pub(super) const UNREGISTER_TOKEN_ARGUMENT: usize = 2;
pub(super) const BYTE_LENGTH_ARGUMENT: usize = 2;
pub(super) const LOCALE_COMPARE_OPTIONS_ARGUMENT: usize = 2;
