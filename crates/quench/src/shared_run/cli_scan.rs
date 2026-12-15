//! The development CLI's argument scan: each command-line argument is offered to the routes that
//! claim it, in order, and the scan records the input, options and guest arguments it selects.

use super::cli_args::{cli_usage_error, read_cli_stdin, unescape_eval_option_source};
use super::*;

/// The arguments an option and the value it takes occupy together.
const OPTION_AND_VALUE: usize = 2;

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
const ROUTES: [Route; 12] = [
    CliScan::jit_flag,
    CliScan::experiment_flag,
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
pub(super) struct CliScan {
    pub(super) exec_argv: Vec<String>,
    pub(super) input_type_module: bool,
    pub(super) test_mode: bool,
    pub(super) interactive: bool,
    pub(super) input: Option<SharedInput>,
    pub(super) eval_source: Option<String>,
    pub(super) print: bool,
    pub(super) depth_cap: Option<quench_runtime::DepthCap>,
    pub(super) experiments: quench_runtime::experiments::Experiments,
    pub(super) ts_checker: Option<std::path::PathBuf>,
    pub(super) ts_facts_dir: Option<std::path::PathBuf>,
    pub(super) guest_arguments: Vec<String>,
}

impl CliScan {
    pub(super) fn new() -> Self {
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
            depth_cap: None,
            experiments: Default::default(),
            ts_checker: None,
            ts_facts_dir: None,
            guest_arguments: Vec::new(),
        }
    }

    /// Scans every argument until a route ends the scan; the status of an exit that ends it.
    pub(super) fn scan(&mut self, args: &[String]) -> Result<Option<ExitCode>, String> {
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
        if !quench_runtime::jit_mode::is_flag(flag) {
            return Ok(None);
        }
        if let Err(message) = quench_runtime::jit_mode::select(&mut self.depth_cap, flag) {
            return Ok(Some(Scanned::Exit(cli_usage_error(&message))));
        }
        Ok(Some(Scanned::Next(1)))
    }

    /// The development experiments and the TypeScript checker options (`--ts-checker=`).
    fn experiment_flag(&mut self, args: &[String], index: usize) -> Result<Option<Scanned>, String> {
        let flag = args[index].as_str();
        let (name, value) = flag
            .split_once('=')
            .map_or((flag, None), |(name, value)| (name, Some(value)));
        match (name, value) {
            ("--ts-checker", Some(worker)) => {
                self.ts_checker = Some(worker.into());
                Ok(Some(Scanned::Next(1)))
            }
            ("--ts-facts-dir", Some(dir)) => {
                self.ts_facts_dir = Some(dir.into());
                Ok(Some(Scanned::Next(1)))
            }
            _ => match self.experiments.apply_flag(flag) {
                None => Ok(None),
                Some(Ok(())) => Ok(Some(Scanned::Next(1))),
                Some(Err(message)) => Ok(Some(Scanned::Exit(cli_usage_error(&message)))),
            },
        }
    }

    fn env_file_flag(&mut self, args: &[String], index: usize) -> Result<Option<Scanned>, String> {
        match args[index].as_str() {
            "--env-file" | "--env-file-if-exists" => {
                let Some(path) = args.get(index + 1) else {
                    let message = format!("{} requires an argument", args[index]);
                    return Ok(Some(Scanned::Exit(cli_usage_error(&message))));
                };
                self.exec_argv.extend([args[index].clone(), path.clone()]);
                Ok(Some(Scanned::Next(OPTION_AND_VALUE)))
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

    fn input_type_flag(
        &mut self,
        args: &[String],
        index: usize,
    ) -> Result<Option<Scanned>, String> {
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
                Ok(Some(Scanned::Next(OPTION_AND_VALUE)))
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
                Ok(Some(Scanned::Next(OPTION_AND_VALUE)))
            }
            "--trace-event-categories" | "--trace-event-file-pattern" | "-r" | "--require" => {
                self.exec_argv.extend(option_with_value(args, index)?);
                Ok(Some(Scanned::Next(OPTION_AND_VALUE)))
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
        self.guest_arguments
            .push(path.to_string_lossy().into_owned());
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
            return Ok(missing_source(if option == "-pe" {
                "--eval"
            } else {
                option
            }));
        };
        if source.starts_with('-') {
            let option = if matches!(option, "-pe" | "-ep") {
                "--eval"
            } else {
                option
            };
            return Ok(missing_source(option));
        }
        self.exec_argv.push(source.clone());
        self.eval_source = Some(unescape_eval_option_source(source));
        Ok(Scanned::Next(OPTION_AND_VALUE))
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
    pub(super) fn selected_input(&mut self) -> Result<SharedInput, String> {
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
