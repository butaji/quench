//! The compiler beside the program: a second process of this quench runs the same image, so what it prints fits this one's addresses. Units go to it and code comes back through two pipes, both as plain words.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use super::image::Span;
use super::mem::{self, K_BLOCK, K_CLO, K_PAIR, K_STR, Mem, WORD, W};
use super::native;

/// Where the compiler reads a unit; the program writes its pointers for this address.
const MAIL: u64 = 0x5e00_0000_0000;
const PIPE: libc::c_int = 1 << 20;

thread_local! {
    /// The pipe for replies. What a compiler prints goes to stderr, so it can't be taken for one.
    static REPLIES: std::cell::Cell<i32> = const { std::cell::Cell::new(-1) };
}

pub struct Helper { child: Child, to: ChildStdin, from: ChildStdout, left: VecDeque<u8> }

pub enum Told { Nothing, Refused, Code(Reply) }

/// Machine code and the literals it names, for the addresses they were printed at.
pub struct Reply { pub code_at: u64, pub statics_at: u64, pub table: u64, pub main: u64, pub code: Vec<u8>, pub statics: Vec<u8>, pub ids: Vec<[u8; 2]> }

fn text(e: std::io::Error) -> String { e.to_string() }

impl Helper {
    pub fn start(image: &Span) -> Result<Helper, String> {
        let file = image.file.try_clone().map_err(text)?;
        let fd = file.as_raw_fd();
        unsafe { libc::fcntl(fd, libc::F_SETFD, 0) };
        let mut child = Command::new(std::env::current_exe().map_err(text)?)
            .args(["--compile".to_string(), fd.to_string(), image.at.to_string(), image.len.to_string()])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(text)?;
        let (Some(to), Some(from)) = (child.stdin.take(), child.stdout.take()) else { return Err("the compiler has no pipes".into()) };
        unsafe {
            #[cfg(target_os = "linux")]
            for fd in [to.as_raw_fd(), from.as_raw_fd()] { libc::fcntl(fd, libc::F_SETPIPE_SZ, PIPE); }
            libc::fcntl(to.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK);
        }
        Ok(Helper { child, to, from, left: VecDeque::new() })
    }

    pub fn ask(&mut self, m: &Mem, unit: W) -> Result<(), String> {
        let words = packed(m, unit)?;
        self.left.extend((words.len() as u64).to_le_bytes());
        self.left.extend(words.iter().flat_map(|w| w.to_le_bytes()));
        self.push()
    }

    /// Writes what the pipe has room for.
    fn push(&mut self) -> Result<(), String> {
        while !self.left.is_empty() {
            match self.to.write(self.left.as_slices().0) {
                Ok(n) => { self.left.drain(..n); }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(text(e)),
            }
        }
        Ok(())
    }

    pub fn told(&mut self, wait: bool) -> Result<Told, String> {
        loop {
            self.push()?;
            let mut fds = [libc::pollfd { fd: self.from.as_raw_fd(), events: libc::POLLIN, revents: 0 }, libc::pollfd { fd: self.to.as_raw_fd(), events: libc::POLLOUT, revents: 0 }];
            let n = if self.left.is_empty() { 1 } else { 2 };
            unsafe { libc::poll(fds.as_mut_ptr(), n, if wait { -1 } else { 0 }) };
            if fds[0].revents != 0 { break }
            if !wait { return Ok(Told::Nothing) }
        }
        let head = words(&mut self.from, 7)?;
        let &[code_at, code, statics_at, statics, table, main, ids] = &head[..] else { return Err("a short reply".into()) };
        if code == 0 { return Ok(Told::Refused) }
        let mut part = |n: u64| { let mut b = vec![0; n as usize]; self.from.read_exact(&mut b).map(|()| b).map_err(text) };
        Ok(Told::Code(Reply { code_at, statics_at, table, main, code: part(code)?, statics: part(statics)?, ids: part(2 * ids)?.as_chunks::<2>().0.to_vec() }))
    }
}

impl Drop for Helper {
    fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); }
}

fn words(from: &mut impl Read, n: usize) -> Result<Vec<u64>, String> {
    let mut b = vec![0; 8 * n];
    from.read_exact(&mut b).map_err(text)?;
    Ok(b.as_chunks::<8>().0.iter().map(|&w| u64::from_le_bytes(w)).collect())
}

/// UNIT as words that stand at MAIL: the unit, how many texts keep their own address and each of those with it, then the blocks.
fn packed(m: &Mem, unit: W) -> Result<Vec<u64>, String> {
    let (mut out, mut at, mut todo, mut kept): (Vec<u64>, HashMap<u64, u64>, Vec<W>, Vec<u64>) = Default::default();
    let mut put = |w: W, out: &mut Vec<u64>, todo: &mut Vec<W>| -> Result<u64, String> {
        if !w.is_ptr() || native::shipped(w) && mem::kind_of(w) != K_BLOCK { return Ok(w.0) }
        if let Some(&to) = at.get(&w.0) { return Ok(to) }
        if mem::kind_of(w) == K_CLO { return Err("a unit holds a function".into()) }
        let n = mem::size_of(w) + 1;
        let to = W::ptr(MAIL + (out.len() as u64) * WORD).0;
        out.extend((0..n).map(|i| mem::get(w, i).0));
        at.insert(w.0, to);
        if mem::kind_of(w) == K_STR { if m.kept(w) { kept.extend([to, w.0]) } } else if matches!(mem::kind_of(w), K_PAIR | K_BLOCK) { todo.push(w); todo.push(W(to)) }
        Ok(to)
    };
    let root = put(unit, &mut out, &mut todo)?;
    while let (Some(to), Some(w)) = (todo.pop(), todo.pop()) {
        let base = ((to.payload() - MAIL) / WORD) as usize;
        for i in 1..=mem::size_of(w) { let v = put(mem::get(w, i), &mut out, &mut todo)?; out[base + i] = v }
    }
    let mut head = vec![out.len() as u64, root, kept.len() as u64];
    head.extend(kept);
    head.extend(out);
    Ok(head)
}

/// The compiler's side: the next unit, or none when the program has ended.
pub fn asked(m: &Mem) -> W {
    if REPLIES.get() < 0 { unsafe { REPLIES.set(libc::dup(1)); libc::dup2(2, 1) }; }
    let mut from = std::io::stdin().lock();
    let Ok(n) = words(&mut from, 1) else { return W::NIL };
    let Ok(all) = words(&mut from, n[0] as usize) else { return W::NIL };
    let (len, root, kept) = (all[0] as usize, all[1], all[2] as usize);
    let (kept, body) = all[3..].split_at(kept);
    if crate::clif::code::fresh(MAIL as usize, len * WORD as usize).is_err() { return W::NIL }
    unsafe { std::ptr::copy_nonoverlapping(body.as_ptr(), MAIL as *mut u64, len) };
    for pair in kept.as_chunks::<2>().0 { m.keep_as(W(pair[0]), W(pair[1])) }
    W(root)
}

pub fn reply(r: Option<&Reply>) -> Result<(), String> {
    let mut out = std::mem::ManuallyDrop::new(unsafe { std::fs::File::from_raw_fd(REPLIES.get()) });
    let head = r.map_or([0; 7], |r| [r.code_at, r.code.len() as u64, r.statics_at, r.statics.len() as u64, r.table, r.main, r.ids.len() as u64]);
    let mut all: Vec<u8> = head.iter().flat_map(|w| w.to_le_bytes()).collect();
    if let Some(r) = r { all.extend(&r.code); all.extend(&r.statics); all.extend(r.ids.as_flattened()) }
    out.write_all(&all).and_then(|()| out.flush()).map_err(text)
}

/// Runs the compiler of the image that descriptor FD holds at AT, until the program that asked for it ends.
pub fn serve(fd: &str, at: &str, len: &str) -> Result<String, String> {
    let n = |s: &str| s.parse::<u64>().map_err(|e| e.to_string());
    #[cfg(target_os = "linux")]
    unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) };
    let file = unsafe { OwnedFd::from_raw_fd(n(fd)? as i32) }.into();
    native::run_image(Span { file, at: n(at)?, len: n(len)? }, vec![String::new(), "--compile".into()], |_| Ok(String::new()))
}
