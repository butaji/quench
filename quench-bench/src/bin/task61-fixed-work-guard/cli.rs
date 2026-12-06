//! Parses the start, resume and status command line.

use super::*;
use std::env;

/// The exit status of a command line the tool refuses.
const USAGE_EXIT_CODE: i32 = 2;

/// The option values given on the command line, before the command decides which it needs.
struct Options {
    report: Option<String>,
    checkpoint: Option<String>,
    change_kind: Option<ChangeKind>,
}

pub(super) fn parse_args() -> CommandLine {
    let mut args = env::args().skip(1);
    let command = args.next().unwrap_or_default();
    command_line(&command, parse_options(&mut args))
}

fn parse_options(args: &mut impl Iterator<Item = String>) -> Options {
    let mut options = Options {
        report: None,
        checkpoint: None,
        change_kind: None,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--initial-report" => options.report = Some(required_arg(args, "--initial-report")),
            "--checkpoint" => options.checkpoint = Some(required_arg(args, "--checkpoint")),
            "--change-kind" => {
                options.change_kind = Some(parse_change_kind(&required_arg(args, "--change-kind")))
            }
            "--help" | "-h" => usage(""),
            _ => usage(&format!("unknown argument: {arg}")),
        }
    }
    options
}

fn parse_change_kind(value: &str) -> ChangeKind {
    match value {
        "semantic-neutral-metadata-or-dispatch" => ChangeKind::SemanticNeutralMetadataOrDispatch,
        "layout" => ChangeKind::Layout,
        value => usage(&format!("unknown change kind: {value}")),
    }
}

fn command_line(command: &str, options: Options) -> CommandLine {
    match command {
        "start" => CommandLine::Start {
            report: options
                .report
                .unwrap_or_else(|| usage("start requires --initial-report"))
                .into(),
            checkpoint: options
                .checkpoint
                .unwrap_or_else(|| usage("start requires --checkpoint"))
                .into(),
            change_kind: options
                .change_kind
                .unwrap_or_else(|| usage("start requires --change-kind")),
        },
        "resume" => CommandLine::Resume {
            checkpoint: options
                .checkpoint
                .unwrap_or_else(|| usage("resume requires --checkpoint"))
                .into(),
        },
        "status" => CommandLine::Status {
            checkpoint: options
                .checkpoint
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
    std::process::exit(USAGE_EXIT_CODE)
}
