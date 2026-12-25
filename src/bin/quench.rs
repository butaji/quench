#![no_main]

use ql::libc;

use std::io::Write;

#[cfg(feature = "printer")]
use ql::kernel::native::again;
use ql::kernel::{image, native::run_alone, outcome};

/// Ends the process with the program's answer: the system takes its memory and its thread back faster than they are given back one by one.
fn end(said: Result<String, String>) -> Result<String, String> {
    print!("{}", said?);
    let _ = std::io::stdout().flush();
    unsafe { libc::_exit(0) }
}

fn run(args: Vec<String>) -> Result<String, String> {
    // On Linux the running file has a fixed name: a run asks for no path, and its counts are the same in every folder.
    let exe = ql::kernel::native::own_exe()?;
    let rest = match args.get(1..).unwrap_or_default() { [m, rest @ ..] if m == "--no-jit" => rest, all => all };
    let file = match rest { [e, _, file, ..] if e == "-e" => Some(file), all => all.iter().find(|a| !a.starts_with("--")).or(all.first()) };
    let ext = file.map_or("", |f| f.rsplit_once('.').map_or(f, |(_, e)| e));
    match (image::program(&exe, ext)?, file) {
        // `quench aot` packs one program behind its runtime: the empty name asks that runtime for it.
        (Some(span), _) if span.following == image::Projection::Program => run_alone(span, [&args[..1], &[String::new()], &args[1..]].concat(), |w| end(outcome(w))),
        (_, Some(file)) if ext == "img" => run_alone(image::Span::whole(file)?, args[1..].to_vec(), |w| end(outcome(w))),
        // `quench aot` asks a runtime for its image with less in it: .aot-keep OUT RUNTIME NAMES...
        #[cfg(feature = "printer")]
        _ if ext == "aot-keep" => {
            let [out, runtime, names @ ..] = &args[2..] else { return Err("usage: quench .aot-keep OUT RUNTIME [NAMES...]".into()) };
            let (span, _) = image::entry(image::Span::whole(&exe)?, |w| w == runtime.as_bytes())?.ok_or_else(|| format!("this quench holds no {runtime}"))?;
            std::fs::write(out, again(span, [&args[..2], names].concat())?).map(|()| String::new()).map_err(|e| format!("{out}: {e}"))
        }
        // A tool that `quench aot` calls by its name in this file gets the arguments of an image: itself first.
        (Some(span), _) if ext.starts_with("aot-") => run_alone(span, args[1..].to_vec(), |w| end(outcome(w))),
        (Some(span), _) => run_alone(span, args, |w| end(outcome(w))),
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
    let args = (0..argc).map(|i| unsafe { std::ffi::CStr::from_ptr(*argv.add(i as usize)) }.to_string_lossy().into_owned());
    run(args.collect()).map_or_else(|e| { let _ = std::io::stdout().flush(); eprintln!("quench: {e}"); 1 }, |_| 0)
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
            // It asks the environment how to load shared libraries, five searches through all of it, and this program loads none.
            __libc_init_first(argc, argv, [std::ptr::null()].as_ptr());
            __environ = env;
            let mut f = __init_array_start.as_ptr();
            while f != __init_array_end.as_ptr() { (*f)(argc, argv, env); f = f.add(1) }
            libc::exit(main(argc, argv, env))
        }
    }
}

/// The seed of the hash maps in std (asked for with GRND_INSECURE) is fixed: Cranelift's maps have no other, and equal runs do equal work. All else is random as ever.
#[unsafe(no_mangle)] extern "C" fn getrandom(to: *mut libc::c_void, n: usize, how: u32) -> isize { unsafe { if how & libc::GRND_INSECURE == 0 { libc::syscall(libc::SYS_getrandom, to, n, how) as isize } else { libc::memset(to, 0, n); n as isize } } }
