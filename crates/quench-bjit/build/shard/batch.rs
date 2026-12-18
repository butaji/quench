use super::{Shard, unoptimized_args};
use super::super::{
    discovery_batch, run_yielding, CALL_ROWS_VAR, EnvFile, GeneratedFiles, INSTANCES_VAR,
    Pass, SOURCE, shard_command,
};
use std::{fs, path::Path};

pub(super) fn can_pair(left: &Shard<'_>, right: &Shard<'_>) -> bool {
    left.pair_domain()
        && left.layout == right.layout
        && left.base == right.base
        && left.suffix == right.suffix
        && left.invocation == right.invocation
        && left.envs[0].0 == INSTANCES_VAR
        && right.envs[0].0 == INSTANCES_VAR
        && left.envs[1].0 == CALL_ROWS_VAR
        && right.envs[1].0 == CALL_ROWS_VAR
        && left.envs[0].1 != right.envs[0].1
}

pub(super) fn prepare_pair<'a>(left: &'a Shard<'_>, shard: usize, right: &Shard<'_>) -> &'a str {
    left.selected_key().unwrap_or_else(|| {
        left.discovered.get_or_init(|| {
            if can_pair(left, right)
                && right.selected_key().is_none()
                && let Some((first, second)) = discover_pair(left, shard, right)
            {
                let _ = right.discovered.set(second);
                return first;
            }
            left.discover(shard)
        })
    })
}

fn discover_pair(left: &Shard<'_>, shard: usize, right: &Shard<'_>) -> Option<(String, String)> {
    let first = fs::read_to_string(&left.envs[0].1).ok()?;
    let second = fs::read_to_string(&right.envs[0].1).ok()?;
    let (combined, [first_rows, second_rows]) = discovery_batch::combine(&first, &second)?;
    if fs::read(&left.envs[1].1).ok()? != fs::read(&right.envs[1].1).ok()? {
        return None;
    }
    let stem = left.stem.with_file_name(format!(
        "pair_{}_{}",
        left.stem.file_name()?.to_string_lossy(),
        right.stem.file_name()?.to_string_lossy()
    ));
    let source = stem.with_extension("rs");
    let ll = stem.with_extension("ll");
    fs::write(&source, combined).ok()?;
    let envs = [
        EnvFile(INSTANCES_VAR, source.clone()),
        EnvFile(left.envs[1].0, left.envs[1].1.clone()),
    ];
    let status = emit_ir(left, shard, &stem, &ll, &envs);
    let _ = fs::remove_file(&source);
    if !status.success() {
        let _ = fs::remove_file(&ll);
        return None;
    }
    let text = fs::read_to_string(&ll);
    let _ = fs::remove_file(&ll);
    left.invocation.paired_objects(
        right.invocation,
        &text.ok()?,
        &first_rows,
        &second_rows,
    )
}

pub(super) fn emit_ir(
    job: &Shard<'_>,
    shard: usize,
    stem: &Path,
    ll: &Path,
    envs: &GeneratedFiles,
) -> std::process::ExitStatus {
    Pass::IR.run(stem, shard, |permit, peak| {
        let mut command = shard_command();
        command
            .args(unoptimized_args(job.base))
            .args(&job.suffix)
            .args([
                "--emit=llvm-ir",
                "-C",
                "opt-level=0",
                "-C",
                "no-prepopulate-passes",
                "-o",
            ])
            .arg(ll)
            .arg(SOURCE);
        run_yielding(envs, command, peak, permit)
    })
    .status
}
