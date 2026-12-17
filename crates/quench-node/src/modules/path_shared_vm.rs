//! Shared-VM adapter for the canonical Node Path string algorithms.

use crate::host::shared_vm::{marked_operation, MarkedOperation};
use crate::modules::node_errors_shared_vm::{throw_plain_coded, ErrorClass};
use quench_runtime::{NativeContext, RootId, RootedError};

#[path = "path_shared_vm/object_format.rs"]
mod object_format;
#[path = "path_shared_vm/operations.rs"]
mod operations;
#[path = "path_shared_vm/process.rs"]
mod process;

/// The arguments of the methods that take two: `relative(from, to)`,
/// `basename(path, suffix)` and `matchesGlob(path, pattern)`.
const BINARY_ARITY: usize = 2;

#[derive(Clone, Copy)]
enum Flavor {
    Posix,
    Win32,
}

#[derive(Clone, Copy)]
enum Method {
    Join,
    Resolve,
    Relative,
    Basename,
    Dirname,
    Extname,
    Normalize,
    IsAbsolute,
    ToNamespacedPath,
    Parse,
    Format,
    MatchesGlob,
}

/// Each method's property name and the host operation that implements it, in [`Method`]
/// order.
const METHODS: [(&str, MarkedOperation); Method::ALL.len()] = [
    ("join", marked_operation!("pathJoin")),
    ("resolve", marked_operation!("pathResolve")),
    ("relative", marked_operation!("pathRelative")),
    ("basename", marked_operation!("pathBasename")),
    ("dirname", marked_operation!("pathDirname")),
    ("extname", marked_operation!("pathExtname")),
    ("normalize", marked_operation!("pathNormalize")),
    ("isAbsolute", marked_operation!("pathIsAbsolute")),
    (
        "toNamespacedPath",
        marked_operation!("pathToNamespacedPath"),
    ),
    ("parse", marked_operation!("pathParse")),
    ("format", marked_operation!("pathFormat")),
    ("matchesGlob", marked_operation!("pathMatchesGlob")),
];

impl Flavor {
    const ALL: [Self; 2] = [Self::Posix, Self::Win32];

    fn name(self) -> &'static str {
        match self {
            Self::Posix => "posix",
            Self::Win32 => "win32",
        }
    }

    fn separator(self) -> &'static str {
        match self {
            Self::Posix => "/",
            Self::Win32 => "\\",
        }
    }

    fn delimiter(self) -> &'static str {
        match self {
            Self::Posix => ":",
            Self::Win32 => ";",
        }
    }
}

impl Method {
    const ALL: [Self; 12] = [
        Self::Join,
        Self::Resolve,
        Self::Relative,
        Self::Basename,
        Self::Dirname,
        Self::Extname,
        Self::Normalize,
        Self::IsAbsolute,
        Self::ToNamespacedPath,
        Self::Parse,
        Self::Format,
        Self::MatchesGlob,
    ];

    fn name(self) -> &'static str {
        METHODS[self as usize].0
    }

    fn operation_name(self) -> MarkedOperation {
        METHODS[self as usize].1
    }

    /// The method this one answers by computing a string from its path arguments, if any.
    fn string_method(self) -> Option<StringMethod> {
        Some(match self {
            Self::Join => StringMethod::Join,
            Self::Relative => StringMethod::Relative,
            Self::Basename => StringMethod::Basename,
            Self::Dirname => StringMethod::Dirname,
            Self::Extname => StringMethod::Extname,
            Self::Normalize => StringMethod::Normalize,
            _ => return None,
        })
    }

    fn route(self) -> Route {
        match self.string_method() {
            Some(method) => Route::Algorithm(method),
            None => self.direct_route(),
        }
    }

    fn direct_route(self) -> Route {
        match self {
            Self::Resolve => Route::Resolve,
            Self::IsAbsolute => Route::IsAbsolute,
            Self::ToNamespacedPath => Route::ToNamespacedPath,
            Self::Parse => Route::Parse,
            Self::Format => Route::Format,
            Self::MatchesGlob => Route::MatchesGlob,
            _ => unreachable!("string methods route through their algorithm"),
        }
    }
}

/// The methods that answer a string computed from their path arguments.
#[derive(Clone, Copy)]
enum StringMethod {
    Join,
    Relative,
    Basename,
    Dirname,
    Extname,
    Normalize,
}

impl StringMethod {
    fn argument_count(self, available: usize) -> usize {
        match self {
            Self::Join => available,
            Self::Relative | Self::Basename => available.min(BINARY_ARITY),
            Self::Dirname | Self::Extname | Self::Normalize => available.min(1),
        }
    }

    fn path_count(self, available: usize) -> usize {
        match self {
            Self::Basename | Self::Dirname | Self::Extname | Self::Normalize => available.min(1),
            Self::Join | Self::Relative => available,
        }
    }

    /// Whether the method needs its path argument: `undefined` there throws.
    fn requires_path(self) -> bool {
        matches!(
            self,
            Self::Basename | Self::Dirname | Self::Extname | Self::Normalize
        )
    }
}

impl From<StringMethod> for Method {
    fn from(method: StringMethod) -> Self {
        match method {
            StringMethod::Join => Self::Join,
            StringMethod::Relative => Self::Relative,
            StringMethod::Basename => Self::Basename,
            StringMethod::Dirname => Self::Dirname,
            StringMethod::Extname => Self::Extname,
            StringMethod::Normalize => Self::Normalize,
        }
    }
}

/// How a method is answered.
enum Route {
    Resolve,
    IsAbsolute,
    Algorithm(StringMethod),
    ToNamespacedPath,
    Parse,
    Format,
    MatchesGlob,
}

pub(crate) fn module(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    if let Some(module) = node_state(context).borrow().apis.path_module {
        return Ok(module);
    }
    let mut namespaces = Vec::with_capacity(Flavor::ALL.len());
    for flavor in Flavor::ALL {
        namespaces.push(flavor_namespace(context, flavor)?);
    }
    let [posix, win32] = namespaces.as_slice() else {
        return Err(RootedError::host("invalid Path namespace table"));
    };
    set_checked(context, *posix, "posix", *posix, "install Path property ")?;
    set_checked(context, *posix, "win32", *win32, "install Path property ")?;
    set_checked(context, *win32, "posix", *posix, "install Path property ")?;
    set_checked(context, *win32, "win32", *win32, "install Path property ")?;

    let platform = if cfg!(windows) { *win32 } else { *posix };
    let retained = context.retain(platform)?;
    node_state(context).borrow_mut().apis.path_module = Some(retained);
    Ok(platform)
}

/// One flavor's namespace: its methods, `_makeLong`, `sep` and `delimiter`.
fn flavor_namespace(
    context: &mut NativeContext<'_>,
    flavor: Flavor,
) -> Result<RootId, RootedError> {
    let namespace = context.object_rooted()?;
    install_methods(context, namespace, flavor)?;
    set_checked_string(
        context,
        namespace,
        "sep",
        flavor.separator(),
        "install Path property ",
    )?;
    set_checked_string(
        context,
        namespace,
        "delimiter",
        flavor.delimiter(),
        "install Path property ",
    )?;
    Ok(namespace)
}

/// Installs each of `flavor`'s methods on `namespace`, and `_makeLong` as the namespaced-path method.
fn install_methods(
    context: &mut NativeContext<'_>,
    namespace: RootId,
    flavor: Flavor,
) -> Result<(), RootedError> {
    for method in Method::ALL {
        let data = context.string_rooted(flavor.name());
        let operation = method.operation_name().id();
        let function = context.host_function_with_data(operation, data)?;
        set_checked(
            context,
            namespace,
            method.name(),
            function,
            "install Path property ",
        )?;
        if matches!(method, Method::ToNamespacedPath) {
            set_checked(
                context,
                namespace,
                "_makeLong",
                function,
                "install Path property ",
            )?;
        }
    }
    Ok(())
}

fn namespace(context: &mut NativeContext<'_>, flavor: Flavor) -> Result<RootId, RootedError> {
    let module = module(context)?;
    get(context, module, flavor.name())
}

pub(crate) fn posix(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    namespace(context, Flavor::Posix)
}

pub(crate) fn win32(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    namespace(context, Flavor::Win32)
}

pub(crate) fn join_operation(
    context: &mut NativeContext<'_>,
    function: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    apply(context, function, args, Method::Join)
}

pub(crate) fn resolve_operation(
    context: &mut NativeContext<'_>,
    function: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    apply(context, function, args, Method::Resolve)
}

pub(crate) fn relative_operation(
    context: &mut NativeContext<'_>,
    function: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    apply(context, function, args, Method::Relative)
}

pub(crate) fn basename_operation(
    context: &mut NativeContext<'_>,
    function: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    apply(context, function, args, Method::Basename)
}

pub(crate) fn dirname_operation(
    context: &mut NativeContext<'_>,
    function: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    apply(context, function, args, Method::Dirname)
}

/// Native host consumers share the path argument contract and platform algorithm
/// without borrowing an unrelated callback's private operation data.
pub(crate) fn host_dirname(
    context: &mut NativeContext<'_>,
    path: RootId,
) -> Result<RootId, RootedError> {
    let path = argument_string(context, path, 0, Method::Dirname)?;
    let directory = if cfg!(windows) {
        crate::modules::path_algorithms::win32_extra::dirname_str(&path)
    } else {
        crate::modules::path_algorithms::posix::dirname_str(&path)
    };
    Ok(context.string_rooted(&directory))
}

pub(crate) fn extname_operation(
    context: &mut NativeContext<'_>,
    function: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    apply(context, function, args, Method::Extname)
}

pub(crate) fn normalize_operation(
    context: &mut NativeContext<'_>,
    function: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    apply(context, function, args, Method::Normalize)
}

pub(crate) fn is_absolute_operation(
    context: &mut NativeContext<'_>,
    function: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    apply(context, function, args, Method::IsAbsolute)
}

pub(crate) fn to_namespaced_path_operation(
    context: &mut NativeContext<'_>,
    function: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    apply(context, function, args, Method::ToNamespacedPath)
}

pub(crate) fn parse_operation(
    context: &mut NativeContext<'_>,
    function: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    apply(context, function, args, Method::Parse)
}

pub(crate) fn format_operation(
    context: &mut NativeContext<'_>,
    function: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    apply(context, function, args, Method::Format)
}

pub(crate) fn matches_glob_operation(
    context: &mut NativeContext<'_>,
    function: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    apply(context, function, args, Method::MatchesGlob)
}

fn apply(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
    method: Method,
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let flavor = context
        .string_text(data)?
        .and_then(parse_flavor)
        .ok_or_else(|| RootedError::host("invalid Path operation data"))?;
    match method.route() {
        Route::Resolve => match flavor {
            Flavor::Posix => operations::posix_resolve(context, args),
            Flavor::Win32 => operations::win32_resolve_operation(context, args),
        },
        Route::IsAbsolute => operations::is_absolute(context, args, flavor),
        Route::Algorithm(method) => {
            operations::string_path_operation(context, args, flavor, method)
        }
        Route::ToNamespacedPath => operations::to_namespaced_path(context, args, flavor),
        Route::Parse => operations::parse_object(context, args, flavor),
        Route::Format => {
            object_format::format_operation_result(context, args.first().copied(), flavor)
        }
        Route::MatchesGlob => operations::matches_glob(context, args, flavor),
    }
}

pub(super) fn path_matches_glob(path: &str, pattern: &str, windows: bool) -> bool {
    let (path, pattern) = if windows {
        (path.replace('\\', "/"), pattern.replace('\\', "/"))
    } else {
        (path.to_owned(), pattern.to_owned())
    };
    super::path_glob::Glob::new(&pattern).matches(&path) == Some(true)
}

fn parse_flavor(name: String) -> Option<Flavor> {
    match name.as_str() {
        "posix" => Some(Flavor::Posix),
        "win32" => Some(Flavor::Win32),
        _ => None,
    }
}

fn argument_string(
    context: &mut NativeContext<'_>,
    argument: RootId,
    index: usize,
    method: Method,
) -> Result<String, RootedError> {
    if let Some(value) = context.string_text(argument)? {
        return Ok(value);
    }
    let name = match (method, index) {
        (Method::Basename | Method::Dirname | Method::Extname | Method::Normalize, 0) => "path",
        (Method::IsAbsolute, 0) => "path",
        (Method::Parse, 0) => "path",
        (Method::Basename, _) => "suffix",
        (_, 0) => "paths[0]",
        (_, 1) => "paths[1]",
        _ => "path",
    };
    let received = super::util_shared_vm::argument_type_description(context, argument)?;
    Err(path_type_error(context, name, &received)?)
}

fn path_type_error(
    context: &mut NativeContext<'_>,
    name: &str,
    received: &str,
) -> Result<RootedError, RootedError> {
    Ok(throw_plain_coded(
        context,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_ARG_TYPE,
        &format!("The \"{name}\" argument must be of type string. Received {received}"),
    ))
}

use crate::modules::js::{get, node_state, set_checked, set_checked_string};
