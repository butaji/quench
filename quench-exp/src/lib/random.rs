//! Lua 5.4's generator (xoshiro256**) with lmathlib.c's seeding and projection, so a seeded
//! sequence matches lua5.4 bit for bit. The state is per thread; the interpreter is single-threaded.

use super::args::{arg_error, int_arg, int_opt};
use crate::value::Value;
use crate::vm::{Args, Vm};
use std::cell::Cell;
use std::time::{SystemTime, UNIX_EPOCH};

type Res = Result<usize, Value>;
type State = [u64; 4];

const STATE_WORDS: usize = 4;
/// The second state word of every seed (`state[1] = 0xff` in lmathlib.c).
const SEED_SALT: u64 = 0xff;
/// Rounds run after seeding, to spread the seed over the state.
const SEED_DISCARD: usize = 16;
/// xoshiro256** output and state steps.
const OUT_MUL_FIRST: u64 = 5;
const OUT_ROT: u32 = 7;
const OUT_MUL_LAST: u64 = 9;
const STATE_SHIFT: u32 = 17;
const STATE_ROT: u32 = 45;
/// A float takes the top bits of a word: its 53-bit mantissa.
const FLOAT_SHIFT: u32 = 11;
const FLOAT_UNIT: f64 = 1.0 / (1u64 << 53) as f64;

thread_local! {
    static STATE: Cell<State> = const { Cell::new([0; STATE_WORDS]) };
}

/// One xoshiro256** step: the output word, and the state advanced in place.
fn advance(s: &mut State) -> u64 {
    let out = s[1].wrapping_mul(OUT_MUL_FIRST).rotate_left(OUT_ROT).wrapping_mul(OUT_MUL_LAST);
    let t = s[1] << STATE_SHIFT;
    s[2] ^= s[0];
    s[3] ^= s[1];
    s[1] ^= s[2];
    s[0] ^= s[3];
    s[2] ^= t;
    s[3] = s[3].rotate_left(STATE_ROT);
    out
}

fn next_word() -> u64 {
    STATE.with(|cell| {
        let mut s = cell.get();
        let out = advance(&mut s);
        cell.set(s);
        out
    })
}

fn set_seed(n1: u64, n2: u64) {
    let mut s: State = [n1, SEED_SALT, n2, 0];
    for _ in 0..SEED_DISCARD {
        advance(&mut s);
    }
    STATE.with(|cell| cell.set(s));
}

/// Seeds from the wall clock and the process id, at startup and on a bare `randomseed()`.
pub fn seed_from_clock() {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    set_seed(nanos, u64::from(std::process::id()));
}

/// The smallest all-ones mask covering `n` (`n` with every bit below its top bit set).
fn smear(n: u64) -> u64 {
    let mut lim = n;
    let mut shift = 1;
    while shift < u64::BITS {
        lim |= lim >> shift;
        shift <<= 1;
    }
    lim
}

/// Projects the random word `ran` into `[0, n]` without bias (lmathlib.c's `project`).
fn project(mut ran: u64, n: u64) -> u64 {
    if n & n.wrapping_add(1) == 0 {
        return ran & n;
    }
    let lim = smear(n);
    loop {
        ran &= lim;
        if ran <= n {
            return ran;
        }
        ran = next_word();
    }
}

fn unit_float(word: u64) -> f64 {
    (word >> FLOAT_SHIFT) as f64 * FLOAT_UNIT
}

pub fn random(vm: &mut Vm, a: Args) -> Res {
    let word = next_word();
    let (low, up) = match a.n {
        0 => return Ok(vm.ret(a, &[Value::float(unit_float(word))])),
        1 => {
            let up = int_arg(vm, a, 0, "math.random")?;
            if up == 0 {
                let v = vm.int(word as i64);
                return Ok(vm.ret(a, &[v]));
            }
            (1, up)
        }
        2 => (int_arg(vm, a, 0, "math.random")?, int_arg(vm, a, 1, "math.random")?),
        _ => return Err(vm.error_at("wrong number of arguments")),
    };
    if low > up {
        return Err(arg_error(vm, 0, "math.random", "interval is empty"));
    }
    let p = project(word, (up as u64).wrapping_sub(low as u64));
    let v = vm.int(p.wrapping_add(low as u64) as i64);
    Ok(vm.ret(a, &[v]))
}

/// `math.randomseed([x [, y]])`: reseeds, and returns the two seed integers.
pub fn randomseed(vm: &mut Vm, a: Args) -> Res {
    if a.n == 0 {
        seed_from_clock();
        return Ok(0);
    }
    let n1 = int_arg(vm, a, 0, "math.randomseed")?;
    let n2 = int_opt(vm, a, 1, "math.randomseed", 0)?;
    set_seed(n1 as u64, n2 as u64);
    let (v1, v2) = (vm.int(n1), vm.int(n2));
    Ok(vm.ret(a, &[v1, v2]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lua5.4 5.4.6: `math.randomseed(42); print(math.random(1,100), math.random(1,100))`.
    #[test]
    fn seeded_sequence_matches_lua54() {
        set_seed(42, 0);
        let first = project(next_word(), 99) + 1;
        let second = project(next_word(), 99) + 1;
        assert_eq!((first, second), (50, 76));
    }

    #[test]
    fn projection_stays_in_range() {
        set_seed(7, 0);
        for _ in 0..1000 {
            assert!(project(next_word(), 6) <= 6);
        }
        assert_eq!(project(0xFFFF, 0), 0);
    }
}
