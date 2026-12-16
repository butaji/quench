"""Inventory pinned JetStream tests and import stock no-JIT reports."""
import json
import math
from pathlib import Path
import re
import subprocess

ENGINES = {"Node": "node", "Bun": "bun", "QuickJS": "quickjs"}

# Read the same registered tests and shell selection as cli.js without starting the driver.
REGISTRY = """
const fs = require('fs'), vm = require('vm');
globalThis.print = console.log;
globalThis.JetStreamParamsSource = new Map([['prefetchResources', 'false']]);
for (const file of ['utils/shell-config.js', 'utils/params.js', 'JetStreamDriver.js'])
    vm.runInThisContext(fs.readFileSync(file, 'utf8'), {filename: file});
console.log(vm.runInThisContext('JSON.stringify(BENCHMARKS.map(b => [b.name, benchmarks.includes(b)]))'));
"""


def inventory(bench, checkout):
    source = (bench / "src/jetstream.rs").read_text().split("const FIXTURES:", 1)[1].split("];", 1)[0]
    lane = re.findall(r'^\s*"([^"]+)",', source, re.M)
    if not (checkout / "JetStreamDriver.js").exists():
        return {name: "Quench lane only" for name in lane}
    pin = subprocess.check_output(["git", "rev-parse", "HEAD:quench-bench/jetstream"], cwd=bench.parent, text=True)
    if subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=checkout, text=True) != pin:
        raise ValueError("JetStream checkout does not match repository pin")
    registry = json.loads(subprocess.check_output(["node", "-e", REGISTRY], cwd=checkout))
    result = {name: "Shell default" if enabled else "Optional" for name, enabled in registry}
    for name in lane:
        result[name] = result[name] + " · Quench lane"
    return result


def ratio(a, b):
    if not all(isinstance(x, (int, float)) and math.isfinite(x) and x > 0 for x in (a, b)):
        return None
    return a / b


def results(doc):
    """A jetstream Score is higher-is-better. First-run points are not CLI startup."""
    if doc.get("suite") != "jet-stream3" or doc.get("jit_mode") != "no-jit":
        raise ValueError("expected a JetStream3 --no-jit report")
    if doc.get("jit_diagnostics") or any(k.startswith("jit_wasm_") and v is not None and v is not False
                                         for k, v in doc.items()):
        raise ValueError("diagnostic JIT report is not accepted")
    out = {}
    for fixture, record in doc["fixtures"].items():
        summaries = record["summaries"]
        q = summaries.get("quench", {})
        row = {}
        for label, engine in ENGINES.items():
            rival = summaries.get(engine, {})
            if not q or not rival or engine in record.get("unsupported_engines", {}):
                continue
            row[label] = dict(correct=record["valid"] and record["output_equal"],
                              speed=ratio(q["median_score"], rival["median_score"]),
                              rss=ratio(q["median_max_rss_bytes"], rival["median_max_rss_bytes"]),
                              startup=None)
        out[Path(fixture).name] = row
    return out
