//! Correctness checks of a served framework (routes, headers, bodies) and of load-generator output.

use super::*;
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path};

pub(super) fn validate(suite: &Path, dir: &Path) -> BTreeMap<String, String> {
    let mut checks = BTreeMap::new();
    for (name, path, expected) in [
        ("ping", "/", "Hi"),
        ("query", "/id/1?name=bun", "1 bun"),
        ("query-dynamic", "/id/42?other=x&name=alice", "42 alice"),
        ("body", "/json", ""),
        ("video", "/video", ""),
    ] {
        let check = (|| -> Result<()> {
            let headers = dir.join(format!("{name}.headers"));
            let body = dir.join(format!("{name}.body"));
            curl(suite, path, name == "body", &headers, &body)?;
            let h = fs::read_to_string(headers)?.to_ascii_lowercase();
            let content_type = match name {
                "body" => "application/json",
                "video" => "video/mp4",
                _ => "text/plain",
            };
            if !h.contains(&format!("content-type: {content_type}")) {
                return Err(format!("wrong content type: {name}").into());
            }
            if name.starts_with("query") && !h.contains("x-powered-by: benchmark") {
                return Err("missing query header".into());
            }
            match name {
                "body" => {
                    let actual: Value = serde_json::from_slice(&fs::read(&body)?)?;
                    let expected: Value =
                        serde_json::from_slice(&fs::read(suite.join("scripts/body.json"))?)?;
                    if actual != expected {
                        return Err("JSON round-trip mismatch".into());
                    }
                }
                "video" => {
                    let source = suite.join("public/kyuukurarin.mp4");
                    let actual = hash(&body)?;
                    let expected = hash(&source)?;
                    let size = fs::metadata(&body)?.len();
                    fs::remove_file(body)?;
                    if actual != expected {
                        return Err(format!("streamed video mismatch: received {size} bytes, hash {actual}, expected {expected}").into());
                    }
                }
                _ => {
                    if fs::read_to_string(body)? != expected {
                        return Err(format!("body mismatch: {name}").into());
                    }
                }
            }
            Ok(())
        })();
        checks.insert(
            name.into(),
            match check {
                Ok(()) => "passed".into(),
                Err(e) => e.to_string(),
            },
        );
    }
    checks
}
pub(super) fn validate_load(result: &Value) -> Result<()> {
    let stats = &result["result"];
    let rps = stats["rps"]["mean"].as_f64().ok_or("missing throughput")?;
    if !rps.is_finite()
        || rps <= 0.
        || stats["req2xx"].as_u64().ok_or("missing success count")? == 0
    {
        return Err("no successful requests".into());
    }
    if let Some(errors) = stats.get("errors") {
        let empty = match errors {
            Value::Null => true,
            Value::Number(n) => n.as_u64() == Some(0),
            Value::Array(a) => a.is_empty(),
            Value::Object(o) => o.is_empty(),
            _ => false,
        };
        if !empty {
            return Err("load generator reported errors".into());
        }
    }
    for key in ["req1xx", "req3xx", "req4xx", "req5xx", "others"] {
        if stats[key].as_u64().ok_or("missing status count")? != 0 {
            return Err(format!("non-successful request count: {key}").into());
        }
    }
    Ok(())
}
