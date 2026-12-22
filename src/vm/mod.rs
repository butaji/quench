//! The virtual machine: the heap, the threaded interpreter and the builtins, behind the API the
//! QuenchCode and Lua front ends code against.

pub mod code;
pub mod depend;
pub mod prim;
pub mod fun;
pub mod host;
#[cfg(feature = "prof")]
pub mod prof;
pub mod site;

/// The line prefix of the counting build's report (`prof::report`), which `qx prof` reads.
pub const PROF_TAG: &str = "QL-PROF";

mod api;
mod blocks;
mod arith;
mod copy;
mod error;
mod frame;
mod gc;
mod meta;
#[allow(
    non_snake_case,
    unused_variables,
    unused_unsafe,
    dead_code,
    clippy::all
)]
pub(crate) mod ops;

mod roots;
mod run;
mod stack;
pub mod abi;
#[cfg(feature = "clif")]
pub mod clif;

use crate::hash::FastMap;

use crate::heap::Heap;
use std::alloc::{Layout, alloc_zeroed};
use crate::heap::func::UpVal;
use crate::heap::str::Str;
use crate::heap::table::Table;
use crate::value::Value;
use frame::Ci;

pub use api::str_bytes_of_unchecked;
pub(crate) use api::str_bytes_of as str_bytes_of_trusted;
pub use arith::{Arith, N};
pub use roots::Roots;
pub(crate) use arith::Order;
pub use arith::{float_to_int, to_int_unchecked};
pub(crate) use arith::to_int;
pub use error::type_name;

/// A native call's stack window. `base` and `n` are private because a fabricated window could
/// make a native read or write outside the VM stack. Native callbacks receive a valid window only
/// while the VM is invoking them; callbacks that keep or reuse it must uphold that lifetime.
#[derive(Clone, Copy, Debug)]
pub struct Args {
    pub(crate) base: usize,
    pub(crate) n: usize,
}

impl Args {
    /// The first stack slot of this native call's arguments.
    #[inline]
    pub fn base(self) -> usize {
        self.base
    }

    /// The number of arguments in this native call.
    #[inline]
    pub fn len(self) -> usize {
        self.n
    }

    /// Whether this native call has no arguments.
    #[inline]
    pub fn is_empty(self) -> bool {
        self.n == 0
    }
}

/// A builtin callback: `Ok` is the number of results written by the callback, or `Err` is its
/// error Value. Registration and raw callback invocation require an unsafe contract: callbacks
/// must use the active VM's argument window, return only live Values owned by that VM, and obey
/// its rooting rules.
pub type NativeFn = fn(&mut Vm, Args) -> Result<usize, Value>;

macro_rules! names {
    ($($id:ident = $s:literal),* $(,)?) => {
        /// Names the VM holds for good: the metamethod events and metafields it looks up by, and
        /// QuenchCode's kinds of values (`(kind v)` answers one, never interning it again).
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u8)]
        pub enum Name { $($id),* }
        impl Name {
            /// Every name, in declaration order: `ALL[n as usize] == n`.
            pub(crate) const ALL: &'static [Name] = &[$(Name::$id),*];
        }
        const NAME_TEXT: &[&str] = &[$($s),*];
    };
}

names! {
    Index = "__index", NewIndex = "__newindex", Call = "__call", Eq = "__eq", Lt = "__lt", Le = "__le",
    Add = "__add", Sub = "__sub", Mul = "__mul", Div = "__div", Mod = "__mod", Pow = "__pow",
    IDiv = "__idiv", BAnd = "__band", BOr = "__bor", BXor = "__bxor", Shl = "__shl", Shr = "__shr",
    Unm = "__unm", BNot = "__bnot", Concat = "__concat", Len = "__len", ToString = "__tostring",
    TypeName = "__name", Metatable = "__metatable",
    KindInt = "int", KindFloat = "float", KindString = "string", KindTable = "table",
    KindFunction = "function", KindNil = "nil", KindBoolean = "boolean", KindOther = "other",
}

/// Slots of the VM stack (Lua's LUAI_MAXSTACK). The stack is reserved once and never moves; the
/// pages are committed as they are touched.
pub const STACK_SLOTS: usize = 1_000_000;
/// Call frames (Lua and boundary) the VM holds.
/// The frame reservation: every frame there can be. A Lua frame's base is above its caller's, inside
/// the stack; the frames Rust pushes are bounded by the nesting limit; and the base level.
pub const FRAMES: usize = STACK_SLOTS + MAX_NESTED as usize + 2;
/// Nested Rust-level calls (natives calling back into Lua, metamethods) allowed (LUAI_MAXCCALLS).
pub const MAX_NESTED: u32 = 500;
/// Output buffered before it is written.
const OUT_BUFFER: usize = 1 << 13;

pub struct Vm {
    /// The running frame.
    pub(crate) ci: *mut Ci,
    /// The end of the last variable-count results (`Call` with c = 0, `VarArg` with c = 0).
    pub(crate) mtop: *mut Value,
    /// The first slot a nested call from Rust may use.
    pub(crate) free: *mut Value,
    pub(crate) heap: Heap,
    pub(crate) stack: *mut Value,
    pub(crate) stack_end: *mut Value,
    /// Above this no slot has been written since the last collection.
    pub(crate) hwm: *mut Value,
    pub(crate) cis: *mut Ci,
    pub(crate) globals: *mut Table,
    pub(crate) string_meta: *mut Table,
    pub(crate) func_meta: *mut Table,
    pub(crate) num_meta: *mut Table,
    /// Open upvalues, by ascending stack slot.
    pub(crate) open: Vec<*mut UpVal>,
    /// The slot of the last open upvalue (null: none): a return closes upvalues when at or above.
    pub(crate) open_top: *const Value,
    /// Values pinned for the VM's lifetime (`root_forever`): roots of the collector.
    pinned: Vec<Value>,
    /// Scoped roots (`with_roots`, `rooted`): `scoped[..depth]` are the open scopes, innermost last.
    scoped: Vec<Vec<Value>>,
    depth: usize,
    /// The error being raised.
    pub(crate) err: Value,
    /// The native stack's floor for composed calls (`stack::floor`), set by the outermost call.
    pub(crate) floor: usize,
    /// The native stack segments past the thread's stack, the ones in use first (`stack::Segment`).
    pub(crate) segments: Vec<stack::Segment>,
    pub(crate) segment: usize,
    pub(crate) nested: u32,
    /// Frame pushes so far (one per call: `enter_frame`, `enter_rust_frame`).
    pub(crate) calls: u64,
    names: Vec<*mut Str>,
    /// One function value per native (`Vm::native`): a native's identity is its Rust function.
    pub(crate) natives: crate::hash::FastMap<usize, Value>,
    /// The kernel: one function value per row of `qc/kernel.qc`, by row (`GetKernel`). Rooted through `natives`.
    pub(crate) kernel: Vec<Value>,
    pub(crate) out: Vec<u8>,
    /// The Block store the front ends parse into; QuenchCode reads it as `TAG_BLOCK` values.
    pub blocks: crate::block::Blocks,
    /// `block_strs[s]`: symbol `s` of `blocks` as a heap string, interned once (`adopt_syms`).
    pub(crate) block_strs: Vec<Value>,
    pub(crate) host: host::Host,
    /// A copy (`Vm::duplicate`): its reservations are kept for the next copy when it is dropped.
    pub(crate) copied: bool,
    /// Direct-mapped (shape pointer, key pointer, slot) cache for dynamic string-key table reads.
    pub(crate) str_cache: [(usize, usize, u32); 512],
}

/// `n` slots of `T`, zeroed: zeroed memory is a valid `Value` (0.0) and `Ci` (all null/zero).
fn reserve<T>(n: usize) -> *mut T {
    let lay = Layout::array::<T>(n).expect("reservation");
    // SAFETY: a nonzero size.
    let p = unsafe { alloc_zeroed(lay) }.cast::<T>();
    assert!(!p.is_null(), "out of memory");
    p
}

thread_local! {
    /// The reservations of the last copy this thread dropped (`Vm::duplicate`), zeroed up to the
    /// stack's high-water mark: the next copy takes them rather than zeroing new ones.
    static SPARE: std::cell::Cell<Option<(*mut Value, *mut Ci)>> = const { std::cell::Cell::new(None) };
}

impl Vm {
    pub fn new() -> Vm {
        let mut vm = Vm::bare();
        crate::lib::open_all(&mut vm);
        vm
    }
    /// A VM without the libraries: what compiles the library itself.
    pub fn bare() -> Vm {
        Vm::bare_in(reserve::<Value>(STACK_SLOTS), reserve::<Ci>(FRAMES))
    }
    /// A VM without the libraries, on the stack and frame reservations `stack` and `cis`.
    fn bare_in(stack: *mut Value, cis: *mut Ci) -> Vm {
        let mut heap = Heap::new();
        let names = NAME_TEXT.iter().map(|n| heap.fixed_str(n.as_bytes())).collect();
        let globals = heap.table(0, 0);
        // SAFETY: both reservations have these lengths.
        let stack_end = unsafe { stack.add(STACK_SLOTS) };
        let vm = Vm {
            ci: cis,
            mtop: stack,
            free: stack,
            heap,
            stack,
            stack_end,
            hwm: stack,
            cis,
            globals,
            string_meta: std::ptr::null_mut(),
            func_meta: std::ptr::null_mut(),
            num_meta: std::ptr::null_mut(),
            open: Vec::new(),
            open_top: std::ptr::null(),
            pinned: Vec::new(),
            scoped: Vec::new(),
            depth: 0,
            err: Value::NIL,
            floor: 0,
            segments: Vec::new(),
            segment: 0,
            nested: 0,
            calls: 0,
            names,
            natives: FastMap::default(),
            kernel: Vec::new(),
            out: Vec::with_capacity(OUT_BUFFER),
            blocks: crate::block::Blocks::default(),
            block_strs: Vec::new(),
            host: host::Host::new(),
            copied: false,
            str_cache: [(0, 0, 0); 512],
        };
        Ci::base_level(cis, stack);
        let mut vm = vm;
        vm.adopt_syms();
        vm.kernel = crate::qc::kernel_gen::ROWS.iter().map(|&(_, f)| vm.native(f)).collect();
        vm
    }
    /// The function value of kernel row `i`.
    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn kernel_value(&mut self, i: usize) -> Value {
        self.kernel[i]
    }
    /// The VM's work so far, a deterministic count: one per call (frame push) and one per heap
    /// allocation. Its difference across a run is that run's cost, the same on every machine.
    pub fn work(&self) -> u64 {
        self.calls + self.heap.allocs
    }
    #[inline(always)]
    pub(crate) fn name(&self, n: Name) -> *mut Str {
        self.names[n as usize]
    }
    /// The name `n` as a string value.
    pub fn name_value(&self, n: Name) -> Value {
        Value::ptr(crate::value::TAG_STR, self.name(n))
    }
    /// The permanent name table's first slot (a VM's names live for its life).
    #[inline(always)]
    pub(crate) fn names_ptr(&self) -> *const *mut Str {
        self.names.as_ptr()
    }
    /// The stack index of slot `p`.
    #[inline]
    pub(crate) fn index_of(&self, p: *const Value) -> usize {
        // SAFETY: `p` is a slot of the stack.
        unsafe { p.offset_from(self.stack) as usize }
    }
    #[inline]
    pub(crate) fn slot(&self, i: usize) -> *mut Value {
        // SAFETY: callers name slots inside the reservation.
        unsafe { self.stack.add(i) }
    }
    #[inline]
    pub(crate) fn note_written(&mut self, end: *mut Value) {
        self.hwm = self.hwm.max(end);
    }
    /// Writes buffered output.
    pub fn flush(&mut self) {
        use std::io::Write;
        let mut o = std::io::stdout().lock();
        // Output errors (a closed pipe) end the output, as in C stdio.
        let _ = o.write_all(&self.out).and_then(|_| o.flush());
        self.out.clear();
    }
    pub(crate) fn write_out(&mut self, b: &[u8]) {
        self.out.extend_from_slice(b);
        if self.out.len() >= OUT_BUFFER {
            self.flush();
        }
    }
}

impl Default for Vm {
    fn default() -> Vm {
        Vm::new()
    }
}

impl Drop for Vm {
    fn drop(&mut self) {
        self.flush();
        let spare = SPARE.try_with(|s| s.get().is_none()).unwrap_or(false);
        if self.copied && spare {
            // SAFETY: the stack's slots below the high-water mark are the only ones written.
            unsafe { std::ptr::write_bytes(self.stack, 0, self.index_of(self.hwm)) };
            let _ = SPARE.try_with(|s| s.set(Some((self.stack, self.cis))));
            return;
        }
        // SAFETY: the reservations were made by `reserve` with these sizes.
        unsafe {
            std::alloc::dealloc(self.stack.cast(), Layout::array::<Value>(STACK_SLOTS).unwrap());
            std::alloc::dealloc(self.cis.cast(), Layout::array::<Ci>(FRAMES).unwrap());
        }
    }
}
