//! The peer bars of `--profile-check`: the whole-run Ir lua5.4 and luajit measured for the bench
//! being checked (`quench-bench/lua/primitives/peer-costs.json`, written by `tools/peer-costs.py`),
//! and the bar Quench is held to. Read from the file and reported; no decision reads them.

use std::path::Path;

use serde_json::Value;

/// The peer costs, relative to the bench's directory (`quench-bench/lua/awfy`).
const PEER_COSTS: &str = "../primitives/peer-costs.json";
/// The peers whose whole-run Ir is reported, in order.
const PEERS: [&str; 2] = ["lua5.4", "luajit"];
/// The peer the bar is set against: Quench's whole-run Ir should stay within `BAR` times its Ir.
const BAR_PEER: &str = "lua5.4";
/// The bar's factor.
const BAR: u64 = 2;

/// Prints the measured peer Ir of `script` at `args` and the bar, or a note when the file has no
/// entry for that bench and configuration.
pub fn print_bars(script: &str, args: &[String]) {
    let path = Path::new(script);
    let (Some(bench), Some(dir)) = (path.file_stem().and_then(|s| s.to_str()), path.parent()) else { return };
    let config = args.join(" ");
    println!("peer bars: whole-run Ir at `{config}` (measured, tools/peer-costs.py)");
    let Some(costs) = std::fs::read_to_string(dir.join(PEER_COSTS)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else {
        println!("  no {PEER_COSTS} next to the bench");
        return;
    };
    let irs = peer_irs(&costs, bench, &config);
    if irs.is_empty() {
        println!("  no measured peer entry for {bench} at `{config}`");
    }
    for (peer, ir) in &irs {
        println!("  {peer:<8} {ir:>12}");
    }
    if let Some((_, ir)) = irs.iter().find(|(peer, _)| *peer == BAR_PEER) {
        println!("  bar: {BAR} x {BAR_PEER} = {}", BAR * ir);
    }
}

/// The measured whole-run Ir of each peer of `PEERS` for `bench` at `config`.
#[must_use]
pub fn peer_irs(costs: &Value, bench: &str, config: &str) -> Vec<(&'static str, u64)> {
    PEERS
        .iter()
        .filter_map(|&peer| {
            let ir = costs.pointer(&format!("/benches/{bench}/{config}/peers/{peer}/Ir"))?.as_u64()?;
            Some((peer, ir))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_each_peer_of_a_bench_configuration() {
        let costs: Value = serde_json::from_str(
            r#"{"benches":{"sieve":{"1 1 1":{"peers":{"lua5.4":{"Ir":4458625},"luajit":{"Ir":3063028}}}}}}"#,
        )
        .expect("valid json");
        assert_eq!(peer_irs(&costs, "sieve", "1 1 1"), vec![("lua5.4", 4458625), ("luajit", 3063028)]);
        assert!(peer_irs(&costs, "sieve", "1 20 1").is_empty());
        assert!(peer_irs(&costs, "towers", "1 1 1").is_empty());
    }
}
