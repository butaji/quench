//! The development CLI's command line: its startup refusals, the scan of its arguments, and the
//! input, mode and execution that scan selects.

use super::cli_args::{
    check_cli_source, check_startup_environment, cli_usage_error,
    read_cli_stdin, run_shared_test_cli, unescape_eval_option_source,
    validate_permission_cli_args, warn_permission_cli_args,
};
use super::cli_help::{print_bash_completion, print_cli_help};
use super::*;

/// What one command-line argument selects: how many arguments it consumes, the end of the
/// scan, or the status the process exits with.
enum Scanned {
    Next(usize),
    /// The rest of the command line belongs to the guest.
    Done,
    Exit(ExitCode),
}

/// One route an argument is offered to; `None` leaves the argument to the next route.
type Route = fn(&mut CliScan, &[String], usize) -> Result<Option<Scanned>, String>;

/// The routes, in the order an argument is offered to them. The path operand takes what none
/// of them claims.
const ROUTES: [Route; 11] = [
    CliScan::jit_flag,
    CliScan::env_file_flag,
    CliScan::mode_flag,
    CliScan::input_type_flag,
    CliScan::valued_flag,
    CliScan::separator,
    CliScan::inline_source,
    CliScan::inline_assignment,
    CliScan::eval_operand,
    CliScan::stdin_operand,
    CliScan::other_flag,
];

/// The development CLI's command line as the scan reads it: the options the process and its
/// entry take, the input they name, and the guest's arguments.
struct CliScan {
    exec_argv: Vec<String>,
    input_type_module: bool,
    test_mode: bool,
    interactive: bool,
    input: Option<SharedInput>,
    eval_source: Option<String>,
    print: bool,
    jit_mode: Option<quench_runtime::JitMode>,
    guest_arguments: Vec<String>,
}

impl CliScan {
    fn new() -> Self {
        // `--input-type` is accepted from NODE_OPTIONS as well as argv. It changes
        // the parse goal for `-e`/stdin even though it is not present in the
        // executable's argument vector (for example `NODE_OPTIONS=--input-type=module
        // quench -e 'console.log(await "B")'`).
        let input_type_module = std::env::var("NODE_OPTIONS")
            .ok()
            .and_then(|node_options| {
                crate::modules::cli_options::CliOptions::parse(Some(&node_options), &[], false).ok()
            })
            .is_some_and(|options| options.string_value("--input-type") == Some("module"));
        Self {
            exec_argv: Vec::new(),
            input_type_module,
            test_mode: false,
            interactive: false,
            input: None,
            eval_source: None,
            print: false,
            jit_mode: None,
            guest_arguments: Vec::new(),
        }
    }

    /// Scans every argument until a route ends the scan; the status of an exit that ends it.
    fn scan(&mut self, args: &[String]) -> Result<Option<ExitCode>, String> {
        let mut index = 0;
        while index < args.len() {
            match self.argument(args, index)? {
                Scanned::Next(width) => index += width,
                Scanned::Done => break,
                Scanned::Exit(status) => return Ok(Some(status)),
            }
        }
        Ok(None)
    }

    /// The first route that claims the argument at `index`, else the path operand.
    fn argument(&mut self, args: &[String], index: usize) -> Result<Scanned, String> {
        for route in ROUTES {
            if let Some(scanned) = route(self, args, index)? {
                return Ok(scanned);
            }
        }
        self.path_operand(args, index)
    }

    fn jit_flag(&mut self, args: &[String], index: usize) -> Result<Option<Scanned>, String> {
        let flag = args[index].as_str();
        if !quench_runtime::JitMode::is_flag(flag) {
            return Ok(None);
        }
        if let Err(message) = quench_runtime::JitMode::select(&mut self.jit_mode, flag) {
            return Ok(Some(Scanned::Exit(cli_usage_error(&message))));
        }
        Ok(Some(Scanned::Next(1)))
    }

    fn env_file_flag(&mut self, args: &[String], index: usize) -> Result<Option<Scanned>, String> {
        match args[index].as_str() {
            "--env-file" | "--env-file-if-exists" => {
                let Some(path) = args.get(index + 1) else {
                    let message = format!("{} requires an argument", args[index]);
                    return Ok(Some(Scanned::Exit(cli_usage_error(&message))));
                };
                self.exec_argv.extend([args[index].clone(), path.clone()]);
                Ok(Some(Scanned::Next(2)))
            }
            option
                if option.starts_with("--env-file=")
                    || option.starts_with("--env-file-if-exists=") =>
            {
                self.exec_argv.push(args[index].clone());
                Ok(Some(Scanned::Next(1)))
            }
            _ => Ok(None),
        }
    }

    fn mode_flag(&mut self, args: &[String], index: usize) -> Result<Option<Scanned>, String> {
        match args[index].as_str() {
            "--interactive" | "-i" => {
                self.interactive = true;
                self.exec_argv.push(args[index].clone());
                Ok(Some(Scanned::Next(1)))
            }
            "--test" => {
                // The full Node test coordinator is a separate execution
                // surface. Record the mode here so a misspelled explicit
                // entry gets the same early diagnostic as Node's coordinator
                // instead of falling through to a CommonJS resolution error.
                self.test_mode = true;
                Ok(Some(Scanned::Next(1)))
            }
            "--version" | "-v" => {
                println!("v{}", crate::modules::process_state::NODE_VERSION);
                Ok(Some(Scanned::Exit(ExitCode::SUCCESS)))
            }
            _ => Ok(None),
        }
    }

    fn input_type_flag(&mut self, args: &[String], index: usize) -> Result<Option<Scanned>, String> {
        match args[index].as_str() {
            "--input-type=module" => {
                self.input_type_module = true;
                self.exec_argv.push(args[index].clone());
                Ok(Some(Scanned::Next(1)))
            }
            "--input-type=commonjs" => {
                self.input_type_module = false;
                self.exec_argv.push(args[index].clone());
                Ok(Some(Scanned::Next(1)))
            }
            "--input-type" => {
                let Some(value) = args.get(index + 1) else {
                    return Ok(Some(Scanned::Exit(cli_usage_error(
                        "--input-type requires an argument",
                    ))));
                };
                if !matches!(value.as_str(), "module" | "commonjs") {
                    eprintln!("--input-type must be either \"commonjs\" or \"module\"");
                    return Ok(Some(Scanned::Exit(ExitCode::FAILURE)));
                }
                self.input_type_module = value == "module";
                self.exec_argv.extend([args[index].clone(), value.clone()]);
                Ok(Some(Scanned::Next(2)))
            }
            _ => Ok(None),
        }
    }

    fn valued_flag(&mut self, args: &[String], index: usize) -> Result<Option<Scanned>, String> {
        match args[index].as_str() {
            "--experimental-vfs" | "--no-experimental-vfs" | crate::host::hmr::FLAG => {
                self.exec_argv.push(args[index].clone());
                Ok(Some(Scanned::Next(1)))
            }
            option if crate::modules::cli_options::takes_string_value(option) => {
                self.exec_argv.extend(option_with_value(args, index)?);
                Ok(Some(Scanned::Next(2)))
            }
            "--trace-event-categories" | "--trace-event-file-pattern" | "-r" | "--require" => {
                self.exec_argv.extend(option_with_value(args, index)?);
                Ok(Some(Scanned::Next(2)))
            }
            _ => Ok(None),
        }
    }

    /// `--` ends the options: the next argument is the file, the rest its arguments.
    fn separator(&mut self, args: &[String], index: usize) -> Result<Option<Scanned>, String> {
        if args[index] != "--" {
            return Ok(None);
        }
        let index = index + 1;
        if self.eval_source.is_some() || index == args.len() {
            self.guest_arguments.extend_from_slice(&args[index..]);
            return Ok(Some(Scanned::Done));
        }
        let path = std::env::current_dir()
            .map_err(|error| error.to_string())?
            .join(&args[index]);
        self.guest_arguments.push(path.to_string_lossy().into_owned());
        self.guest_arguments.extend_from_slice(&args[index + 1..]);
        self.input = Some(SharedInput::File {
            path,
            exec_argv: self.exec_argv.clone(),
            goal: EntryGoal::Node,
        });
        Ok(Some(Scanned::Done))
    }

    /// An option that names its inline source (`-e`, `-p` and their long forms).
    fn inline_source(&mut self, args: &[String], index: usize) -> Result<Option<Scanned>, String> {
        let option = args[index].as_str();
        if !INLINE_SOURCE_OPTIONS.contains(&option) {
            return Ok(None);
        }
        self.print |= matches!(option, "-pe" | "-ep" | "-p" | "--print");
        self.exec_argv.push(option.to_owned());
        let switch = PRINT_SWITCHES.contains(&option);
        let next = args.get(index + 1);
        // Node's optional print argument treats an empty argument as the first guest argv
        // entry, unlike --eval's required argument.
        if switch && next.is_some_and(String::is_empty) {
            self.eval_source = Some(String::new());
            self.guest_arguments.extend_from_slice(&args[index + 1..]);
            return Ok(Some(Scanned::Done));
        }
        // --print is also a switch when followed by another option.
        if switch && next.is_some_and(|next| next.starts_with('-')) {
            return Ok(Some(Scanned::Next(1)));
        }
        self.inline_source_operand(args, index, option).map(Some)
    }

    /// The source an inline-source option takes from the argument after it.
    fn inline_source_operand(
        &mut self,
        args: &[String],
        index: usize,
        option: &str,
    ) -> Result<Scanned, String> {
        let Some(source) = args.get(index + 1).cloned() else {
            return Ok(missing_source(if option == "-pe" { "--eval" } else { option }));
        };
        if source.starts_with('-') {
            let option = if matches!(option, "-pe" | "-ep") { "--eval" } else { option };
            return Ok(missing_source(option));
        }
        self.exec_argv.push(source.clone());
        self.eval_source = Some(unescape_eval_option_source(source));
        Ok(Scanned::Next(2))
    }

    /// An option whose inline source comes after an equals sign (`--eval=CODE`).
    fn inline_assignment(
        &mut self,
        args: &[String],
        index: usize,
    ) -> Result<Option<Scanned>, String> {
        let option = args[index].as_str();
        if !INLINE_SOURCE_ASSIGNMENTS
            .iter()
            .any(|form| option.starts_with(form))
        {
            return Ok(None);
        }
        let (name, source) = option.split_once('=').expect("matched equals option");
        self.print |= name == "--print";
        self.exec_argv.push(option.to_owned());
        self.eval_source = Some(unescape_eval_option_source(source.to_owned()));
        Ok(Some(Scanned::Next(1)))
    }

    /// After an inline source, the first non-option argument starts the guest's arguments.
    fn eval_operand(&mut self, args: &[String], index: usize) -> Result<Option<Scanned>, String> {
        if self.eval_source.is_none() || args[index].starts_with('-') {
            return Ok(None);
        }
        self.guest_arguments.extend_from_slice(&args[index..]);
        Ok(Some(Scanned::Done))
    }

    /// `-` reads the entry from stdin.
    fn stdin_operand(&mut self, args: &[String], index: usize) -> Result<Option<Scanned>, String> {
        if args[index] != "-" {
            return Ok(None);
        }
        self.guest_arguments.extend_from_slice(&args[index..]);
        self.input = Some(SharedInput::Stdin {
            source: read_cli_stdin()?,
            goal: module_or_node(self.input_type_module),
            exec_argv: self.exec_argv.clone(),
        });
        Ok(Some(Scanned::Done))
    }

    fn other_flag(&mut self, args: &[String], index: usize) -> Result<Option<Scanned>, String> {
        if !args[index].starts_with('-') {
            return Ok(None);
        }
        self.exec_argv.push(args[index].clone());
        Ok(Some(Scanned::Next(1)))
    }

    /// The first non-option argument names the file the entry runs; the rest are its arguments.
    fn path_operand(&mut self, args: &[String], index: usize) -> Result<Scanned, String> {
        let path = &args[index];
        if self.test_mode && !Path::new(path).exists() {
            eprintln!("Could not find '{path}'");
            return Ok(Scanned::Exit(ExitCode::FAILURE));
        }
        let path = resolve_operand_path(path)?;
        self.guest_arguments.push(path.clone());
        self.guest_arguments.extend_from_slice(&args[index + 1..]);
        self.input = Some(SharedInput::File {
            path: PathBuf::from(path),
            exec_argv: self.exec_argv.clone(),
            goal: EntryGoal::Node,
        });
        Ok(Scanned::Done)
    }

    /// The input the scan selects: the eval source it names, else the file or stdin it names,
    /// else the empty eval of an interactive run or a terminal.
    fn selected_input(&mut self) -> Result<SharedInput, String> {
        if let Some(source) = self.eval_source.take() {
            return Ok(SharedInput::Eval {
                source,
                print: self.print,
                goal: module_or_node(self.input_type_module && !self.print),
                exec_argv: self.exec_argv.clone(),
            });
        }
        if let Some(input) = self.input.take() {
            return Ok(input);
        }
        let goal = module_or_node(self.input_type_module);
        if !self.interactive && !crate::modules::tty_state::is_terminal_fd(0) {
            return Ok(SharedInput::Stdin {
                source: read_cli_stdin()?,
                goal,
                exec_argv: self.exec_argv.clone(),
            });
        }
        Ok(SharedInput::Eval {
            source: String::new(),
            print: false,
            goal,
            exec_argv: self.exec_argv.clone(),
        })
    }
}

/// The option at `index` with the argument after it, which the option requires.
fn option_with_value(args: &[String], index: usize) -> Result<[String; 2], String> {
    let option = args[index].clone();
    let value = args
        .get(index + 1)
        .cloned()
        .ok_or_else(|| format!("{option} requires an argument"))?;
    Ok([option, value])
}

/// The usage error of an inline-source option that lacks its source.
fn missing_source(option: &str) -> Scanned {
    Scanned::Exit(cli_usage_error(&format!("{option} requires an argument")))
}

/// The goal an inline or stdin entry parses under: a module under `--input-type=module`.
fn module_or_node(module: bool) -> EntryGoal {
    if module {
        EntryGoal::Module
    } else {
        EntryGoal::Node
    }
}

/// The absolute path a file operand names, resolved against the working directory as Node
/// resolves it.
fn resolve_operand_path(path: &str) -> Result<String, String> {
    let cwd = if Path::new(path).is_absolute() {
        PathBuf::from(std::path::MAIN_SEPARATOR.to_string())
    } else {
        std::env::current_dir().map_err(|error| error.to_string())?
    };
    let cwd = cwd.to_string_lossy();
    let paths = [path.to_owned()];
    Ok(if cfg!(windows) {
        crate::modules::path_algorithms::win32::resolve_strings(&paths, &cwd, |device| {
            std::env::var(format!("={device}")).unwrap_or_else(|_| cwd.to_string())
        })
    } else {
        crate::modules::path_algorithms::posix::resolve_strings(&paths, &cwd)
    })
}

/// The status of the process that builds a startup snapshot or image, or dumps one, when its
/// environment selects that.
fn startup_build_mode() -> Option<Result<ExitCode, String>> {
    // A process started to build a startup snapshot builds it instead (`startup_snapshot`);
    // its bootstrap cannot read the environment, so the variable stays out of the snapshot.
    if let Some(path) = std::env::var_os(crate::host::startup_snapshot::BUILD_ENV) {
        return Some(
            crate::host::startup_snapshot::build(Path::new(&path)).map(|()| ExitCode::SUCCESS),
        );
    }
    if let Some(path) = std::env::var_os(crate::host::startup_image::BUILD_ENV) {
        return Some(
            crate::host::startup_image::build(Path::new(&path)).map(|()| ExitCode::SUCCESS),
        );
    }
    if crate::host::startup_image::dumping() {
        return Some(crate::host::startup_image::dump());
    }
    None
}

/// The status of a command line that its startup environment or its options refuse before any
/// entry is read.
fn startup_refusal(args: &[String]) -> Result<Option<ExitCode>, String> {
    if let Some(status) = check_startup_environment(args)? {
        return Ok(Some(status));
    }
    if let Some(status) = validate_permission_cli_args(args) {
        return Ok(Some(status));
    }
    warn_permission_cli_args(args);
    if let Some(status) = validate_bench_cli_args(args) {
        return Ok(Some(status));
    }
    if args.iter().any(|argument| argument == "--bench") {
        // Node's benchmark runner has no Rust implementation.
        return Ok(Some(cli_usage_error("--bench is not supported")));
    }
    Ok(None)
}

/// The status of a command line that runs the test coordinator, prints completion or help, or
/// names both `--check` and an inline source.
fn command_exit(args: &[String], check: bool) -> Result<Option<ExitCode>, String> {
    if args.iter().any(|argument| argument == "--test") {
        return run_shared_test_cli(args).map(Some);
    }
    if args
        .first()
        .is_some_and(|argument| argument == "--completion-bash")
    {
        print_bash_completion();
        return Ok(Some(ExitCode::SUCCESS));
    }
    let has_eval = args.iter().any(|argument| {
        matches!(argument.as_str(), "-e" | "--eval") || argument.starts_with("--eval=")
    });
    if check && has_eval {
        return Ok(Some(cli_usage_error(
            "either --check or --eval can be used, not both",
        )));
    }
    if matches!(args.first().map(String::as_str), Some("--help" | "-h")) {
        print_cli_help();
        // Quench's own options follow Node's.
        println!(
            "quench [--no-jit|--b-jit|--u-jit] [{}] [-e CODE|SCRIPT]",
            crate::host::hmr::FLAG
        );
        return Ok(Some(ExitCode::SUCCESS));
    }
    Ok(None)
}

/// The status of input that the flags it was given refuse: `--print` with ESM input, or a
/// watch with inline source.
fn input_refusal(print: bool, input_type_module: bool, input: &SharedInput) -> Option<ExitCode> {
    if print && input_type_module {
        eprintln!("--print cannot be used with ESM input");
        return Some(ExitCode::FAILURE);
    }
    if matches!(
        input,
        SharedInput::Eval { exec_argv, .. } | SharedInput::Stdin { exec_argv, .. }
            if crate::host::hmr::requested(exec_argv)
    ) {
        eprintln!("{} requires a script file", crate::host::hmr::FLAG);
        return Some(ExitCode::FAILURE);
    }
    None
}

/// The status of a script the residual analysis runs in this process, when it runs one: the
/// default and UltraJIT modes run a script as its compiled program (the Cranelift specializer
/// over the whole closed program), before any engine starts (`aot::run_residual`).
#[cfg(feature = "native-execution")]
fn residual_status(
    input: &SharedInput,
    interactive: bool,
    jit_mode: Option<quench_runtime::JitMode>,
    argv: &[String],
) -> Option<ExitCode> {
    if let (
        None | Some(quench_runtime::JitMode::UltraOnly),
        false,
        SharedInput::File {
            path,
            exec_argv,
            goal: EntryGoal::Node,
        },
    ) = (jit_mode, interactive, input)
    {
        enable_loading_frontends();
        if let (true, Some(status)) = (
            exec_argv.is_empty(),
            crate::aot::run_residual(path, argv.get(2..).unwrap_or_default()),
        ) {
            return Some(ExitCode::from(status as u8));
        }
    }
    None
}

/// Parse the development CLI's entry form and route it through `execute_shared`. The
/// caller's process exits once this returns, so the entry's runtime is ended for that exit.
pub fn run_shared_cli(arguments: impl IntoIterator<Item = String>) -> Result<ExitCode, String> {
    #[cfg(feature = "profile-memory")]
    profile_startup_boundary("node_cli_entry");
    if let Some(status) = startup_build_mode() {
        return status;
    }
    crate::host::resident_pages::map_touched_pages_only();
    let args = arguments.into_iter().collect::<Vec<_>>();
    let check = args
        .iter()
        .any(|argument| matches!(argument.as_str(), "-c" | "--check"));
    if let Some(status) = startup_refusal(&args)? {
        return Ok(status);
    }
    if let Some(status) = command_exit(&args, check)? {
        return Ok(status);
    }
    let mut scan = CliScan::new();
    if let Some(status) = scan.scan(&args)? {
        return Ok(status);
    }
    select_memory_policy();
    if scan.interactive && scan.input_type_module {
        eprintln!("Cannot specify --input-type for REPL");
        return Ok(ExitCode::FAILURE);
    }
    let input = scan.selected_input()?;
    // `-i` keeps `--interactive` in execArgv; the host starts the REPL before the entry
    // (`repl::start_interactive`).
    if check {
        return check_cli_source(&input);
    }
    if let Some(status) = input_refusal(scan.print, scan.input_type_module, &input) {
        return Ok(status);
    }
    let executable = executable_path().map_err(|error| error.to_string())?;
    let mut argv = vec![executable.to_string_lossy().into_owned()];
    argv.append(&mut scan.guest_arguments);
    #[cfg(feature = "native-execution")]
    if let Some(status) = residual_status(&input, scan.interactive, scan.jit_mode, &argv) {
        return Ok(status);
    }
    let mode = scan.jit_mode.unwrap_or_default();
    mode.set_process_mode();
    execute_shared_with_teardown(input, argv, mode.execution_mode(), Teardown::ProcessExit)
        .map(SharedCompletion::exit_code)
}
