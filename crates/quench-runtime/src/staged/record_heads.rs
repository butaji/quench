// The heads of the native records that generated code reads by field offset. ONE source: the runtime
// embeds each head as the first field of its record (`head`, with `Deref`/`DerefMut` forwarding so
// existing field accesses keep compiling), and the stencil crate mounts this file (`stencils/layout.rs`)
// and takes the `offset_of!` values as the `NATIVE_*_LAYOUT` constants of `staged/layout_offsets.rs`.
// Only word-sized fields, `#[repr(C)]` (packed where the record is), so the offsets are the same in both
// builds. Nothing here names a runtime item: the file must compile in the stencil crate.
#![allow(dead_code)]

use core::cell::Cell;
use core::sync::atomic::AtomicBool;

/// The words of an ordinary object's record (`heap::cell::Object`): its payload word and its layout id.
#[repr(C, packed(4))]
pub struct ObjectHead<L = u32> {
    /// One word: with `ObjectExtras`, `EXTRAS_TAG` and a pointer to them; without extras, the inline values as
    /// narrow values, or the storage position (`ValueVec`'s start), or an array's element backing.
    pub(crate) payload: u64,
    /// The object's layout (`heap::layouts`): the interned pair of its header words.
    pub(crate) layout: L,
}

/// The head of a Wasm GC object's record: the address of its payload bytes (`heap::cell::WasmGcFields`),
/// their length in bytes, and the type index the object was built from. Compiled code reads a field's
/// slot as `payload + offset`, bounded by `length`, so a field access takes no callout, box or barrier.
/// The record writes this head whenever it stores the payload; the payload stays owned by the record.
#[repr(C)]
pub struct WasmGcHead {
    /// The first byte of the payload, or 0 where the payload is not allocated.
    pub payload: u64,
    /// The payload's length in bytes.
    pub length: u64,
    /// The index of the object's type in its module's types.
    pub ty: u32,
}

/// What native code reads of a typed array's view record (`heap::typed_view::NativeView`): the first
/// element's address, the publication stamp, the element count, the kind, and the three flags.
#[repr(C)]
#[derive(Debug)]
pub struct NativeViewHead {
    /// The first element's address.
    pub(crate) data: usize,
    /// The buffer's relocation count when `data` and `length` were published.
    pub(crate) stamp: u64,
    /// The element count, below 2^31.
    pub(crate) length: u32,
    /// The `TypedArrayKind` discriminant, or the no-kind marker.
    pub(crate) kind: u8,
    /// Set while the view cannot be addressed in place.
    pub(crate) detached: u8,
    /// Set when the buffer's bytes belong to this view's buffer alone.
    pub(crate) unshared: u8,
    /// The table entry that holds this record's address, null while it has none.
    pub(crate) home: *mut usize,
}

/// The code of a user function in `KindWords::code`: the one `u16` no `Native` code takes (natives
/// number from zero, below the count of natives).
pub const USER_FUNCTION_CODE: u16 = u16::MAX;

/// A function's kind as its record keeps it: plain words, so every bit pattern is valid. `code` is a
/// native's code, or `USER_FUNCTION_CODE` for a user function, whose program is `a` and whose function
/// index is `b`. For a native the same two words encode its optional creation
/// name (atom in `a`, presence in `b`). A restore validates both projections.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KindWords {
    pub code: u16,
    /// The function's creation realm: zero for the VM's main realm, else its index in the heap's
    /// function realms (`FunctionRealms`). It fills the half word that keeps `a` aligned.
    pub realm: u16,
    pub a: u32,
    pub b: u32,
}

/// A function record (`heap::cell::FunctionRecord`, which names this with the runtime's own `Object`,
/// `KindWords` and `Value`). Its layout is the declaration's (`repr(C)`), so generated code reads the
/// object at `offset_of!(FunctionRecord, object)` and the record is `size_of` it. The stencils instantiate
/// the parameters with words of the same size and alignment (`layout_offsets::NATIVE_FUNCTION_LAYOUT`).
#[derive(Clone, Debug)]
#[repr(C)]
pub struct FunctionRecord<O, K, V> {
    /// The function's own ordinary object (its properties); first, so its words are at offset 0.
    pub object: O,
    /// Beside the object, whose 12 bytes it fills to the words after: after them, its 12
    /// bytes and two of padding made the record 48 bytes (jsdom-d3: 114K records at its peak).
    /// The runtime reads it as a `FunctionKind` through `FunctionRecord::kind`, never by field.
    pub kind: K,
    /// The closure environment.
    pub env: V,
}

/// A Map or a Set: its ordinary object, its tag (`MAP_TAG` or `SET_TAG`) and its entries, the runs the collection arenas
/// hold as the record names them (`E`, `quench_facts::collection::ArenaEntries`). The runtime instantiates it with its
/// object type, and the stencils and the image's layouts with the head itself, which has the same size and offsets.
#[derive(Debug)]
#[repr(C)]
pub struct CollectionHead<O, E> {
    pub object: O,
    pub tag: u8,
    /// Zeroed padding up to the entries' alignment, so an image never carries uninitialised bytes.
    pub pad: [u8; 3],
    pub entries: E,
}

/// The private countdown of one region activation. A successful poll
/// charges one edge. The first overdraw leaves the row immediately.
#[repr(transparent)]
#[derive(Clone, Copy, Default)]
pub struct BackedgeBudget(i32);

impl BackedgeBudget {
    pub const fn new(limit: i32) -> Self {
        assert!(limit >= 0);
        Self(limit)
    }

    #[inline(always)]
    pub fn spend(&mut self) -> Option<()> {
        self.0 = self.0.wrapping_sub(1);
        (self.0 >= 0).then_some(())
    }

    /// The final debit that requests a leave counts as an attempt too.
    pub fn debits_since(self, initial: Self) -> u32 {
        initial.0.abs_diff(self.0)
    }
}

#[cfg(test)]
#[test]
fn edge_budget_belongs_to_one_activation() {
    let initial = BackedgeBudget::new(2);
    let mut outer = initial;
    assert_eq!(outer.spend(), Some(()));
    let mut nested = initial;
    assert_eq!(nested.spend(), Some(()));
    assert_eq!(nested.spend(), Some(()));
    assert_eq!(nested.spend(), None);
    assert_eq!(nested.debits_since(initial), 3);
    assert_eq!(outer.debits_since(initial), 1);
    assert_eq!(outer.spend(), Some(()));
    assert_eq!(outer.debits_since(initial), 2);
}

/// The ABI prefix of a compiled function's call context (`vm::crate::vm::engine_types::CallContext`): every field up
/// to and including `adapter_payload`, in order, which generated code loads by offset. The runtime embeds
/// it as the first field `head` of `CallContext`, with `Deref`/`DerefMut`. Its non-word fields are
/// parameters: `E` the environment value (`Value`), `C` the compiled artifact, `T` the table words' record,
/// `D` the reference call-site diagnostics, `P` the program id and `R` the raised completion (`Option<Raised>`).
/// The runtime instantiates them with its own types; `layout_offsets` instantiates them with words of the same
/// size and alignment, and `base_rows` checks each of those sizes against the runtime type.
#[repr(C)]
pub struct CallContextHead<E, C, T, D, P, R> {
    /// The lowest stack address compiled code may use before a call traps as exhausted.
    pub stack_limit: usize,
    /// The attention flag the code polls (`ExecutionInterrupt::attention_flag`).
    pub interrupt: core::ptr::NonNull<AtomicBool>,
    pub table: *const usize,
    pub vm: *mut (),
    pub env: E,
    /// The entry trampoline's stack pointer after it saved the caller's registers; a guard fault resumes there.
    pub entry_stack: usize,
    /// The guarded memory reservation compiled code may fault in.
    pub guard_start: usize,
    pub guard_end: usize,
    /// Per environment slot (the instance's global area), the address of the native slot of the
    /// global bound there, read and written raw; null for any other binding. Heap cells never
    /// move, so the addresses outlive callouts.
    pub globals: *const *mut u64,
    /// Per environment slot, the words that publish the table bound there (`TableWords`): the
    /// table's rows are read in place, its growth rewrites the words.
    pub table_words: *const *const T,
    /// `import_callout` for the VM's host type.
    pub callout: usize,
    /// VM helper for indirect calls, including table checks and invocation.
    pub call_reference: usize,
    /// The artifact containing the currently executing call site. The active
    /// entry (or its caller) keeps this artifact strongly owned for the callout.
    pub compiled: *const C,
    /// The program of the code running (the VM's; compiled code never reads it).
    pub program: P,
    /// Fills the four bytes between the program id and the next pointer.
    pub backedges: BackedgeBudget,
    /// Number of Wasm-to-host callouts made by this native invocation.
    pub import_callouts: *mut u64,
    /// Number of direct known calls that had to use the VM fallback.
    pub known_callouts: *mut u64,
    /// Number of Wasm indirect-reference callouts made by this native invocation.
    pub reference_callouts: *mut u64,
    /// The bound linear memory whose base and size this call uses.
    pub memory: E,
    /// Its exact current byte length, refreshed when a callout may grow it.
    pub memory_length: u64,
    /// What a callout that returned the raised status raised.
    pub raised: R,
    /// Diagnostic-only ABI fields are appended so existing repr(C) offsets
    /// used by generated code stay fixed.
    pub call_reference_diagnostic: usize,
    pub reference_call_sites: *const D,
    pub reference_call_site_count: usize,
    /// The VM's poll page (`ExecutionInterrupt::poll_page`), whose fault ends the call as
    /// terminated; empty when compiled code checks the flag instead.
    pub poll_start: usize,
    pub poll_end: usize,
    /// Diagnostic-only count of direct Emscripten same-memory copies.
    pub emscripten_memcpy_fast_path_hits: *mut u64,
    /// Per-import attribution, present only during opt-in diagnostic runs.
    pub import_callout_counts: *const Cell<u64>,
    pub import_callout_count: usize,
    /// A stack-owned adapter payload for JS and OSR entries that use this
    /// module's common native-entry trampoline without Wasm callouts.
    pub adapter_payload: *mut (),
}
