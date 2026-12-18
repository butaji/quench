//! Execute linked ELF64 bytes directly in-process via `memfd_create` + `execveat(AT_EMPTY_PATH)`.

use std::ffi::CString;
use std::ptr;

const MEMFD_NAME: &[u8] = b"quench\0";

unsafe extern "C" {
    static environ: *const *const libc::c_char;
}

/// Replaces the current process with the static ELF image stored in an anonymous memfd.
pub fn exec_elf_bytes(elf: &[u8], script_path: &str, tail_args: &[String]) -> Result<std::convert::Infallible, String> {
    let fd = write_memfd(elf)?;
    let mut c_args = Vec::with_capacity(1 + tail_args.len());
    c_args.push(CString::new(script_path).map_err(|e| e.to_string())?);
    for arg in tail_args {
        c_args.push(CString::new(arg.as_str()).map_err(|e| e.to_string())?);
    }
    let mut argv: Vec<*const libc::c_char> = c_args.iter().map(|s| s.as_ptr()).collect();
    argv.push(ptr::null());
    let empty = c"".as_ptr();
    // SAFETY: `fd` holds a complete static ELF executable; `argv` and `environ` are null-terminated.
    let rc = unsafe {
        libc::syscall(
            libc::SYS_execveat,
            fd,
            empty,
            argv.as_ptr(),
            environ,
            libc::AT_EMPTY_PATH,
        )
    };
    let err = std::io::Error::last_os_error();
    unsafe { libc::close(fd) };
    Err(format!("execveat failed (rc={rc}): {err}"))
}

fn write_memfd(bytes: &[u8]) -> Result<libc::c_int, String> {
    // SAFETY: NUL-terminated static name with MFD_CLOEXEC.
    let fd = unsafe { libc::memfd_create(MEMFD_NAME.as_ptr().cast(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(format!("memfd_create failed: {}", std::io::Error::last_os_error()));
    }
    let mut written = 0;
    while written < bytes.len() {
        let rest = &bytes[written..];
        let n = unsafe { libc::write(fd, rest.as_ptr().cast(), rest.len()) };
        if n <= 0 {
            let err = std::io::Error::last_os_error();
            unsafe { libc::close(fd) };
            return Err(format!("memfd write failed: {err}"));
        }
        written += n as usize;
    }
    Ok(fd)
}
