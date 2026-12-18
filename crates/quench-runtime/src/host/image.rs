//! Stream the current ELF image while the loader owns its mappings. No address
//! list survives a walk, so an unloaded library cannot leave a stale range.
//! Only the two private syscall actions run under the loader lock.

mod relro;
mod touched;

pub use touched::map_touched_pages_only;

/// Whether the process has an open registration descriptor.
pub fn registration_active() -> bool {
    touched::registration().is_some()
}

/// The page granularity for this process's image.
pub fn page_size() -> usize {
    // SAFETY: sysconf reads a system constant.
    unsafe { libc::sysconf(libc::_SC_PAGESIZE) as usize }
}

/// During preinitialization the executable is still entering its first phase.
/// With ordinary fault-around, dropping its headers and startup instructions
/// just faults the same windows back in. Release only library text used during relocation.
pub fn release_loader_code() {
    walk(Release(LoaderText, 0));
}

/// Release clean code and constants without inspecting the page map.
pub fn release_clean() {
    walk(Release(AllImages, 0));
}

/// Only the executable has phase-ordered text. Constants and shared libraries
/// serve both realm creation and host initialization, so keep them resident
/// across these boundaries until the entry is ready.
pub fn release_bootstrap_text(marker: extern "C" fn() -> u32) {
    walk(Release(BootstrapText, marker as *const () as usize));
}

/// The first program can finish compiling before the realm is installed.
/// Keep the phase prefixes: realm setup and the host still use their text and constants.
/// Retire complete text pages between the markers and constant pages after the ranked prefix.
pub fn release_compiler_image(run_end: extern "C" fn() -> u32, compile_end: extern "C" fn() -> u32) {
    walk(CompilerImage {
        start: run_end as *const () as usize,
        end: compile_end as *const () as usize,
        constants: std::ptr::addr_of!(BOOTSTRAP_CONSTANTS_END) as usize,
    });
}

// The linker places this marker after the ranked small constants.
#[used]
#[unsafe(link_section = ".quench.bootstrap_constants_end")]
static BOOTSTRAP_CONSTANTS_END: u8 = 0;

/// Retain text through the last page preceding the phase boundary.
pub fn release_after(marker: extern "C" fn() -> u32) {
    walk(Release(AllImages, marker as *const () as usize));
}

/// Include clean runs from the executable's relocated data. Discovery may
/// allocate and read procfs, so it runs outside the loader callback.
pub fn release_all() {
    release_clean();
    release_unwritten_relro();
}

/// Discard clean file-backed pages in `PT_GNU_RELRO` that the dynamic loader left untouched.
pub fn release_unwritten_relro() {
    for &(start, end) in relro::unwritten_relro_pages() {
        discard(start, end);
    }
}

fn discard(start: usize, end: usize) {
    // SAFETY: only clean file-backed pages are passed here. A subsequent
    // access recovers identical bytes from the file.
    unsafe {
        libc::madvise(start as *mut libc::c_void, end - start, libc::MADV_DONTNEED);
    }
}

trait Action {
    const REGISTER: bool;
    type Scope: Mappings;
    fn apply(&self, start: usize, end: usize, page: usize);
    fn constants(&self, _image: Image, _header: &libc::Elf64_Phdr, _base: usize, _page: usize) {}
}

/// Select which owners a walk may visit. `MAIN_DATA` opts in main-image data;
/// most phase actions visit only text, while process-wide releases include constants.
trait Mappings {
    const MAIN: bool = true;
    const LIBRARIES: bool = true;
    const MAIN_DATA: bool = false;
}

struct LoaderText;
struct BootstrapText;
struct AllImages;

impl Mappings for LoaderText {
    const MAIN: bool = false;
}

impl Mappings for BootstrapText {
    const LIBRARIES: bool = false;
}

impl Mappings for AllImages {
    const MAIN_DATA: bool = true;
}

struct CompilerImage {
    start: usize,
    end: usize,
    constants: usize,
}

impl CompilerImage {
    fn text_pages(&self, start: usize, end: usize, page: usize) -> Option<(usize, usize)> {
        // An unordered or split image has no proven compiler interval.
        if self.start < start || self.end >= end {
            return None;
        }
        let first = self.start.next_multiple_of(page);
        let limit = self.end - self.end % page;
        (first < limit).then_some((first, limit))
    }
}

impl Action for CompilerImage {
    type Scope = BootstrapText;
    const REGISTER: bool = false;

    fn apply(&self, start: usize, end: usize, page: usize) {
        if let Some((first, limit)) = self.text_pages(start, end, page) {
            discard(first, limit);
        }
    }

    fn constants(&self, image: Image, header: &libc::Elf64_Phdr, base: usize, page: usize) {
        if image != Image::Main || header.p_type != libc::PT_LOAD
            || header.p_flags & (libc::PF_W | libc::PF_X) != 0
        {
            return;
        }
        let start = base + header.p_vaddr as usize;
        let end = start + header.p_memsz as usize;
        if let Some((first, limit)) = constant_pages(self.constants, start, end, page) {
            // SAFETY: only complete file-backed pages after the marker are discarded.
            discard(first, limit);
        }
    }
}

/// Keep the marker's page with the ranked constants and release only the later full-page suffix.
fn constant_pages(marker: usize, start: usize, end: usize, page: usize) -> Option<(usize, usize)> {
    if !(start..end).contains(&marker) {
        return None;
    }
    let first = (marker / page + 1) * page;
    let limit = end - end % page;
    (first < limit).then_some((first, limit))
}

struct Release<L>(L, usize);

impl<L: Mappings> Release<L> {
    fn first_page(&self, start: usize, end: usize, page: usize) -> usize {
        // Test membership before rounding. A boundary in the final page
        // leaves an empty suffix, never the entire text segment.
        if (start..end).contains(&self.1) { self.1.next_multiple_of(page) } else { start }
    }
}

impl<L: Mappings> Action for Release<L> {
    type Scope = L;
    const REGISTER: bool = false;

    fn apply(&self, start: usize, end: usize, page: usize) {
        let first = self.first_page(start, end, page);
        if first < end {
            discard(first, end);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Image {
    Main,
    Library,
}

struct Walk<A> {
    action: A,
    page: usize,
}

fn walk<A: Action>(action: A) {
    let mut state = Walk { action, page: page_size() };
    // SAFETY: the synchronous callback borrows state only during this call.
    unsafe {
        libc::dl_iterate_phdr(Some(visit::<A>), (&raw mut state).cast());
    }
}

unsafe extern "C" fn visit<A: Action>(
    info: *mut libc::dl_phdr_info,
    _size: libc::size_t,
    data: *mut libc::c_void,
) -> libc::c_int {
    // SAFETY: the loader supplies a valid object, and walk supplied this A.
    let (info, state) = unsafe { (&*info, &*data.cast::<Walk<A>>()) };
    // SAFETY: a non-null name is a loader-owned C string.
    let name = (!info.dlpi_name.is_null()).then(|| unsafe { *info.dlpi_name });
    let Some(image) = Walk::<A>::select_image(name) else { return 0 };
    if info.dlpi_phdr.is_null() {
        return 0;
    }
    // SAFETY: the loader owns this table until the callback returns.
    let headers = unsafe { std::slice::from_raw_parts(info.dlpi_phdr, info.dlpi_phnum.into()) };
    let mut table = None;
    for header in headers {
        if let Some((start, end)) = state.range(info.dlpi_addr as usize, image, header) {
            // Finish reading the table before dropping its own mapping.
            if (start..end).contains(&(headers.as_ptr() as usize)) {
                table = Some((start, end));
            } else {
                state.action.apply(start, end, state.page);
            }
        }
        state.action.constants(image, header, info.dlpi_addr as usize, state.page);
    }
    if let Some((start, end)) = table {
        state.action.apply(start, end, state.page);
    }
    0
}

impl<A: Action> Walk<A> {
    /// Classify once per object before borrowing any of its program headers.
    fn select_image(name: Option<libc::c_char>) -> Option<Image> {
        match name {
            Some(0) if A::Scope::MAIN => Some(Image::Main),
            Some(first) if A::Scope::LIBRARIES && first == b'/' as libc::c_char => Some(Image::Library),
            _ => None,
        }
    }

    fn range(&self, base: usize, image: Image, h: &libc::Elf64_Phdr) -> Option<(usize, usize)> {
        let relro = h.p_type == libc::PT_GNU_RELRO;
        let read_only = h.p_type == libc::PT_LOAD && h.p_flags & libc::PF_W == 0;
        let code = h.p_flags & libc::PF_X != 0;
        let selected = if A::REGISTER {
            read_only || relro
        } else {
            read_only && (code || (A::Scope::MAIN_DATA && image == Image::Main))
        };
        if !selected || h.p_memsz == 0 {
            return None;
        }
        let start = base + h.p_vaddr as usize;
        let end = start + h.p_memsz as usize;
        let start = start - start % self.page;
        // The loader protects only complete trailing pages of RELRO.
        let end = if relro { end - end % self.page } else { end.next_multiple_of(self.page) };
        (start < end).then_some((start, end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boundary_in_final_page_retains_the_entire_prefix() {
        assert_eq!(Release(AllImages, 0x3fff).first_page(0x1000, 0x4000, 4096), 0x4000);
        assert_eq!(Release(AllImages, 0x2000).first_page(0x1000, 0x4000, 4096), 0x2000);
        assert_eq!(Release(AllImages, 0x4000).first_page(0x1000, 0x4000, 4096), 0x1000);
    }

    #[test]
    fn preinit_skips_the_executable_until_the_full_release() {
        type Loader = Walk<Release<LoaderText>>;
        assert_eq!(Loader::select_image(Some(0)), None);
        assert_eq!(Loader::select_image(Some(b'/' as libc::c_char)), Some(Image::Library));
        assert_eq!(Loader::select_image(None), None);
        assert_eq!(Loader::select_image(Some(b'l' as libc::c_char)), None);
        assert_eq!(Walk::<Release<AllImages>>::select_image(Some(0)), Some(Image::Main));
    }

    #[test]
    fn compiler_pages_exclude_both_live_neighbors() {
        assert_eq!(Walk::<CompilerImage>::select_image(Some(b'/' as libc::c_char)), None);
        let range = |start, end| CompilerImage { start, end, constants: 0 }
            .text_pages(0x1000, 0x6000, 4096);
        assert_eq!(range(0x1001, 0x4fff), Some((0x2000, 0x4000)));
        assert_eq!(range(0x2000, 0x3000), Some((0x2000, 0x3000)));
        assert_eq!(range(0x2001, 0x3fff), None);
        assert_eq!(range(0x4000, 0x2000), None);
        assert_eq!(range(0, 0x4000), None);
        assert_eq!(range(0x2000, 0x6000), None);
    }

    #[test]
    fn constants_retire_only_full_pages_after_marker_in_own_segment() {
        assert_eq!(constant_pages(0x2fff, 0x2000, 0x6000, 4096), Some((0x3000, 0x6000)));
        assert_eq!(constant_pages(0x2fff, 0x2000, 0x5fff, 4096), Some((0x3000, 0x5000)));
        assert_eq!(constant_pages(0x2fff, 0x3000, 0x6000, 4096), None);
        assert_eq!(constant_pages(0x2fff, 0x2000, 0x3000, 4096), None);
        assert_eq!(constant_pages(0x2000, 0x2000, 0x6000, 4096), Some((0x3000, 0x6000)));
    }

    #[test]
    fn bootstrap_retires_only_main_text() {
        type Bootstrap = Walk<Release<BootstrapText>>;
        assert_eq!(Bootstrap::select_image(Some(0)), Some(Image::Main));
        assert_eq!(Bootstrap::select_image(Some(b'/' as libc::c_char)), None);
        let walk = Walk { action: Release(BootstrapText, 0), page: 4096 };
        // SAFETY: ELF program headers contain only integers.
        let mut h: libc::Elf64_Phdr = unsafe { std::mem::zeroed() };
        h.p_type = libc::PT_LOAD;
        h.p_memsz = 4096;
        h.p_flags = libc::PF_R;
        assert_eq!(walk.range(4096, Image::Main, &h), None);
        h.p_flags |= libc::PF_X;
        assert_eq!(walk.range(4096, Image::Main, &h), Some((4096, 8192)));
        h.p_flags |= libc::PF_W;
        assert_eq!(walk.range(4096, Image::Main, &h), None);
    }

    #[test]
    fn release_excludes_writable_loads_library_data_and_relro() {
        let walk = Walk { action: Release(AllImages, 0), page: 4096 };
        let loader = Walk { action: Release(LoaderText, 0), page: 4096 };
        // SAFETY: ELF program headers contain only integers.
        let mut h: libc::Elf64_Phdr = unsafe { std::mem::zeroed() };
        h.p_type = libc::PT_LOAD;
        h.p_vaddr = 7;
        h.p_memsz = 4096;
        assert_eq!(walk.range(4096, Image::Library, &h), None);
        assert_eq!(walk.range(4096, Image::Main, &h), Some((4096, 12288)));
        assert_eq!(loader.range(4096, Image::Library, &h), None);
        h.p_flags = libc::PF_X;
        assert_eq!(loader.range(4096, Image::Library, &h), Some((4096, 12288)));
        assert_eq!(walk.range(4096, Image::Library, &h), Some((4096, 12288)));
        h.p_flags |= libc::PF_W;
        assert_eq!(loader.range(4096, Image::Library, &h), None);
        assert_eq!(walk.range(4096, Image::Main, &h), None);
        h.p_type = libc::PT_GNU_RELRO;
        assert_eq!(walk.range(4096, Image::Main, &h), None);
    }
}
