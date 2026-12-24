#![no_main]

use ql::libc;

use std::io::Write;

#[cfg(feature = "printer")]
use ql::kernel::native::again;
use ql::kernel::{image, native::run_alone, outcome};

/// What a run answers that needs the program for every other file.
const ASKS_NODE: &str = ".node";

/// Ends the process with the program's answer: the system takes its memory and its thread back faster than they are given back one by one.
fn end(said: Result<String, String>) -> Result<String, String> {
    let said = said?;
    if said == ASKS_NODE { return Ok(said) }
    print!("{said}");
    let _ = std::io::stdout().flush();
    unsafe { libc::_exit(0) }
}

/// Runs the program for every other file, which is Node.
fn node(exe: &str, args: Vec<String>) -> Result<String, String> {
    #[cfg(all(target_os = "linux", target_env = "gnu", target_feature = "crt-static"))]
    if let Some((span, _)) = image::entry(image::Span::whole(exe)?, |w| w == b"node-seed")? { return Err(seed::enter(span)) }
    run_alone(image::program(exe, ASKS_NODE)?.ok_or("this quench has no Node")?.0, args, |w| end(outcome(w)))
}

fn run(args: Vec<String>) -> Result<String, String> {
    // On Linux the running file has a fixed name: a run asks for no path, and its counts are the same in every folder.
    let exe = ql::kernel::native::own_exe()?;
    let rest = match args.get(1..).unwrap_or_default() { [m, rest @ ..] if m == "--no-jit" => rest, all => all };
    let file = match rest { [e, _, file, ..] if e == "-e" => Some(file), all => all.iter().find(|a| !a.starts_with("--")).or(all.first()) };
    let ext = if cfg!(node_seed) { ASKS_NODE } else { file.map_or("", |f| f.rsplit_once('.').map_or(f, |(_, e)| e)) };
    match (image::program(&exe, ext)?, file) {
        // `quench aot` packs one program behind its runtime: the empty name asks that runtime for it.
        (Some((span, _)), _) if span.following == image::Projection::Program => run_alone(span, [&args[..1], &[String::new()], &args[1..]].concat(), |w| end(outcome(w))),
        (_, Some(file)) if ext == "img" => run_alone(image::Span::whole(file)?, args[1..].to_vec(), |w| end(outcome(w))),
        // `quench aot` asks a runtime for its image with less in it: .aot-keep OUT RUNTIME NAMES...
        #[cfg(feature = "printer")]
        _ if ext == "aot-keep" => {
            let [out, runtime, names @ ..] = &args[2..] else { return Err("usage: quench .aot-keep OUT RUNTIME [NAMES...]".into()) };
            let (span, _) = image::entry(image::Span::whole(&exe)?, |w| w == runtime.as_bytes())?.ok_or_else(|| format!("this quench holds no {runtime}"))?;
            std::fs::write(out, again(span, [&args[..2], names].concat())?).map(|()| String::new()).map_err(|e| format!("{out}: {e}"))
        }
        // A tool that `quench aot` calls by its name in this file gets the arguments of an image: itself first.
        (Some((span, _)), _) if ext.starts_with("aot-") => run_alone(span, args[1..].to_vec(), |w| end(outcome(w))),
        // What only the entry for every file takes is Node's. The small runtime hands a program that needs more of Node over before it runs anything of it.
        #[cfg(all(target_os = "linux", target_env = "gnu", target_feature = "crt-static"))]
        (Some((_, true)), _) => node(&exe, args),
        (Some((span, _)), _) => match run_alone(span, args.clone(), |w| end(outcome(w)))? {
            said if said == ASKS_NODE => node(&exe, args),
            said => Ok(said),
        },
        (_, None) => Err("usage: quench [--no-jit] FILE [ARGS...]".into()),
        _ => Err(format!("this quench has no program for .{ext} files")),
    }
}

/// The C entry: Rust's own start code would read /proc/self/maps for a stack guard that the program's thread doesn't use.
#[unsafe(no_mangle)]
unsafe extern "C" fn main(argc: i32, argv: *const *const libc::c_char) -> i32 {
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
    #[cfg(not(target_feature = "crt-static"))]
    let _ = ql::kernel::sys::FOREIGN.set(ql::kernel::sys::foreign);
    #[cfg(all(target_os = "linux", target_env = "gnu", target_feature = "crt-static"))]
    seed::FROM.store(argv as usize, std::sync::atomic::Ordering::Relaxed);
    let args = (0..argc).map(|i| unsafe { std::ffi::CStr::from_ptr(*argv.add(i as usize)) }.to_string_lossy().into_owned());
    run(args.collect()).map_or_else(|e| { let _ = std::io::stdout().flush(); eprintln!("{}{e}", if e.starts_with("Uncaught:\n") { "" } else { "quench: " }); 1 }, |_| 0)
}

/// The start of a static program, in place of the C library's `__libc_start_main` (build.rs): that one asks the processor 68 questions
/// to choose copy routines, and in a virtual machine each traps to the host for 5 µs, more than half of a one-line run.
/// The steps are its own (glibc 2.39, csu/libc-start.c). Without answers the library takes the routines every x86-64 has. One question stays: a machine with AVX gets the wide copy, four instructions fewer per small copy.
#[cfg(all(target_os = "linux", target_env = "gnu", target_arch = "x86_64", target_feature = "crt-static"))]
mod start {
    use libc::c_char;
    type Env = *const *const c_char;
    /// From this size on a copy goes past the cache: three quarters of a megabyte.
    const PAST_CACHE: usize = 0xc0000;
    unsafe extern "C" {
        static mut __environ: Env;
        static mut __libc_stack_end: *const u8;
        static mut __x86_shared_non_temporal_threshold: usize;
        static mut __x86_rep_movsb_stop_threshold: usize;
        static _dl_random: *const u64;
        static __rela_iplt_start: [[usize; 3]; 0];
        static __rela_iplt_end: [[usize; 3]; 0];
        static __init_array_start: [extern "C" fn(i32, Env, Env); 0];
        static __init_array_end: [extern "C" fn(i32, Env, Env); 0];
        fn __memmove_sse2_unaligned();
        fn __memmove_avx_unaligned();
        fn _dl_aux_init(aux: Env);
        fn __libc_setup_tls();
        fn __libc_early_init(first: bool);
        fn __libc_init_first(argc: i32, argv: Env, env: Env);
    }

    /// Whether the processor has AVX and the system keeps its registers.
    fn wide() -> bool {
        const KEPT_AND_AVX: u32 = 3 << 27;
        core::arch::x86_64::__cpuid(1).ecx & KEPT_AND_AVX == KEPT_AND_AVX && {
            let kept: u32;
            unsafe { core::arch::asm!("xgetbv", in("ecx") 0, out("eax") kept, out("edx") _, options(nomem, nostack)) };
            kept & 6 == 6
        }
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn __wrap___libc_start_main(main: extern "C" fn(i32, Env, Env) -> i32, argc: i32, argv: Env, _: usize, _: usize, _: usize, stack: *const u8) -> ! {
        unsafe {
            let env = argv.add(argc as usize + 1);
            (__environ, __libc_stack_end, __x86_shared_non_temporal_threshold, __x86_rep_movsb_stop_threshold) = (env, stack, PAST_CACHE, PAST_CACHE);
            let mut end = env;
            while !(*end).is_null() { end = end.add(1) }
            _dl_aux_init(end.add(1));
            let (plain, copy) = (__memmove_sse2_unaligned as *const () as usize, if wide() { __memmove_avx_unaligned } else { __memmove_sse2_unaligned } as *const () as usize);
            let mut row = __rela_iplt_start.as_ptr();
            while row != __rela_iplt_end.as_ptr() {
                let [at, _, choose] = *row;
                let chosen = std::mem::transmute::<usize, extern "C" fn() -> usize>(choose)();
                *(at as *mut usize) = if chosen == plain { copy } else { chosen };
                row = row.add(1);
            }
            __libc_setup_tls();
            let (canary, guard) = (*_dl_random & !0xff, *_dl_random.add(1));
            core::arch::asm!("mov fs:[0x28], {}", "mov fs:[0x30], {}", in(reg) canary, in(reg) guard);
            __libc_early_init(true);
            __libc_init_first(argc, argv, env);
            let mut f = __init_array_start.as_ptr();
            while f != __init_array_end.as_ptr() { (*f)(argc, argv, env); f = f.add(1) }
            libc::exit(main(argc, argv, env))
        }
    }
}

/// Node calls libraries of the system, which only a dynamic program can load, and loading libc costs every run 0.7 ms and 1.3 MB.
/// So this program is static, and holds the dynamic one for Node: it goes on as that one in the same process, as the kernel would start it (fs/binfmt_elf.c).
#[cfg(all(target_os = "linux", target_env = "gnu", target_feature = "crt-static"))]
mod seed {
    use super::{image::Span, libc};
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    /// Where the kernel put the arguments: their count is the word before them, the environment and what the kernel says of the program come after them.
    pub static FROM: AtomicUsize = AtomicUsize::new(0);
    const PAGE: usize = if cfg!(target_arch = "x86_64") { 4096 } else { 65536 };
    const LOAD: u64 = 1;
    const INTERPRETER: u64 = 3;
    struct Program { entry: usize, base: usize, headers: usize, count: usize, interpreter: Option<String> }

    /// Maps the segments of the ELF file in SPAN: at their own addresses, or where there is room if they start at 0.
    fn map(span: &Span) -> Result<Program, String> {
        let io = |e: std::io::Error| e.to_string();
        let head: [u64; 8] = span.words().map_err(io)?;
        let (entry, count) = (head[3] as usize, (head[7] & 0xffff) as usize);
        let rows = span.read(head[4] as usize, count * 56).map_err(io)?;
        let row = |i: usize| -> [u64; 7] { std::array::from_fn(|k| u64::from_le_bytes(std::array::from_fn(|b| rows[i * 56 + k * 8 + b]))) };
        let loads = || (0..count).map(row).filter(|r| r[0] & 0xffff_ffff == LOAD);
        let end = loads().map(|r| (r[2] + r[5]) as usize).max().ok_or("no segments")?;
        let start = loads().map(|r| r[2] as usize & !(PAGE - 1)).min().unwrap_or(0);
        let fixed = if start == 0 { 0 } else { libc::MAP_FIXED_NOREPLACE };
        let place = |at: usize, n: usize, prot: i32, flags: i32, fd: i32, from: u64| {
            let p = unsafe { libc::mmap(at as *mut _, n, prot, libc::MAP_PRIVATE | flags, fd, from as libc::off_t) };
            if p == libc::MAP_FAILED { Err(io(std::io::Error::last_os_error())) } else { Ok(p as usize) }
        };
        let base = place(start, end - start, libc::PROT_NONE, libc::MAP_ANONYMOUS | libc::MAP_NORESERVE | fixed, -1, 0)? - start;
        let mut interpreter = None;
        for i in 0..count {
            let [kind, from, at, _, in_file, in_memory, _] = row(i);
            if kind & 0xffff_ffff == INTERPRETER { interpreter = Some(String::from_utf8_lossy(&span.read(from as usize, in_file as usize - 1).map_err(io)?).into_owned()) }
            if kind & 0xffff_ffff != LOAD { continue }
            let (bits, at, skew) = (kind >> 32, base + at as usize, at as usize & (PAGE - 1));
            let prot = [(4, libc::PROT_READ), (2, libc::PROT_WRITE), (1, libc::PROT_EXEC)].iter().filter(|p| bits & p.0 != 0).fold(0, |a, p| a | p.1);
            let (file_end, zero_end) = (at + in_file as usize, at + in_memory as usize);
            use std::os::fd::AsRawFd;
            if in_file > 0 { place(at - skew, in_file as usize + skew, prot, libc::MAP_FIXED, span.file.as_raw_fd(), span.at + from - skew as u64)?; }
            if zero_end > file_end {
                let page_end = if in_file > 0 { file_end.next_multiple_of(PAGE) } else { at - skew };
                // The rest of the page too: the dynamic loader takes its first memory from there.
                if in_file > 0 { unsafe { std::ptr::write_bytes(file_end as *mut u8, 0, page_end - file_end) } }
                if zero_end > page_end { place(page_end, zero_end - page_end, prot, libc::MAP_FIXED | libc::MAP_ANONYMOUS, -1, 0)?; }
            }
        }
        Ok(Program { entry: base + entry, base, headers: base + start + head[4] as usize, count, interpreter })
    }

    /// Goes on as the program in SPAN. It returns only why it could not.
    pub fn enter(span: Span) -> String {
        let made = map(&span).and_then(|p| { let l = map(&Span::whole(p.interpreter.as_deref().ok_or("no dynamic loader")?)?)?; Ok((p, l)) });
        let (program, loader) = match made { Ok(both) => both, Err(e) => return e };
        drop(span);
        unsafe {
            let args = FROM.load(Relaxed) as *mut usize;
            let mut at = args.add(*args.sub(1) + 1);
            while *at != 0 { at = at.add(1) }
            at = at.add(1);
            while *at != 0 {
                let told = match *at as u64 { libc::AT_PHDR => program.headers, libc::AT_PHNUM => program.count, libc::AT_BASE => loader.base, libc::AT_ENTRY => program.entry, _ => *at.add(1) };
                *at.add(1) = told;
                at = at.add(2);
            }
            #[cfg(target_arch = "x86_64")]
            core::arch::asm!("mov rsp, {}", "xor edx, edx", "jmp {}", in(reg) args.sub(1), in(reg) loader.entry, options(noreturn));
            #[cfg(target_arch = "aarch64")]
            core::arch::asm!("mov sp, {}", "mov x0, xzr", "br {}", in(reg) args.sub(1), in(reg) loader.entry, options(noreturn));
        }
    }
}

/// The seed of the hash maps in std (asked for with GRND_INSECURE) is fixed: Cranelift's maps have no other, and equal runs do equal work. All else is random as ever.
#[unsafe(no_mangle)] extern "C" fn getrandom(to: *mut libc::c_void, n: usize, how: u32) -> isize { unsafe { if how & libc::GRND_INSECURE == 0 { libc::syscall(libc::SYS_getrandom, to, n, how) as isize } else { libc::memset(to, 0, n); n as isize } } }
