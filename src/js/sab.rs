//! Thread-safe SharedArrayBuffer backing store and Atomics primitives (zero `unsafe`).

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

use crate::value::Value;
use crate::vm::{Args, N, Vm};

use super::rt::{farg, js_err, ret1, str_arg};

thread_local! {
    static CAN_BLOCK: Cell<bool> = const { Cell::new(true) };
}

pub fn set_can_block(v: bool) {
    CAN_BLOCK.with(|c| c.set(v));
}

type Waiter = Arc<(Mutex<bool>, Condvar)>;

struct SabState {
    bytes: Vec<u8>,
    waiters: HashMap<usize, VecDeque<Waiter>>,
}

pub struct SharedBuf {
    state: Mutex<SabState>,
}

static NEXT_ID: AtomicI64 = AtomicI64::new(1);

#[derive(Clone)]
struct AsyncWaiterEntry {
    sab: Arc<SharedBuf>,
    off: usize,
    waiter: Waiter,
    deadline: Option<Instant>,
}

/// Host resources of one VM. The JS wrapper objects own the backing-store `Arc`s
/// through their table finalizers; this registry only keeps weak references plus
/// entries created but not yet bound to a wrapper (or received from an agent).
#[derive(Clone, Default)]
pub(crate) struct Registry {
    pending: HashMap<i64, Arc<SharedBuf>>,
    sabs: HashMap<i64, Weak<SharedBuf>>,
    waiters: HashMap<i64, AsyncWaiterEntry>,
}

fn registry(vm: &mut Vm) -> &mut Registry {
    vm.host.js_sab.get_or_insert_with(|| Box::new(Registry::default()))
}

fn get_sab(vm: &mut Vm, id: i64) -> Option<Arc<SharedBuf>> {
    let r = registry(vm);
    if let Some(buf) = r.pending.get(&id) {
        return Some(Arc::clone(buf));
    }
    let live = r.sabs.get(&id).and_then(Weak::upgrade);
    if live.is_none() && r.sabs.contains_key(&id) {
        r.sabs.remove(&id);
    }
    live
}

/// Looks up a shared buffer for passing to another VM (agent broadcast).
pub fn clone_sab(vm: &Vm, id: i64) -> Option<Arc<SharedBuf>> {
    let r = vm.host.js_sab.as_ref()?;
    r.pending.get(&id).cloned().or_else(|| r.sabs.get(&id).and_then(Weak::upgrade))
}

/// Installs a shared buffer received from another VM. The JS wrapper binds it with
/// `js-sab-bind`, which transfers ownership to the wrapper's GC finalizer.
pub fn install_sab(vm: &mut Vm, id: i64, buf: Arc<SharedBuf>) {
    registry(vm).pending.insert(id, buf);
}

/// Releases every host resource owned by this VM's JS runtime.
pub fn clear(vm: &mut Vm) {
    vm.host.js_sab = None;
}

fn bind_sab(vm: &mut Vm, obj: Value, id: i64) {
    if !obj.is(crate::value::TAG_TABLE) {
        return;
    }
    let Some(buf) = get_sab(vm, id) else { return; };
    vm.set_finalizer(obj, Arc::clone(&buf));
    let r = registry(vm);
    r.pending.remove(&id);
    r.sabs.insert(id, Arc::downgrade(&buf));
}

pub(super) fn js_sab_bind(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let obj = vm.arg(a, 0);
    let id = iarg(vm, a, 1);
    bind_sab(vm, obj, id);
    ret1(vm, a, Value::NIL)
}

fn iarg(vm: &Vm, a: Args, i: usize) -> i64 {
    match Vm::number(vm.arg(a, i)) {
        Some(N::I(n)) => n,
        Some(N::F(f)) => f as i64,
        None => 0,
    }
}

fn barg(vm: &Vm, a: Args, i: usize) -> bool {
    vm.arg(a, i) == Value::TRUE
}

fn read_u64_le(bytes: &[u8], off: usize, bpe: usize) -> u64 {
    let mut v = 0u64;
    for i in 0..bpe {
        if let Some(&b) = bytes.get(off + i) {
            v |= (b as u64) << (i * 8);
        }
    }
    v
}

fn write_u64_le(bytes: &mut [u8], off: usize, bpe: usize, val: u64) {
    for i in 0..bpe {
        if let Some(slot) = bytes.get_mut(off + i) {
            *slot = (val >> (i * 8)) as u8;
        }
    }
}

fn sign_extend(raw: u64, bpe: usize, signed: bool) -> i64 {
    if !signed {
        return raw as i64;
    }
    match bpe {
        1 => (raw as u8 as i8) as i64,
        2 => (raw as u16 as i16) as i64,
        4 => (raw as u32 as i32) as i64,
        _ => raw as i64,
    }
}

fn parse_u64_arg(vm: &Vm, a: Args, i: usize, signed: bool, is_bigint: bool) -> u64 {
    if !is_bigint {
        return iarg(vm, a, i) as u64;
    }
    let s = str_arg(vm, a, i);
    if signed {
        s.parse::<i128>().map(|v| v as u64).unwrap_or(0)
    } else {
        s.parse::<u128>().map(|v| v as u64).unwrap_or(0)
    }
}

fn ret_val(vm: &mut Vm, a: Args, raw: u64, bpe: usize, signed: bool, is_bigint: bool) -> Result<usize, Value> {
    if is_bigint {
        let s = if signed { (raw as i64).to_string() } else { raw.to_string() };
        let v = vm.string(s.as_bytes());
        ret1(vm, a, v)
    } else {
        let v = vm.int(sign_extend(raw, bpe, signed));
        ret1(vm, a, v)
    }
}

pub(super) fn js_sab_new(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let len = iarg(vm, a, 0).max(0) as usize;
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let buf = Arc::new(SharedBuf {
        state: Mutex::new(SabState { bytes: vec![0u8; len], waiters: HashMap::new() }),
    });
    registry(vm).pending.insert(id, buf);
    let v = vm.int(id);
    ret1(vm, a, v)
}

pub(super) fn js_sab_load(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let id = iarg(vm, a, 0);
    let off = iarg(vm, a, 1).max(0) as usize;
    let bpe = iarg(vm, a, 2).clamp(1, 8) as usize;
    let signed = barg(vm, a, 3);
    let is_bigint = barg(vm, a, 4);
    let raw = get_sab(vm, id)
        .and_then(|s| s.state.lock().ok().map(|st| read_u64_le(&st.bytes, off, bpe)))
        .unwrap_or(0);
    ret_val(vm, a, raw, bpe, signed, is_bigint)
}

pub(super) fn js_sab_store(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let id = iarg(vm, a, 0);
    let off = iarg(vm, a, 1).max(0) as usize;
    let bpe = iarg(vm, a, 2).clamp(1, 8) as usize;
    let signed = barg(vm, a, 4);
    let is_bigint = barg(vm, a, 5);
    let val = parse_u64_arg(vm, a, 3, signed, is_bigint);
    let sab = get_sab(vm, id);
    if let Some(s) = sab
        && let Ok(mut st) = s.state.lock()
    {
        write_u64_le(&mut st.bytes, off, bpe, val);
    }
    ret_val(vm, a, val, bpe, signed, is_bigint)
}

pub(super) fn js_sab_rmw(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let id = iarg(vm, a, 0);
    let off = iarg(vm, a, 1).max(0) as usize;
    let bpe = iarg(vm, a, 2).clamp(1, 8) as usize;
    let op = iarg(vm, a, 3);
    let signed = barg(vm, a, 6);
    let is_bigint = barg(vm, a, 7);
    let val = parse_u64_arg(vm, a, 4, signed, is_bigint);
    let exp = parse_u64_arg(vm, a, 5, signed, is_bigint);
    let mask = if bpe == 8 { u64::MAX } else { (1u64 << (bpe * 8)) - 1 };
    let mut old = 0u64;
    let sab = get_sab(vm, id);
    if let Some(s) = sab
        && let Ok(mut st) = s.state.lock()
    {
        old = read_u64_le(&st.bytes, off, bpe);
        let next = match op {
            0 => val,
            1 => old.wrapping_add(val),
            2 => old.wrapping_sub(val),
            3 => old & val,
            4 => old | val,
            5 => old ^ val,
            6 => if (old & mask) == (exp & mask) { val } else { old },
            _ => old,
        };
        write_u64_le(&mut st.bytes, off, bpe, next & mask);
    }
    ret_val(vm, a, old, bpe, signed, is_bigint)
}

pub(super) fn js_sab_wait(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    if !CAN_BLOCK.with(Cell::get) {
        return Err(js_err(vm, "TypeError", "Atomics.wait cannot be called in this context"));
    }
    let id = iarg(vm, a, 0);
    let off = iarg(vm, a, 1).max(0) as usize;
    let timeout_ms = farg(vm, a, 3);
    let is_i64 = barg(vm, a, 4);
    let bpe = if is_i64 { 8 } else { 4 };
    let mask = if bpe == 8 { u64::MAX } else { 0xFFFF_FFFF };
    let exp = parse_u64_arg(vm, a, 2, true, is_i64) & mask;
    let Some(sab) = get_sab(vm, id) else {
        let v = vm.string(b"not-equal");
        return ret1(vm, a, v);
    };
    let waiter: Waiter = Arc::new((Mutex::new(false), Condvar::new()));
    {
        let Ok(mut st) = sab.state.lock() else {
            let v = vm.string(b"not-equal");
            return ret1(vm, a, v);
        };
        let cur = read_u64_le(&st.bytes, off, bpe) & mask;
        if cur != exp {
            let v = vm.string(b"not-equal");
            return ret1(vm, a, v);
        }
        if !timeout_ms.is_nan() && timeout_ms <= 0.0 {
            let v = vm.string(b"timed-out");
            return ret1(vm, a, v);
        }
        st.waiters.entry(off).or_default().push_back(Arc::clone(&waiter));
    }
    let woken = {
        let (mtx, cv) = &*waiter;
        let Ok(guard) = mtx.lock() else {
            let v = vm.string(b"timed-out");
            return ret1(vm, a, v);
        };
        if timeout_ms.is_nan() || timeout_ms.is_infinite() {
            let dur = Duration::from_secs(2);
            match cv.wait_timeout_while(guard, dur, |w| !*w) {
                Ok((g, _)) => *g,
                Err(e) => *e.into_inner().0,
            }
        } else {
            let dur = Duration::from_secs_f64((timeout_ms / 1000.0).max(0.0).min(2.0));
            match cv.wait_timeout_while(guard, dur, |w| !*w) {
                Ok((g, _)) => *g,
                Err(e) => *e.into_inner().0,
            }
        }
    };
    if !woken
        && let Ok(mut st) = sab.state.lock()
        && let Some(q) = st.waiters.get_mut(&off)
    {
        q.retain(|w| !Arc::ptr_eq(w, &waiter));
    }
    let v = vm.string(if woken { b"ok" } else { b"timed-out" });
    ret1(vm, a, v)
}

pub(super) fn js_sab_notify(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let id = iarg(vm, a, 0);
    let off = iarg(vm, a, 1).max(0) as usize;
    let count_f = farg(vm, a, 2);
    let max_wake = if count_f.is_nan() {
        0usize
    } else if count_f.is_infinite() {
        if count_f.is_sign_positive() { usize::MAX } else { 0 }
    } else {
        count_f.trunc().max(0.0) as usize
    };
    let mut woken = 0i64;
    let sab = if max_wake > 0 { get_sab(vm, id) } else { None };
    if max_wake > 0
        && let Some(sab) = sab
        && let Ok(mut st) = sab.state.lock()
        && let Some(q) = st.waiters.get_mut(&off)
    {
        while (woken as usize) < max_wake
            && let Some(w) = q.pop_front()
        {
            if let Ok(mut flag) = w.0.lock() {
                *flag = true;
                w.1.notify_one();
                woken += 1;
            }
        }
    }
    let v = vm.int(woken);
    ret1(vm, a, v)
}

static NEXT_WAITER_ID: AtomicI64 = AtomicI64::new(1);

pub(super) fn js_sab_wait_async(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let id = iarg(vm, a, 0);
    let off = iarg(vm, a, 1).max(0) as usize;
    let timeout_ms = farg(vm, a, 3);
    let is_i64 = barg(vm, a, 4);
    let bpe = if is_i64 { 8 } else { 4 };
    let mask = if bpe == 8 { u64::MAX } else { 0xFFFF_FFFF };
    let exp = parse_u64_arg(vm, a, 2, true, is_i64) & mask;
    let Some(sab) = get_sab(vm, id) else {
        let v = vm.string(b"not-equal");
        return ret1(vm, a, v);
    };
    let waiter: Waiter = Arc::new((Mutex::new(false), Condvar::new()));
    {
        let Ok(mut st) = sab.state.lock() else {
            let v = vm.string(b"not-equal");
            return ret1(vm, a, v);
        };
        let cur = read_u64_le(&st.bytes, off, bpe) & mask;
        if cur != exp {
            let v = vm.string(b"not-equal");
            return ret1(vm, a, v);
        }
        if !timeout_ms.is_nan() && timeout_ms <= 0.0 {
            let v = vm.string(b"timed-out");
            return ret1(vm, a, v);
        }
        st.waiters.entry(off).or_default().push_back(Arc::clone(&waiter));
    }
    let deadline = if timeout_ms.is_nan() || timeout_ms.is_infinite() {
        None
    } else {
        Some(Instant::now() + Duration::from_secs_f64((timeout_ms / 1000.0).max(0.0).min(2.0)))
    };
    let wid = NEXT_WAITER_ID.fetch_add(1, Ordering::Relaxed);
    registry(vm).waiters.insert(wid, AsyncWaiterEntry { sab, off, waiter, deadline });
    let v = vm.int(wid);
    ret1(vm, a, v)
}

pub(super) fn js_sab_wait_poll(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let wid = iarg(vm, a, 0);
    let status = {
        let Some(reg) = vm.host.js_sab.as_mut() else {
            let v = vm.string(b"timed-out");
            return ret1(vm, a, v);
        };
        let Some(ent) = reg.waiters.get(&wid) else {
            let v = vm.string(b"timed-out");
            return ret1(vm, a, v);
        };
        let woken = ent.waiter.0.lock().map(|g| *g).unwrap_or(false);
        let expired = ent.deadline.is_some_and(|d| Instant::now() >= d);
        if woken {
            reg.waiters.remove(&wid);
            b"ok".as_slice()
        } else if expired {
            if let Some(ent) = reg.waiters.remove(&wid)
                && let Ok(mut st) = ent.sab.state.lock()
                && let Some(q) = st.waiters.get_mut(&ent.off)
            {
                q.retain(|w| !Arc::ptr_eq(w, &ent.waiter));
            }
            b"timed-out".as_slice()
        } else {
            b"pending".as_slice()
        }
    };
    let v = vm.string(status);
    ret1(vm, a, v)
}
