//! Linux diagnostic for an unstripped, fixed-address quench. Feed Valgrind Lackey's
//! --trace-mem=yes log on stdin, passing the traced executable as the first argument.
//! Optional trailing phase names omit those intervals from the image union. For
//! example, `startup_demand "$q" realm host` measures what the other phases
//! still touch, including bytes first accessed during initialization. The
//! full trace must still complete. This is a projection of recorded accesses,
//! not a prediction of the time or memory of a different implementation.
//! Each interval starts at the first instruction of its named symbol, in observed order.
//! Example using bash with pipefail enabled and a verified quench CLI in $q
//! valgrind --tool=lackey --trace-mem=yes "$q" --no-jit "$guest" 0 1 2>&1 >guest.out | startup_demand "$q"
//! Phase instruction counts cover the entire process and repeat across its LOAD segments.
//! Distinct bytes and page coverage of the image are not simultaneous residency or peak RSS.
//! `startup_demand "$q" --twins lua.trace js.trace wasm.trace` partitions
//! executed bytes on each page by the exact set of guests that executed them.
//! Capture three complete traces from the same binary, with guest stdout separate.
//! `startup_demand "$q" --owners quench_runtime::vm quench_runtime::heap`
//! groups image pages by the executing symbol, with or without a leading '<'.
//! Longest prefix wins. A data access follows the preceding Lackey I event.
//! These are machine symbols, including inlining, not source call stacks.
//! Exclusive pages have one group in this complete trace. Touched counts
//! overlap. The union also includes external code accessing the main image.
#[path = "startup_demand/owners.rs"]
mod owners;
#[path = "startup_demand/twins.rs"]
mod twins;
use std::{
    collections::BTreeMap,
    env,
    io::{self, BufRead},
    process::Command,
};

fn output(tool: &str, args: &[&str]) -> String {
    let result = Command::new(tool)
        .env("LC_ALL", "C")
        .args(args)
        .output()
        .unwrap();
    assert!(result.status.success(), "{tool} failed");
    String::from_utf8(result.stdout).unwrap()
}

fn hex(s: &str) -> usize {
    usize::from_str_radix(s.trim_start_matches("0x"), 16).unwrap()
}

fn boundary(symbol: &str) -> Option<&'static str> {
    Some(match symbol {
        "main" => "cli",
        "quench_lua::compiler::compile_chunk" | "<quench_wasm::Engine>::compile_wat" => "compile",
        "quench_node::shared_run::execute::execute_shared_on_worker" => "worker",
        "<quench_runtime::vm::Vm>::install_program" => "realm",
        name if name.ends_with(" as quench_runtime::host::interface::Host>::initialize") => "host",
        "<quench_runtime::vm::Vm>::run_main" => "run_main",
        "<quench_runtime::vm::Vm>::instantiate_linked" => "instantiate",
        "<quench_runtime::vm::Vm>::invoke_wasm" => "invoke",
        _ => return None,
    })
}

struct Bytes(Vec<u64>);

impl Bytes {
    const BITS: usize = u64::BITS as usize;

    fn new(size: usize) -> Self {
        Self(vec![0; size.div_ceil(Self::BITS)])
    }

    fn mark(&mut self, mut offset: usize, mut size: usize) {
        while size > 0 {
            let bit = offset % Self::BITS;
            let width = size.min(Self::BITS - bit);
            self.0[offset / Self::BITS] |= (u64::MAX >> (Self::BITS - width)) << bit;
            offset += width;
            size -= width;
        }
    }

    fn count(&self) -> usize {
        self.0.iter().map(|word| word.count_ones() as usize).sum()
    }

    fn pages(&self, page: usize) -> usize {
        self.0
            .chunks(page / Self::BITS)
            .filter(|chunk| chunk.iter().any(|&v| v != 0))
            .count()
    }
}

struct Segment {
    start: usize,
    end: usize,
    flags: String,
    current: Bytes,
    total: Bytes,
}

impl Segment {
    fn parse(line: &str, page: usize) -> Option<Self> {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.first() != Some(&"LOAD") {
            return None;
        }
        let start = hex(fields[2]);
        let end = start + hex(fields[5]);
        let flags = fields[6..fields.len() - 1].join("");
        let start = start / page * page;
        Some(Self {
            start,
            end,
            flags,
            current: Bytes::new(end - start),
            total: Bytes::new(end - start),
        })
    }

    fn touch(&mut self, address: usize, size: usize) -> Option<std::ops::Range<usize>> {
        let lo = address.max(self.start);
        let hi = (address + size).min(self.end);
        if lo < hi {
            self.current.mark(lo - self.start, hi - lo);
            return Some(lo..hi);
        }
        None
    }

    fn close(&mut self, phase: &str, page: usize, instructions: usize) {
        let before = self.total.count();
        let prior = self.total.pages(page);
        let count = self.current.count();
        let pages = self.current.pages(page);
        for (total, word) in self.total.0.iter_mut().zip(&mut self.current.0) {
            *total |= std::mem::take(word);
        }
        let bytes = self.total.count();
        let all = self.total.pages(page);
        println!(
            "{phase},{instructions},{:#x},{},{count},{},{},{},{bytes},{}",
            self.start,
            self.flags,
            pages * page,
            bytes - before,
            (all - prior) * page,
            all * page
        );
    }
}

fn reference(line: &str) -> Option<(bool, usize, usize)> {
    let instruction = match line.as_bytes().get(..3)? {
        b"I  " => true,
        b" L " | b" M " | b" S " => false,
        _ => return None,
    };
    let (address, size) = line[3..].trim().split_once(',')?;
    Some((instruction, hex(address), size.parse().unwrap()))
}

fn segments(binary: &str, page: usize) -> Vec<Segment> {
    let headers = output("readelf", &["-lW", binary]);
    assert!(
        headers.contains("type is EXEC"),
        "expected fixed-address ELF"
    );
    headers
        .lines()
        .filter_map(|line| Segment::parse(line, page))
        .collect()
}

fn main() {
    let mut args = env::args().skip(1);
    let binary = args.next().expect("path to traced quench");
    let omit: Vec<_> = args.collect();
    let page = output("getconf", &["PAGESIZE"]).trim().parse().unwrap();
    let mut segments = segments(&binary, page);
    let listing = output("nm", &["-nSC", "--defined-only", &binary]);
    let mut markers: BTreeMap<_, _> = quench_symbols::code_symbols(&listing)
        .filter_map(|s| Some((hex(s.address), boundary(s.name)?)))
        .collect();
    let main = markers
        .iter()
        .find_map(|(&pc, &name)| (name == "cli").then_some(pc))
        .expect("missing main symbol");
    match omit.as_slice() {
        [mode, groups @ ..] if mode == "--owners" => {
            return owners::report(&listing, groups, main, &mut segments, page);
        }
        [mode, paths @ ..] if mode == "--twins" => {
            return twins::report(
                &segments,
                main,
                page,
                paths.try_into().expect("expected Lua, JS and Wasm traces"),
            );
        }
        _ => {}
    }
    println!(
        "phase,phase_instructions,segment_start,segment,distinct_bytes,page_bytes,new_bytes,new_page_bytes,cumulative_bytes,cumulative_page_bytes"
    );
    trace(io::stdin().lock(), &mut markers, &mut segments, page, &omit);
}

#[derive(Default)]
struct Integrity {
    seen: usize,
    reported: Option<usize>,
    exit: Option<i32>,
}

impl Integrity {
    fn next_reference(
        &mut self,
        input: &mut impl BufRead,
        line: &mut String,
    ) -> Option<(bool, usize, usize)> {
        loop {
            line.clear();
            if input.read_line(line).unwrap() == 0 {
                return None;
            }
            if let Some(record) = reference(line) {
                self.seen += usize::from(record.0);
                return Some(record);
            }
            self.summary(line);
        }
    }

    fn summary(&mut self, line: &str) {
        if let Some((_, count)) = line.split_once("guest instrs:") {
            self.reported = count.trim().replace(',', "").parse().ok();
        }
        if let Some((_, status)) = line.split_once("Exit code:") {
            self.exit = status.trim().parse().ok();
        }
    }

    fn complete(&self) -> bool {
        self.exit == Some(0) && self.reported == Some(self.seen)
    }
}

fn close_interval(segments: &mut [Segment], phase: &str, page: usize, instructions: usize) {
    for segment in segments {
        segment.close(phase, page, instructions);
    }
}

fn trace(
    mut input: impl BufRead,
    markers: &mut BTreeMap<usize, &str>,
    segments: &mut [Segment],
    page: usize,
    omit: &[String],
) {
    let mut pending: std::collections::BTreeSet<_> = omit.iter().map(String::as_str).collect();
    let mut integrity = Integrity::default();
    let mut phase = "before_main";
    let mut keep = !pending.remove(phase);
    let mut instructions = 0;
    let mut line = String::new();
    while let Some((insn, addr, size)) = integrity.next_reference(&mut input, &mut line) {
        if insn {
            if let Some(next) = markers.remove(&addr) {
                if keep {
                    close_interval(segments, phase, page, instructions);
                }
                phase = next;
                keep = !pending.remove(phase);
                instructions = 0;
            }
            instructions += 1;
        }
        if keep {
            for segment in &mut *segments {
                segment.touch(addr, size);
            }
        }
    }
    assert!(integrity.complete(), "incomplete trace");
    assert!(!markers.values().any(|&s| s == "cli"), "missing main");
    assert!(pending.is_empty(), "unobserved phases {pending:?}");
    if keep {
        close_interval(segments, phase, page, instructions);
    }
}

#[test]
fn trace_records_separate_instructions_from_data_and_summary() {
    assert_eq!(reference("I  0018a5b00,3\n"), Some((true, 0x18a5b00, 3)));
    assert_eq!(reference(" L 00002000,8"), Some((false, 8192, 8)));
    assert_eq!(reference("==12== Instructions"), None);
}

#[test]
fn load_range_includes_zero_initialized_memory() {
    let mut segment = Segment::parse("LOAD 0x0 0x1000 0x1000 0x15 0x800 R E 0x1000", 4096).unwrap();
    assert_eq!((segment.start, segment.end), (4096, 6144));
    assert_eq!(segment.flags, "RE");
    segment.touch(4095, 2);
    segment.touch(6143, 4);
    assert_eq!(segment.current.count(), 2);
}

#[test]
fn unaligned_repeats_and_page_crossings_count_once() {
    let mut bytes = Bytes::new(8192);
    bytes.mark(4095, 2);
    bytes.mark(4096, 64);
    assert_eq!(bytes.count(), 65);
    assert_eq!(bytes.pages(4096), 2);
}

#[test]
fn require_complete_successful_trace() {
    let mut check = Integrity {
        seen: 1234,
        ..Default::default()
    };
    check.summary("==12==   guest instrs:  1,234");
    assert!(!check.complete());
    check.summary("==12== Exit code: 1");
    assert!(!check.complete());
    check.summary("==12== Exit code: 0");
    assert!(check.complete());
    check.seen -= 1;
    assert!(!check.complete());
}

#[test]
fn removing_an_interval_keeps_reused_pages_and_checks_all_instructions() {
    let mut image = [Segment::parse("LOAD 0 0x0 0 0x3000 0x3000 R E 0x1000", 4096).unwrap()];
    let mut markers = BTreeMap::from([(1, "cli"), (4096, "realm"), (2, "run_main")]);
    let log = b"I  00000001,1\nI  00001000,2\n L 00002000,4\nI  00000002,1\n L 00002000,3\n==1== guest instrs: 3\n==1== Exit code: 0\n";
    trace(&log[..], &mut markers, &mut image, 4096, &["realm".into()]);
    assert_eq!(image[0].total.count(), 5);
    assert_eq!(image[0].total.pages(4096), 2);
}
