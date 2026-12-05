//! Parses the start, resume and status command line.

use super::*;
use std::env;

pub(super) fn parse_args() -> CommandLine {
    let mut args = env::args().skip(1);
    let command = args.next().unwrap_or_default();
    let mut report = None;
    let mut checkpoint = None;
    let mut change_kind = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--initial-report" => report = Some(required_arg(&mut args, "--initial-report")),
            "--checkpoint" => checkpoint = Some(required_arg(&mut args, "--checkpoint")),
            "--change-kind" => {
                change_kind = Some(match required_arg(&mut args, "--change-kind").as_str() {
                    "semantic-neutral-metadata-or-dispatch" => {
                        ChangeKind::SemanticNeutralMetadataOrDispatch
                    }
                    "layout" => ChangeKind::Layout,
                    value => usage(&format!("unknown change kind: {value}")),
                })
            }
            "--help" | "-h" => usage(""),
            _ => usage(&format!("unknown argument: {arg}")),
        }
    }
    match command.as_str() {
        "start" => CommandLine::Start {
            report: report
                .unwrap_or_else(|| usage("start requires --initial-report"))
                .into(),
            checkpoint: checkpoint
                .unwrap_or_else(|| usage("start requires --checkpoint"))
                .into(),
            change_kind: change_kind.unwrap_or_else(|| usage("start requires --change-kind")),
        },
        "resume" => CommandLine::Resume {
            checkpoint: checkpoint
                .unwrap_or_else(|| usage("resume requires --checkpoint"))
                .into(),
        },
        "status" => CommandLine::Status {
            checkpoint: checkpoint
                .unwrap_or_else(|| usage("status requires --checkpoint"))
                .into(),
        },
        _ => usage("expected start, resume, or status"),
    }
}

pub(super) fn required_arg(args: &mut impl Iterator<Item = String>, option: &str) -> String {
    args.next()
        .unwrap_or_else(|| usage(&format!("missing value for {option}")))
}

pub(super) fn usage(message: &str) -> ! {
    eprintln!(
        "{message}\nusage:\n  task61-fixed-work-guard start --initial-report REPORT --checkpoint STATE --change-kind semantic-neutral-metadata-or-dispatch|layout\n  task61-fixed-work-guard resume --checkpoint STATE  # run only needed fixture top-ups\n  task61-fixed-work-guard status --checkpoint STATE"
    );
    std::process::exit(2)
}
