//! Shared selection, inventory validation and reporting for Node compatibility runners.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::case_process::DEFAULT_CASE_TIMEOUT_SECS;
use quench_harness::verdict::Verdict;
use crate::inventory::NodeInventory;
use crate::stages::discover_fixtures;

pub fn run(arguments: impl IntoIterator<Item = String>) -> ExitCode {
    let arguments: Vec<_> = arguments.into_iter().collect();
    let command = std::env::current_exe()
        .ok()
        .and_then(|path| {
            path.file_stem()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "run-compat".into());
    if arguments
        .iter()
        .any(|argument| argument == "--help" || argument == "-h")
    {
        print_help(&command);
        return ExitCode::SUCCESS;
    }
    let options = match Options::parse(arguments.into_iter()) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::from(2);
        }
    };
    run_with_options(options)
}

fn print_help(command: &str) {
    println!("{command}: run Node compatibility cases through the selected development entry");
    println!();
    println!(
        "usage: {command} [--list] [--filter NAME] [--subset] [--quiet] [DIR | --inventory PATH]"
    );
    println!("  --list           enumerate the suite instead of running it");
    println!("  --filter NAME    only run scripts whose name contains NAME");
    println!("  --quiet          skip per-test output, only the summary");
    println!("  --inventory PATH use reviewed case membership; unfrozen lists are diagnostic");
    println!("  --subset         run a filtered inventory subset as diagnostic, never as a gate");
    println!("  DIR              compat suite root (default: crates/quench-node-test/node-tests)");
}

struct Options {
    dir: PathBuf,
    list: bool,
    quiet: bool,
    filter: Option<String>,
    inventory: Option<PathBuf>,
    subset: bool,
}

impl Options {
    fn parse(args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut options = Self {
            dir: PathBuf::from("crates/quench-node-test/node-tests"),
            list: false,
            quiet: false,
            filter: None,
            inventory: None,
            subset: false,
        };
        let mut positional = None;
        let mut args = args;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--list" => options.list = true,
                "--quiet" => options.quiet = true,
                "--subset" => options.subset = true,
                "--filter" => {
                    options.filter = Some(args.next().ok_or("--filter requires a name")?);
                }
                "--inventory" => {
                    if options.inventory.is_some() {
                        return Err("only one inventory may be specified".into());
                    }
                    options.inventory = Some(PathBuf::from(
                        args.next().ok_or("--inventory requires a path")?,
                    ));
                }
                value if value.starts_with('-') => return Err(format!("unknown option {value}")),
                value if positional.is_none() => positional = Some(PathBuf::from(value)),
                _ => return Err("only one directory may be specified".into()),
            }
        }
        options.apply_positional(positional)?;
        options.check_combination()?;
        Ok(options)
    }

    fn apply_positional(&mut self, positional: Option<PathBuf>) -> Result<(), String> {
        if let Some(dir) = positional {
            if self.inventory.is_some() {
                return Err("a directory and --inventory cannot be combined".into());
            }
            self.dir = dir;
        }
        Ok(())
    }

    fn check_combination(&self) -> Result<(), String> {
        if self.subset && (self.inventory.is_none() || self.filter.is_none()) {
            return Err("--subset requires --inventory and --filter".into());
        }
        if self.subset && self.list {
            return Err("--subset applies only to execution, not listing".into());
        }
        Ok(())
    }
}

fn run_with_options(options: Options) -> ExitCode {
    let repository = match std::env::current_dir() {
        Ok(repository) => repository,
        Err(error) => {
            eprintln!("error: repository directory: {error}");
            return ExitCode::from(2);
        }
    };
    let inventory = match read_inventory(&options, &repository) {
        Ok(inventory) => inventory,
        Err(code) => return code,
    };
    let fixtures = match select_fixtures(&options, &repository, inventory.as_ref()) {
        Ok(fixtures) => fixtures,
        Err(code) => return code,
    };
    if options.list {
        return list_fixtures(&fixtures, &repository, inventory.is_some());
    }
    if let Some(inventory) = &inventory {
        if let Err(code) = validate_inventory(&options, inventory, &repository, &fixtures) {
            return code;
        }
    }
    let summary = match run_suite(&fixtures, options.quiet, &repository) {
        Ok(summary) => summary,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::from(2);
        }
    };
    print_summary(&summary, fixtures.len(), options.subset);
    if summary.passed + summary.skipped == fixtures.len() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// Read the reviewed inventory named by `--inventory`, if one was given.
fn read_inventory(options: &Options, repository: &Path) -> Result<Option<NodeInventory>, ExitCode> {
    options
        .inventory
        .as_deref()
        .map(|path| NodeInventory::read(path, repository))
        .transpose()
        .map_err(|error| {
            eprintln!("error: Node inventory: {error}");
            ExitCode::from(2)
        })
}

/// Discover the cases from the inventory or directory, then apply `--filter`.
fn select_fixtures(
    options: &Options,
    repository: &Path,
    inventory: Option<&NodeInventory>,
) -> Result<Vec<PathBuf>, ExitCode> {
    let fixtures = match inventory {
        Some(inventory) => Ok(inventory.included_paths(repository)),
        None => discover_fixtures(&options.dir).map_err(|error| error.to_string()),
    };
    let fixtures = match fixtures {
        Ok(fixtures) => fixtures,
        Err(error) => {
            eprintln!("error: fixture discovery: {error}");
            return Err(ExitCode::from(2));
        }
    };
    if fixtures.is_empty() {
        eprintln!("error: no executable cases selected");
        return Err(ExitCode::from(2));
    }
    let fixtures = filter_fixtures(fixtures, options.filter.as_deref());
    if fixtures.is_empty() {
        if let Some(filter) = options.filter.as_deref() {
            eprintln!("error: no fixtures match --filter {filter:?}");
        } else {
            eprintln!("error: no fixtures remain after discovery");
        }
        return Err(ExitCode::from(2));
    }
    Ok(fixtures)
}

fn list_fixtures(fixtures: &[PathBuf], repository: &Path, inventory: bool) -> ExitCode {
    if inventory {
        eprintln!(
            "inventory listing is diagnostic; it does not qualify implemented membership or case outcomes"
        );
    }
    for f in fixtures {
        if inventory {
            println!("{}", f.strip_prefix(repository).unwrap_or(f).display());
        } else {
            println!("{}", f.file_name().unwrap().to_string_lossy());
        }
    }
    ExitCode::SUCCESS
}

fn validate_inventory(
    options: &Options,
    inventory: &NodeInventory,
    repository: &Path,
    fixtures: &[PathBuf],
) -> Result<(), ExitCode> {
    let validation = if options.subset {
        inventory.validate_subset_execution(repository, fixtures)
    } else {
        inventory.validate_execution(repository, fixtures)
    };
    validation.map_err(|error| {
        eprintln!("error: {error}");
        ExitCode::from(2)
    })
}

fn filter_fixtures(fixtures: Vec<PathBuf>, filter: Option<&str>) -> Vec<PathBuf> {
    match filter {
        Some(name) => fixtures
            .into_iter()
            .filter(|f| f.file_name().unwrap().to_string_lossy().contains(name))
            .collect(),
        None => fixtures,
    }
}

struct SuiteSummary {
    passed: usize,
    failed: usize,
    skipped: usize,
    failed_names: Vec<String>,
}

fn run_suite(fixtures: &[PathBuf], quiet: bool, repository: &Path) -> Result<SuiteSummary, String> {
    use std::io::Write;
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut summary = SuiteSummary {
        passed: 0,
        failed: 0,
        skipped: 0,
        failed_names: Vec::new(),
    };
    for fixture in fixtures {
        let observation = crate::case_process::observe_inventory_case(
            &executable,
            fixture,
            repository,
            std::time::Duration::from_secs(DEFAULT_CASE_TIMEOUT_SECS),
        )?;
        std::io::stdout()
            .write_all(&observation.stdout)
            .map_err(|error| error.to_string())?;
        std::io::stderr()
            .write_all(&observation.stderr)
            .map_err(|error| error.to_string())?;
        let outcome = observation.outcome();
        if !quiet {
            print_case_line(fixture, &outcome, observation.worker.as_ref());
        }
        tally(&mut summary, fixture, outcome);
    }
    Ok(summary)
}

/// Counts one case's `outcome` in the suite's `summary`, naming the fixture when it failed.
fn tally(summary: &mut SuiteSummary, fixture: &Path, outcome: Verdict) {
    match outcome {
        Verdict::Pass => summary.passed += 1,
        Verdict::Skip { .. } => summary.skipped += 1,
        Verdict::Fail { .. }
        | Verdict::GuestExit { .. }
        | Verdict::Timeout
        | Verdict::Crash
        | Verdict::Unclassified => {
            summary.failed += 1;
            summary.failed_names.push(fixture.display().to_string());
        }
    }
}

/// Print the per-case verdict line, with the verdict's reason when it has one.
fn print_case_line(fixture: &Path, outcome: &Verdict, worker: Option<&Verdict>) {
    match (outcome, worker) {
        (Verdict::Fail { reason } | Verdict::Skip { reason }, _) => println!(
            "{}  {}: {reason}",
            outcome.label().to_uppercase(),
            fixture.display()
        ),
        (Verdict::Unclassified, Some(Verdict::GuestExit { code })) => println!(
            "UNCLASSIFIED  {}: guest exit status {code} requires harness classification",
            fixture.display()
        ),
        _ => println!("{}  {}", outcome.label().to_uppercase(), fixture.display()),
    }
}

fn print_summary(summary: &SuiteSummary, total: usize, subset: bool) {
    let label = if subset {
        "compat subset (diagnostic)"
    } else {
        "compat"
    };
    println!(
        "\n{label}: {passed} passed, {failed} failed, {skipped} skipped, {total} total",
        label = label,
        passed = summary.passed,
        failed = summary.failed,
        skipped = summary.skipped,
    );
    if !summary.failed_names.is_empty() {
        println!("failures:");
        for name in &summary.failed_names {
            println!("  - {name}");
        }
    }
}
