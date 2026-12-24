//! Notes no uses: on this system an image keeps the order in which its objects were made.
type Handler = extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void);
pub const NOTES: usize = 0;
pub const LITERALS: usize = 0;
pub const CALLS: usize = 0;
pub fn note_at(_: usize, _: Vec<usize>) {}
pub fn watch(_: [(usize, usize); 2], _: (usize, usize), _: Handler) {}
