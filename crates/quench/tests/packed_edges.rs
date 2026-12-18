//! A local reduction and a promoted view must expose the same loop exits.
#![cfg(feature = "source")]

use std::path::Path;
use std::process::Command;

fn check(name: &str, source: &str, expected: impl Fn(i64) -> Vec<i64>) {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, source).unwrap();
    for limit in [0, 1, 15, 16, 17, 65, 4095, 4096, 4097, 4112, 8209] {
        let output = Command::new(env!("CARGO_BIN_EXE_quench"))
            .env_remove("NODE_OPTIONS")
            .arg("--no-jit")
            .arg(&path)
            .arg(limit.to_string())
            .output()
            .unwrap();
        assert!(output.status.success(), "{name} {limit}: {output:?}");
        let values: Vec<i64> = std::str::from_utf8(&output.stdout)
            .unwrap()
            .split_whitespace()
            .map(|word| word.parse().unwrap())
            .collect();
        assert_eq!(values, expected(limit), "{name} {limit}");
    }
}

#[test]
fn counted_window_keeps_the_last_scalar_step_and_nonunit_strides() {
    check(
        "packed-window.lua",
        r#"
        local n = tonumber(arg[1])
        local sum, large, stride = 7, 2147483580, 0
        for i = 1,n do sum = sum + 3 end
        for i = 1,n do large = large + 5 end
        for i = 1,n,2 do stride = stride + 1 end
        print(sum, large, stride)
        "#,
        |n| vec![7 + 3 * n, 2147483580 + 5 * n, (n + 1) / 2],
    );
}

#[test]
fn relational_prefix_preserves_counters_and_widening() {
    check(
        "packed-relation.js",
        r#"
        let n = Number(process.argv[2]);
        let i = 0, j = 1, sum = 7, large = 2147483580;
        for (; i < n; i++) sum += 3;
        for (; j <= n; j++) large += 5;
        let dependent = 0;
        for (let k = 0; k < n; k++) dependent += k;
        console.log(i, j, sum, large, dependent);
        "#,
        |n| vec![n, n + 1, 7 + 3 * n, 2147483580 + 5 * n, n * (n - 1) / 2],
    );
}
