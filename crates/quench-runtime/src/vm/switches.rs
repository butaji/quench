//! The boolean `QUENCH_*` A/B and diagnostic switches, each read from the environment once and
//! named here, so a run's configuration is one list. A switch is on when its variable is set to
//! anything but `0`; every one defaults to off. (`trace` owns the named diagnostic channels and
//! development experiments, `QUENCH_TRACE` and `QUENCH_DEV`.)

/// Whether the environment variable `name` switches something on: set, and not `0`.
fn named(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| value != "0")
}

/// Declares `fn $name() -> bool`, the switch on the environment variable `$var`, read on first
/// use and cached for the process: the one definition of the read every cached switch shares.
macro_rules! cached_switch {
    ($(#[$meta:meta])* $vis:vis fn $name:ident = $var:literal;) => {
        $(#[$meta])*
        $vis fn $name() -> bool {
            static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            *ON.get_or_init(|| named($var))
        }
    };
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// A test's override of `float_slots`, for the thread that sets it.
    static FLOAT_SLOTS_FOR_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `QUENCH_FLOAT_SLOTS`: a slot whose owner's type is Number holds its Number as the raw IEEE
/// double (`value_vec::encode_slot`), so native code reads and writes it with one load or store
/// and no tag test. Slot types are kept only where native code runs (`ValueArena::track`).
/// Read per slot decode (`value_vec::read_type`), so the initialized value is one inlined load.
#[inline(always)]
pub fn float_slots() -> bool {
    #[cfg(any(test, feature = "test-support"))]
    if FLOAT_SLOTS_FOR_TEST.get() {
        return true;
    }
    // One byte loaded and compared once on the default path, not a `OnceLock`'s state and value:
    // every field read decodes through here (`value_vec::read_type`). Off, the default of every
    // mode, is one compare; on and unread take the cold reader, which reads the environment once.
    if FLOAT_SLOTS.load(std::sync::atomic::Ordering::Relaxed) == SWITCH_OFF {
        return false;
    }
    float_slots_on_or_unread()
}

/// `float_slots` past the off state: on, or the environment read for the first time.
#[cold]
#[inline(never)]
fn float_slots_on_or_unread() -> bool {
    match FLOAT_SLOTS.load(std::sync::atomic::Ordering::Relaxed) {
        SWITCH_UNREAD => read_float_slots(),
        state => state == SWITCH_ON,
    }
}

/// `float_slots`'s state: `SWITCH_UNREAD` until the environment is read, then off or on.
static FLOAT_SLOTS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(SWITCH_UNREAD);
const SWITCH_UNREAD: u8 = 0;
const SWITCH_OFF: u8 = 1;
const SWITCH_ON: u8 = 2;

/// `QUENCH_FLOAT_SLOTS` where it is set; otherwise off in every mode. A slot's form is not the mode's: a
/// raw-double slot makes every read of every slot of its shape decode the owner's type
/// (`value_vec::read_type`), which an interpreter row and a body's guarded read pay where no double is
/// ever stored (richards' default run read its int and object slots through the decode, 5.7M Ir of
/// 21.9M a run, against tagged slots' plain load under `--no-jit`). One representation for every tier.
fn read_float_slots() -> bool {
    let on = named("QUENCH_FLOAT_SLOTS");
    FLOAT_SLOTS.store(
        if on { SWITCH_ON } else { SWITCH_OFF },
        std::sync::atomic::Ordering::Relaxed,
    );
    on
}

/// Runs `body` with `float_slots` on for this thread.
#[cfg(any(test, feature = "test-support"))]
pub fn with_float_slots<R>(body: impl FnOnce() -> R) -> R {
    FLOAT_SLOTS_FOR_TEST.set(true);
    let result = body();
    FLOAT_SLOTS_FOR_TEST.set(false);
    result
}

cached_switch! {
    /// `QUENCH_PROFILE_RETAIN_BYTECODE`: a function-level profile keeps every replayable function's
    /// instruction records after compilation, where they would otherwise be released.
    #[cfg(feature = "profile-aggregate")]
    pub(crate) fn profile_retain_bytecode = "QUENCH_PROFILE_RETAIN_BYTECODE";
}

cached_switch! {
    /// `QUENCH_KEEP_SYMBOLS`: an AOT image keeps its symbol table, unstripped by the strict link and by
    /// the staged image's offline symbol removal, so a profiler or debugger names the runtime's functions.
    pub fn keep_symbols = "QUENCH_KEEP_SYMBOLS";
}

cached_switch! {
    /// `QUENCH_REFUSALS`: the specializer's refusal counts print at exit (`compiled::admission::refusals`).
    pub fn refusals = "QUENCH_REFUSALS";
}

/// `QUENCH_AUDIT_WARN`: a native image whose audit finds compilation or interpretation support
/// retained is published with a warning instead of refused (`native_link::link::audit`).
pub(crate) fn audit_warn() -> bool {
    named("QUENCH_AUDIT_WARN")
}

/// `QUENCH_MEMORY_PAGE_SIZE`: the page size a memory snapshot reports its slabs in, where set
/// to a power of two.
#[cfg(feature = "profile-memory")]
pub(crate) fn memory_page_size() -> Option<usize> {
    std::env::var("QUENCH_MEMORY_PAGE_SIZE")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|page_size| page_size.is_power_of_two())
}
