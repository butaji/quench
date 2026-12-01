//! The Markdown report of a conformance run: its header, the per-engine totals, the quench ratio of
//! each metric, and the areas short of the margin.
use super::*;

/// The report's title line and host and version line.
fn markdown_header(summary: &Value) -> String {
    format!(
        "# {} {} — Quench vs Node vs Bun\n\nhost: {} CPUs, {}; jobs {}; rounds {}; elapsed {:.0}s; excluded {} cases\n\
         versions: quench {} · node {} · bun {}\n\n",
        summary["suite"].as_str().unwrap_or(""),
        summary["mode"].as_str().unwrap_or(""),
        summary["host"]["cpus"],
        summary["host"]["cpu_model"].as_str().unwrap_or(""),
        summary["jobs"],
        summary["rounds"],
        summary["elapsed_s"].as_f64().unwrap_or(0.0),
        summary["excluded_cases"],
        summary["versions"]["quench"].as_str().unwrap_or(""),
        summary["versions"]["node"].as_str().unwrap_or(""),
        summary["versions"]["bun"].as_str().unwrap_or(""),
    )
}

/// The per-engine totals table.
fn markdown_engine_table(summary: &Value, text: &mut String) {
    text.push_str("| engine | cases | passed | timeouts | CPU s | wall s | RSS median MiB | RSS p95 MiB | RSS max MiB |\n|---|---|---|---|---|---|---|---|---|\n");
    for engine in ENGINES {
        let totals = &summary["overall"]["engines"][engine];
        text.push_str(&format!(
            "| {engine} | {} | {} | {} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} |\n",
            totals["cases"],
            totals["passed"],
            totals["timeouts"],
            totals["cpu_s"].as_f64().unwrap_or(0.0),
            totals["wall_s"].as_f64().unwrap_or(0.0),
            totals["rss_median_mib"].as_f64().unwrap_or(0.0),
            totals["rss_p95_mib"].as_f64().unwrap_or(0.0),
            totals["rss_max_mib"].as_f64().unwrap_or(0.0),
        ));
    }
}

/// The quench-ratio table of each metric against the other engines.
fn markdown_ratio_table(summary: &Value, text: &mut String) {
    text.push_str("\nQuench / other (lower is better; a win needs <= 0.80):\n\n| metric | vs node | vs bun |\n|---|---|---|\n");
    for metric in METRICS {
        let ratio = |engine: &str| {
            summary["overall"]["quench_ratio"][format!("{metric}/{engine}")]
                .as_f64()
                .unwrap_or(0.0)
        };
        text.push_str(&format!(
            "| {metric} | {:.2} | {:.2} |\n",
            ratio("node"),
            ratio("bun")
        ));
    }
}

pub(super) fn markdown(summary: &Value) -> String {
    let mut text = markdown_header(summary);
    markdown_engine_table(summary, &mut text);
    markdown_ratio_table(summary, &mut text);
    let losing = summary["areas"]
        .as_object()
        .map(|areas| {
            areas
                .iter()
                .filter(|(_, area)| {
                    area["below_margin"]
                        .as_array()
                        .is_some_and(|l| !l.is_empty())
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    text.push_str(&format!(
        "\nAreas where Quench is not 20% better than every engine on every metric: {} of {}\n\n",
        losing.len(),
        summary["areas"].as_object().map_or(0, |areas| areas.len())
    ));
    text.push_str("| area | cases | short of the margin |\n|---|---|---|\n");
    for (area, value) in losing {
        let reasons = value["below_margin"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("; ");
        text.push_str(&format!(
            "| {area} | {} | {reasons} |\n",
            value["engines"]["quench"]["cases"]
        ));
    }
    text
}
