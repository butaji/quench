//! Notes no uses: on this system an image keeps the order in which its objects were made.
type Handler = extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void);
pub const NOTES: usize = 0;
pub const LITERALS: usize = 0;
pub const CALLS: usize = 0;
pub fn note_at(_: usize, _: Vec<usize>) {}
pub const fn noting() -> bool { false }
pub fn watch(_: [(usize, usize); 2], _: (usize, usize), _: Handler) {}
pub fn by_system<T>(_: impl IntoIterator<Item = usize>, call: impl FnOnce() -> T) -> T { call() }
