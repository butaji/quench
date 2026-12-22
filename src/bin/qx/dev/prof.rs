//! `qx prof CMD ARGS...`: runs the qx command `CMD ARGS...` with the kernel counting, in every run on
//! this thread, the instructions each QC function ran and its entries; then prints the total and the
//! top functions by instructions (functions of one name summed), with instructions per entry.
//! `qx prof -n N CMD ARGS...` stops each run after N instructions, for a run that does not end.

/// Functions shown.
const TOP: usize = 40;

pub fn command(args: &[String], run: fn(&[String]) -> Result<(), String>) -> Result<(), String> {
    let (limit, args) = match args {
        [n, l, rest @ ..] if n == "-n" => (l.parse().map_err(|_| format!("qx prof: bad limit {l}"))?, rest),
        _ => (u64::MAX, args),
    };
    if args.is_empty() {
        return Err("usage: qx prof [-n N] CMD ARGS...".into());
    }
    let (result, counts) = ql::kernel::counting(limit, || run(args));
    let mut sums: Vec<(String, u64, u64)> = Vec::new();
    for (n, i, e) in counts {
        match sums.iter_mut().find(|s| s.0 == *n) { Some(s) => { s.1 += i; s.2 += e } None => sums.push((n.to_string(), i, e)) }
    }
    sums.sort_by(|a, b| b.1.cmp(&a.1));
    let total: u64 = sums.iter().map(|s| s.1).sum();
    eprintln!("total {total} instructions in {} functions", sums.len());
    eprintln!("{:>14} {:>6} {:>12} {:>8}  function", "instructions", "%", "entries", "per");
    for (n, i, e) in sums.iter().take(TOP) {
        eprintln!("{i:>14} {:>6.2} {e:>12} {:>8}  {n}", 100.0 * *i as f64 / total.max(1) as f64, i / (*e).max(1));
    }
    result
}
