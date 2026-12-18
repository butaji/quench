//! The unwinder's view of loaded objects. `dl_iterate_phdr` and `_dl_find_object` answer for the
//! loader's objects and forward everything else to the C library. The executable's own unwinder
//! (libgcc) reaches these through `--wrap`, so C++ exceptions propagate through addon frames.
//! The loader's scope shims use the same cores, so the answers never diverge.

use super::{c_library::c_library_symbol, Object};
use libc::{c_int, c_void, dl_phdr_info};
use std::ptr::null_mut;

/// The callback `dl_iterate_phdr` runs for each object.
pub(super) type PhdrCallback = unsafe extern "C" fn(*mut dl_phdr_info, usize, *mut c_void) -> c_int;
/// The C library's `dl_iterate_phdr`.
pub(super) type IteratePhdr = unsafe extern "C" fn(Option<PhdrCallback>, *mut c_void) -> c_int;
/// The C library's `_dl_find_object`.
pub(super) type FindObject = unsafe extern "C" fn(*mut c_void, *mut DlFindObject) -> c_int;

/// libgcc's `__register_frame`: registers the `.eh_frame` that `begin` starts.
pub(super) type RegisterFrame = unsafe extern "C" fn(*const c_void);

/// DWARF pointer encodings of `.eh_frame_hdr`'s `eh_frame_ptr` field.
const DW_EH_PE_UDATA4: u8 = 0x03;
const DW_EH_PE_SDATA4: u8 = 0x0b;
const DW_EH_PE_PCREL_SDATA4: u8 = 0x1b;
/// The `.eh_frame_hdr` format version this decoder accepts.
const EH_FRAME_HDR_VERSION: u8 = 1;

/// glibc 2.35's `struct dl_find_object`: the object's mapping and its `.eh_frame_hdr`.
#[repr(C)]
pub(super) struct DlFindObject {
    flags: u64,
    map_start: *mut c_void,
    map_end: *mut c_void,
    link_map: *mut c_void,
    eh_frame: *mut c_void,
    reserved: [u64; 7],
}

extern "C" {
    fn __real_dl_iterate_phdr(callback: Option<PhdrCallback>, data: *mut c_void) -> c_int;
    fn __real__dl_find_object(pc: *mut c_void, result: *mut DlFindObject) -> c_int;
}

/// `dl_iterate_phdr` as the executable's unwinder calls it (linked with `--wrap`).
///
/// # Safety
/// `callback` and `data` must be as `dl_iterate_phdr` requires.
#[no_mangle]
pub unsafe extern "C" fn __wrap_dl_iterate_phdr(
    callback: Option<PhdrCallback>,
    data: *mut c_void,
) -> c_int {
    // SAFETY: the arguments are the caller's, per this function's contract.
    unsafe { iterate_phdr(Some(__real_dl_iterate_phdr as IteratePhdr), callback, data) }
}

/// `_dl_find_object` as the executable's unwinder calls it (linked with `--wrap`).
///
/// # Safety
/// `result` must be a writable `dl_find_object` record.
#[no_mangle]
pub unsafe extern "C" fn __wrap__dl_find_object(pc: *mut c_void, result: *mut DlFindObject) -> c_int {
    // SAFETY: the arguments are the caller's, per this function's contract.
    unsafe { find_object(Some(__real__dl_find_object as FindObject), pc, result) }
}

/// The `dl_phdr_info` describing `object`, with `adds` objects loaded so far.
fn phdr_info(object: &Object, adds: u64) -> dl_phdr_info {
    dl_phdr_info {
        dlpi_addr: object.mapping.bias as u64,
        dlpi_name: object.path.as_ptr(),
        dlpi_phdr: object.phdrs.as_ptr(),
        dlpi_phnum: object.phdrs.len() as u16,
        dlpi_adds: adds,
        dlpi_subs: 0,
        dlpi_tls_modid: object.tls.map_or(0, |image| image.module as usize),
        dlpi_tls_data: null_mut(),
    }
}

/// Runs `real` (the C library's iterator), then `callback` for each loader object, stopping at
/// the first nonzero result.
///
/// # Safety
/// `callback` and `data` must be as `dl_iterate_phdr` requires; `real` must be that function.
pub(super) unsafe fn iterate_phdr(
    real: Option<IteratePhdr>,
    callback: Option<PhdrCallback>,
    data: *mut c_void,
) -> c_int {
    if let Some(real) = real {
        // SAFETY: the C library's iterator receives the caller's callback and data unchanged.
        let result = unsafe { real(callback, data) };
        if result != 0 {
            return result;
        }
    }
    let Some(callback) = callback else {
        return 0;
    };
    let objects = super::scope_snapshot();
    let adds = objects.len() as u64;
    for object in &objects {
        let mut info = phdr_info(object, adds);
        // SAFETY: the info record and its size are valid for this call.
        let result = unsafe {
            callback(&mut info, std::mem::size_of::<dl_phdr_info>(), data)
        };
        if result != 0 {
            return result;
        }
    }
    0
}

/// The address of the object's `.eh_frame_hdr` (its `PT_GNU_EH_FRAME` segment), or `None` when it
/// has none. `_dl_find_object` reports this header as `dlfo_eh_frame`, and libgcc reads its
/// search table from there; the `.eh_frame` it indexes is not reported directly.
fn eh_frame_hdr_address(object: &Object) -> Option<usize> {
    let header = object.phdrs.iter().find(|ph| ph.p_type == libc::PT_GNU_EH_FRAME)?;
    Some(object.mapping.bias + header.p_vaddr as usize)
}

/// The address of the `.eh_frame` section, decoded from `.eh_frame_hdr`, or `None` when the
/// object has no such header or its encoding is one this loader does not decode.
fn eh_frame_address(object: &Object) -> Option<usize> {
    let base = eh_frame_hdr_address(object)?;
    // SAFETY: the PT_GNU_EH_FRAME segment is mapped; its first byte is the header version.
    let version: u8 = unsafe { super::dynamic::read_record(base) };
    if version != EH_FRAME_HDR_VERSION {
        return None;
    }
    // SAFETY: the encoding byte follows the version within the mapped header.
    let encoding: u8 = unsafe { super::dynamic::read_record(base + 1) };
    let field = base + 4;
    // SAFETY: the eh_frame_ptr field follows the four header bytes within the mapped header.
    let value: i32 = unsafe { super::dynamic::read_record(field) };
    match encoding {
        DW_EH_PE_PCREL_SDATA4 => Some(field.wrapping_add_signed(value as isize)),
        DW_EH_PE_SDATA4 => Some(object.mapping.bias.wrapping_add_signed(value as isize)),
        DW_EH_PE_UDATA4 => Some(object.mapping.bias + value as u32 as usize),
        _ => None,
    }
}

/// Registers the object's `.eh_frame` with the process's unwinder through `__register_frame`,
/// when the process exposes it. A dynamic executable's libgcc_s does, and searches registered
/// frames before it asks the C library for the loaded objects, which it cannot see. A static
/// executable has no such export: its unwinder asks `_dl_find_object`, which the wraps answer.
pub(super) fn register_frames(object: &Object) {
    let Some(eh_frame) = eh_frame_address(object) else {
        return;
    };
    let Some(address) = c_library_symbol(c"__register_frame") else {
        return;
    };
    // SAFETY: libgcc's `__register_frame` takes the start of a zero-terminated `.eh_frame`, and
    // the loader never unmaps objects, so the registered frames stay valid for the process.
    unsafe {
        let register: RegisterFrame = std::mem::transmute::<*const (), RegisterFrame>(address);
        register(eh_frame as *const c_void);
    }
}

/// Writes the `dl_find_object` record for `object`.
///
/// # Safety
/// `result` must be writable.
unsafe fn fill_find_object(object: &Object, result: *mut DlFindObject) {
    let (start, end) = object.mapping.range();
    let eh_frame = eh_frame_hdr_address(object).map_or(null_mut(), |address| address as *mut c_void);
    let record = DlFindObject {
        flags: 0,
        map_start: start as *mut c_void,
        map_end: end as *mut c_void,
        link_map: null_mut(),
        eh_frame,
        reserved: [0; 7],
    };
    // SAFETY: the caller's record is writable, per this function's contract.
    unsafe { result.write(record) };
}

/// `_dl_find_object(pc, result)`: the loader's object containing `pc`, else the C library's answer.
///
/// # Safety
/// `result` must be a writable `dl_find_object` record; `real`, when present, must be the C
/// library's `_dl_find_object`.
pub(super) unsafe fn find_object(
    real: Option<FindObject>,
    pc: *mut c_void,
    result: *mut DlFindObject,
) -> c_int {
    if let Some(object) = super::object_containing(pc as usize) {
        // SAFETY: `result` is the caller's record, per this function's contract.
        unsafe { fill_find_object(&object, result) };
        return 0;
    }
    match real {
        // SAFETY: the C library's function takes the same arguments with the same contract.
        Some(real) => unsafe { real(pc, result) },
        None => -1,
    }
}
