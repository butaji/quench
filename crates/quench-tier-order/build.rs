use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

const MODES: [&str; 5] = ["no-jit", "default", "b-jit", "u-jit", "aot"];

struct Bench {
    name: String,
    interp: u64,
    bjit: u64,
    ujit: u64,
    default: u64,
    aot: Option<u64>,
}

impl Bench {
    fn broken_links(&self) -> Vec<&'static str> {
        let mut links = Vec::new();
        if self.bjit > self.interp {
            links.push("b-jit > no-jit");
        }
        if self.ujit > self.bjit {
            links.push("u-jit > b-jit");
        }
        if self.default > self.interp.min(self.bjit).min(self.ujit) {
            links.push("default > min(no-jit, b-jit, u-jit)");
        }
        if self.aot.is_some_and(|aot| aot > self.ujit) {
            links.push("aot > u-jit");
        }
        links
    }
}

fn cost(ir: u64) -> String {
    format!("quench_rows::cost::Ir::measured({ir})")
}

fn main() {
    let baseline = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../tools/ir-gate.baseline");
    println!("cargo:rerun-if-changed={}", baseline.display());
    let text = fs::read_to_string(&baseline).unwrap();

    let mut modes: BTreeMap<&str, BTreeMap<&str, u64>> = BTreeMap::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [bench, mode, ir] = fields.as_slice() else { continue };
        if MODES.contains(mode) {
            modes.entry(bench).or_default().insert(mode, ir.parse().unwrap());
        }
    }

    let benches: Vec<Bench> = modes
        .iter()
        .filter_map(|(name, ir)| {
            Some(Bench {
                name: name.to_string(),
                interp: *ir.get("no-jit")?,
                bjit: *ir.get("b-jit")?,
                ujit: *ir.get("u-jit")?,
                default: *ir.get("default")?,
                aot: ir.get("aot").copied(),
            })
        })
        .collect();

    let mut out = String::from("pub const MEASURED: &[quench_rows::cost::Measured] = &[\n");
    for b in &benches {
        let aot = b.aot.map_or_else(|| "None".to_string(), |a| format!("Some({})", cost(a)));
        writeln!(
            out,
            "    quench_rows::cost::Measured {{ bench: \"{}\", interp: {}, bjit: {}, ujit: {}, aot: {aot}, default: {} }},",
            b.name,
            cost(b.interp),
            cost(b.bjit),
            cost(b.ujit),
            cost(b.default),
        )
        .unwrap();
    }
    out.push_str("];\n");
    for (i, b) in benches.iter().enumerate() {
        writeln!(
            out,
            "const _: () = assert!(quench_rows::cost::order_holds(&MEASURED[{i}]), \"tier order: {}: {}\");",
            b.name,
            b.broken_links().join(", "),
        )
        .unwrap();
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    fs::write(out_dir.join("measured.rs"), out).unwrap();
}
