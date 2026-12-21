//! Zero-dependency RFC 8536 TZif v2/v3 timezone lookup backed by `/usr/share/zoneinfo`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

use crate::heap::table::Grow;
use crate::value::Value;
use crate::vm::{Args, N, Vm};

const ZONEINFO: &str = "/usr/share/zoneinfo";
const HEADER_LEN: usize = 44;
const SECS_PER_DAY: i64 = 86_400;

#[derive(Clone)]
struct PosixRule {
    month: u8,
    week: u8,
    weekday: u8,
    time_sec: i64,
}

#[derive(Clone)]
struct PosixTz {
    std_off: i32,
    dst: Option<(i32, PosixRule, PosixRule)>,
}

#[derive(Clone)]
struct TzData {
    transitions: Vec<i64>,
    offsets: Vec<i32>,
    initial: i32,
    posix: Option<PosixTz>,
}

thread_local! {
    static TZ_CACHE: RefCell<HashMap<String, Option<TzData>>> = RefCell::new(HashMap::new());
}

fn be_u32(b: &[u8], off: usize) -> Option<usize> {
    let s: [u8; 4] = b.get(off..off + 4)?.try_into().ok()?;
    Some(u32::from_be_bytes(s) as usize)
}

fn be_i32(b: &[u8], off: usize) -> Option<i32> {
    let s: [u8; 4] = b.get(off..off + 4)?.try_into().ok()?;
    Some(i32::from_be_bytes(s))
}

fn be_i64(b: &[u8], off: usize) -> Option<i64> {
    let s: [u8; 8] = b.get(off..off + 8)?.try_into().ok()?;
    Some(i64::from_be_bytes(s))
}

fn parse_header(b: &[u8], off: usize) -> Option<(u8, [usize; 6])> {
    if b.get(off..off + 4)? != b"TZif" {
        return None;
    }
    let ver = *b.get(off + 4)?;
    let counts = [
        be_u32(b, off + 20)?, // isutcnt
        be_u32(b, off + 24)?, // isstdcnt
        be_u32(b, off + 28)?, // leapcnt
        be_u32(b, off + 32)?, // timecnt
        be_u32(b, off + 36)?, // typecnt
        be_u32(b, off + 40)?, // charcnt
    ];
    Some((ver, counts))
}

fn skip_abbr(s: &[u8], i: &mut usize) -> bool {
    if s.get(*i) == Some(&b'<') {
        *i += 1;
        while *i < s.len() && s[*i] != b'>' {
            *i += 1;
        }
        if *i < s.len() {
            *i += 1;
            return true;
        }
        return false;
    }
    let start = *i;
    while *i < s.len() && s[*i].is_ascii_alphabetic() {
        *i += 1;
    }
    *i > start
}

fn parse_int(s: &[u8], i: &mut usize) -> Option<i64> {
    let neg = match s.get(*i) {
        Some(b'-') => { *i += 1; true }
        Some(b'+') => { *i += 1; false }
        _ => false,
    };
    let start = *i;
    let mut v = 0i64;
    while *i < s.len() && s[*i].is_ascii_digit() {
        v = v.checked_mul(10)?.checked_add((s[*i] - b'0') as i64)?;
        *i += 1;
    }
    if *i == start {
        return None;
    }
    Some(if neg { -v } else { v })
}

fn parse_hms(s: &[u8], i: &mut usize) -> Option<i64> {
    let h = parse_int(s, i)?;
    let sign = if h < 0 { -1 } else { 1 };
    let mut total = h.abs() * 3600;
    if s.get(*i) == Some(&b':') {
        *i += 1;
        total += parse_int(s, i)?.abs() * 60;
        if s.get(*i) == Some(&b':') {
            *i += 1;
            total += parse_int(s, i)?.abs();
        }
    }
    Some(sign * total)
}

fn parse_rule(s: &[u8], i: &mut usize) -> Option<PosixRule> {
    if s.get(*i) != Some(&b'M') {
        return None;
    }
    *i += 1;
    let month = u8::try_from(parse_int(s, i)?).ok()?;
    if s.get(*i) != Some(&b'.') { return None; }
    *i += 1;
    let week = u8::try_from(parse_int(s, i)?).ok()?;
    if s.get(*i) != Some(&b'.') { return None; }
    *i += 1;
    let weekday = u8::try_from(parse_int(s, i)?).ok()?;
    let time_sec = if s.get(*i) == Some(&b'/') {
        *i += 1;
        parse_hms(s, i)?
    } else {
        7200
    };
    Some(PosixRule { month, week, weekday, time_sec })
}

fn parse_posix(raw: &[u8]) -> Option<PosixTz> {
    let mut i = 0;
    if !skip_abbr(raw, &mut i) { return None; }
    let std_off = -i32::try_from(parse_hms(raw, &mut i)?).ok()?;
    if i >= raw.len() {
        return Some(PosixTz { std_off, dst: None });
    }
    if !skip_abbr(raw, &mut i) {
        return Some(PosixTz { std_off, dst: None });
    }
    let dst_off = if i < raw.len() && raw[i] != b',' {
        -i32::try_from(parse_hms(raw, &mut i)?).ok()?
    } else {
        std_off + 3600
    };
    if raw.get(i) != Some(&b',') {
        return Some(PosixTz { std_off, dst: None });
    }
    i += 1;
    let start = parse_rule(raw, &mut i)?;
    if raw.get(i) != Some(&b',') {
        return Some(PosixTz { std_off, dst: None });
    }
    i += 1;
    let end = parse_rule(raw, &mut i)?;
    Some(PosixTz { std_off, dst: Some((dst_off, start, end)) })
}

fn parse_tzif(data: &[u8]) -> Option<TzData> {
    let (ver, [isut1, isstd1, leap1, time1, type1, char1]) = parse_header(data, 0)?;
    if ver != b'2' && ver != b'3' && ver != b'4' {
        return None;
    }
    let v1_body = time1 * 5 + type1 * 6 + char1 + leap1 * 8 + isstd1 + isut1;
    let h2 = HEADER_LEN + v1_body;
    let (_, [isut2, isstd2, leap2, time2, type2, char2]) = parse_header(data, h2)?;
    let mut p = h2 + HEADER_LEN;
    let mut transitions = Vec::with_capacity(time2);
    for _ in 0..time2 {
        transitions.push(be_i64(data, p)?);
        p += 8;
    }
    let type_idx = data.get(p..p + time2)?;
    p += time2;
    let mut tt_offs = Vec::with_capacity(type2);
    for _ in 0..type2 {
        tt_offs.push(be_i32(data, p)?);
        p += 6;
    }
    let initial = *tt_offs.first()?;
    let mut offsets = Vec::with_capacity(time2);
    for &idx in type_idx {
        offsets.push(*tt_offs.get(idx as usize)?);
    }
    p += char2 + leap2 * 12 + isstd2 + isut2;
    let posix = data.get(p..).and_then(|tail| {
        let s = tail.strip_prefix(b"\n")?;
        let end = s.iter().position(|&c| c == b'\n')?;
        parse_posix(&s[..end])
    });
    Some(TzData { transitions, offsets, initial, posix })
}

fn valid_tz_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains("..")
        && !name.contains('\0')
        && !name.contains('\\')
}

fn load_tz(name: &str) -> Option<TzData> {
    if !valid_tz_name(name) {
        return None;
    }
    TZ_CACHE.with(|cache| {
        if let Some(hit) = cache.borrow().get(name) {
            return hit.clone();
        }
        let path = Path::new(ZONEINFO).join(name);
        let parsed = std::fs::read(path).ok().and_then(|bytes| parse_tzif(&bytes));
        let mut cache = cache.borrow_mut();
        if cache.len() >= 256 {
            cache.clear();
        }
        cache.insert(name.to_string(), parsed.clone());
        parsed
    })
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = i64::from(m) + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn year_from_days(days: i64) -> i64 {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = mp + if mp < 10 { 3 } else { -9 };
    y + i64::from(m <= 2)
}

fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i64, m: u8) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if is_leap(y) { 29 } else { 28 },
        _ => 30,
    }
}

fn rule_utc_sec(y: i64, r: &PosixRule, prior_off: i32) -> i64 {
    let first_day = days_from_civil(y, u32::from(r.month), 1);
    let first_dow = (first_day + 4).rem_euclid(7) as u8;
    let delta = (i32::from(r.weekday) - i32::from(first_dow)).rem_euclid(7) as u32;
    let mut day = 1 + delta + u32::from(r.week.saturating_sub(1)) * 7;
    let dim = days_in_month(y, r.month);
    if day > dim {
        day -= 7;
    }
    days_from_civil(y, u32::from(r.month), day) * SECS_PER_DAY + r.time_sec - i64::from(prior_off)
}

impl PosixTz {
    fn offset_at(&self, t: i64) -> i32 {
        let Some((dst_off, start, end)) = &self.dst else {
            return self.std_off;
        };
        let y = year_from_days(t.div_euclid(SECS_PER_DAY));
        let s = rule_utc_sec(y, start, self.std_off);
        let e = rule_utc_sec(y, end, *dst_off);
        let in_dst = if s < e { t >= s && t < e } else { t >= s || t < e };
        if in_dst { *dst_off } else { self.std_off }
    }
}

impl TzData {
    fn offset_at(&self, t: i64) -> i32 {
        if let Some(&last) = self.transitions.last()
            && t >= last
            && let Some(posix) = &self.posix
        {
            return posix.offset_at(t);
        }
        let idx = self.transitions.partition_point(|&tr| tr <= t);
        if idx == 0 { self.initial } else { self.offsets[idx - 1] }
    }

    fn possible_offsets(&self, local_sec: i64) -> Vec<i32> {
        let mut cands = Vec::with_capacity(4);
        for d in [-SECS_PER_DAY, 0, SECS_PER_DAY] {
            let off = self.offset_at(local_sec + d);
            if !cands.contains(&off) {
                cands.push(off);
            }
        }
        let lo = self.transitions.partition_point(|&tr| tr < local_sec - SECS_PER_DAY);
        let hi = self.transitions.partition_point(|&tr| tr <= local_sec + SECS_PER_DAY);
        for idx in lo..hi {
            let off = self.offsets[idx];
            if !cands.contains(&off) {
                cands.push(off);
            }
        }
        let mut out: Vec<i32> = cands
            .into_iter()
            .filter(|&off| self.offset_at(local_sec - i64::from(off)) == off)
            .collect();
        // Sort descending by offset == ascending by instant (local_sec - off).
        out.sort_unstable_by(|a, b| b.cmp(a));
        out
    }

    fn transition(&self, epoch_sec: i64, dir: i64) -> Option<i64> {
        if dir > 0 {
            let start = self.transitions.partition_point(|&tr| tr <= epoch_sec);
            for &tr in &self.transitions[start..] {
                if self.offset_at(tr) != self.offset_at(tr - 1) {
                    return Some(tr);
                }
            }
            let posix = self.posix.as_ref()?;
            let (dst_off, sr, er) = posix.dst.as_ref()?;
            let base = self.transitions.last().copied().unwrap_or(epoch_sec).max(epoch_sec);
            let y0 = year_from_days(base.div_euclid(SECS_PER_DAY));
            let mut next = None;
            for y in y0..=y0 + 1 {
                for tr in [rule_utc_sec(y, sr, posix.std_off), rule_utc_sec(y, er, *dst_off)] {
                    if tr > epoch_sec && next.is_none_or(|n| tr < n) {
                        next = Some(tr);
                    }
                }
            }
            next
        } else if dir < 0 {
            let end = self.transitions.partition_point(|&tr| tr < epoch_sec);
            if let Some(posix) = &self.posix
                && let Some((dst_off, sr, er)) = &posix.dst
                && let Some(&last) = self.transitions.last()
                && epoch_sec > last
            {
                let y0 = year_from_days(epoch_sec.div_euclid(SECS_PER_DAY));
                let mut prev = None;
                for y in y0 - 1..=y0 {
                    for tr in [rule_utc_sec(y, sr, posix.std_off), rule_utc_sec(y, er, *dst_off)] {
                        if tr < epoch_sec && tr > last && prev.is_none_or(|p| tr > p) {
                            prev = Some(tr);
                        }
                    }
                }
                if prev.is_some() {
                    return prev;
                }
            }
            for &tr in self.transitions[..end].iter().rev() {
                if self.offset_at(tr) != self.offset_at(tr - 1) {
                    return Some(tr);
                }
            }
            None
        } else {
            None
        }
    }
}

fn str_arg(vm: &Vm, a: Args, i: usize) -> Option<String> {
    vm.str_bytes(vm.arg(a, i)).map(|b| String::from_utf8_lossy(b).into_owned())
}

fn i64_arg(vm: &Vm, a: Args, i: usize) -> i64 {
    match Vm::number(vm.arg(a, i)) {
        Some(N::I(n)) => n,
        Some(N::F(f)) if f.is_finite() => f.clamp(i64::MIN as f64, i64::MAX as f64) as i64,
        _ => 0,
    }
}

pub(super) fn js_tz_offset_sec(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let Some(name) = str_arg(vm, a, 0) else { return Ok(vm.ret(a, &[Value::NIL])) };
    let sec = i64_arg(vm, a, 1);
    let out = load_tz(&name).map_or(Value::NIL, |tz| Value::int(i64::from(tz.offset_at(sec))));
    Ok(vm.ret(a, &[out]))
}

pub(super) fn js_tz_possible_offsets(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let t = vm.new_table(2, 0);
    if let Some(name) = str_arg(vm, a, 0)
        && let Some(tz) = load_tz(&name)
    {
        let local_sec = i64_arg(vm, a, 1);
        for (i, off) in tz.possible_offsets(local_sec).into_iter().enumerate() {
            let _ = vm.raw_set(t, Value::int((i + 1) as i64), Value::int(i64::from(off)), Grow::Create);
        }
    }
    Ok(vm.ret(a, &[t]))
}

pub(super) fn js_tz_transition(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let Some(name) = str_arg(vm, a, 0) else { return Ok(vm.ret(a, &[Value::NIL])) };
    let sec = i64_arg(vm, a, 1);
    let dir = i64_arg(vm, a, 2);
    let out = load_tz(&name)
        .and_then(|tz| tz.transition(sec, dir))
        .map_or(Value::NIL, Value::int);
    Ok(vm.ret(a, &[out]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monrovia_historical_offset() {
        let tz = load_tz("Africa/Monrovia").expect("Africa/Monrovia");
        assert_eq!(tz.offset_at(0), -2670);
        assert_eq!(tz.offset_at(94_694_400), 0);
    }

    #[test]
    fn vancouver_dst_possible_offsets() {
        let tz = load_tz("America/Vancouver").expect("America/Vancouver");
        // 2024-11-03T01:30:00 local (fall-back ambiguous): PDT (-7h) then PST (-8h)
        let fb = days_from_civil(2024, 11, 3) * SECS_PER_DAY + 5400;
        assert_eq!(tz.possible_offsets(fb), vec![-25_200, -28_800]);
        // 2024-03-10T02:30:00 local (spring-forward gap): empty
        let sf = days_from_civil(2024, 3, 10) * SECS_PER_DAY + 9000;
        assert_eq!(tz.possible_offsets(sf), Vec::<i32>::new());
    }

    #[test]
    fn apia_transition_skip() {
        let tz = load_tz("Pacific/Apia").expect("Pacific/Apia");
        let before = days_from_civil(2011, 12, 29) * SECS_PER_DAY;
        let tr = tz.transition(before, 1).expect("next transition");
        assert_eq!(tr, days_from_civil(2011, 12, 30) * SECS_PER_DAY + 36_000);
    }
}
