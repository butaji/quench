//! Minimal core-realm host (`LuaHost`) for direct Lua bytecode execution on `quench-runtime`.

mod builtins;
mod format;
mod modules;
mod stdlib;

use builtins::{
    lua_assert, lua_error, lua_idiv, lua_len, lua_mcall, lua_mclear, lua_mget, lua_mod, lua_mret,
    lua_pcall, lua_rawequal, lua_rawget, lua_rawset, lua_select, lua_unpack, lua_vret,
};
use format::{lua_print_value, lua_tostring};
use quench_runtime::{
    Host, HostFunction, HostFunctionId, NativeContext, RootId, RootedError, ValueType,
    host_functions,
};
use std::path::{Path, PathBuf};
use std::time::Instant;

const MS_PER_SEC: f64 = 1000.0;
const MIN_RADIX: u32 = 2;
const MAX_RADIX: u32 = 36;
const LUA_NAMESPACES: &[&str] = &["string", "table", "os", "io", "bit32"];

const MATH_METHODS: &[&str] = &[
    "abs", "acos", "asin", "atan", "atan2", "ceil", "cos", "exp", "floor", "log", "log10", "max",
    "min", "pow", "random", "sin", "sqrt", "tan",
];

/// Host state for direct Lua execution inside `RealmScope::Core`.
pub struct LuaHost {
    mt_sym: Option<RootId>,
    package_loaded: Option<RootId>,
    multi: Vec<RootId>,
    base_dir: PathBuf,
    script_name: String,
    cli_args: Vec<String>,
    pub(super) start: Instant,
}

impl Default for LuaHost {
    fn default() -> Self {
        Self::new()
    }
}

impl LuaHost {
    /// Creates a fresh Lua host instance.
    pub fn new() -> Self {
        Self {
            mt_sym: None,
            package_loaded: None,
            multi: Vec::new(),
            base_dir: PathBuf::from("."),
            script_name: String::new(),
            cli_args: Vec::new(),
            start: Instant::now(),
        }
    }

    /// Creates a Lua host configured for a script path and CLI arguments.
    pub fn for_file(path: &Path, cli_args: &[String]) -> Self {
        let base_dir = path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        Self {
            base_dir,
            script_name: path.to_string_lossy().into_owned(),
            cli_args: cli_args.to_vec(),
            ..Self::new()
        }
    }
}

pub(super) fn clear_multi(cx: &mut NativeContext<'_>) {
    let old = std::mem::take(&mut cx.host_as::<LuaHost>().multi);
    for root in old {
        cx.release_root(root);
    }
}

pub(super) fn set_multi(cx: &mut NativeContext<'_>, vals: &[RootId]) -> Result<(), RootedError> {
    let mut retained = Vec::with_capacity(vals.len());
    for &val in vals {
        retained.push(cx.retain(val)?);
    }
    let old = std::mem::replace(&mut cx.host_as::<LuaHost>().multi, retained);
    for root in old {
        cx.release_root(root);
    }
    Ok(())
}

pub(super) fn take_mt_sym(cx: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    if let Some(sym) = cx.host_as::<LuaHost>().mt_sym {
        return Ok(sym);
    }
    let sym = cx.private_symbol_rooted(Some("__lua_mt"));
    let retained = cx.retain(sym)?;
    cx.host_as::<LuaHost>().mt_sym = Some(retained);
    Ok(retained)
}

static LUA_FUNCTIONS: &[HostFunction] = host_functions! {
    global "print" (0) => lua_print,
    global "tostring" (1) => lua_tostring_fn,
    global "tonumber" (1) => lua_tonumber,
    global "type" (1) => lua_type,
    global "setmetatable" (2) => lua_setmetatable,
    global "getmetatable" (1) => lua_getmetatable,
    global "pairs" (1) => lua_pairs,
    global "ipairs" (1) => lua_ipairs,
    global "next" (1) => lua_next,
    global "pcall" (1) => lua_pcall,
    global "error" (1) => lua_error,
    global "assert" (1) => lua_assert,
    global "select" (1) => lua_select,
    global "unpack" (1) => lua_unpack,
    global "rawget" (2) => lua_rawget,
    global "rawset" (3) => lua_rawset,
    global "rawequal" (2) => lua_rawequal,
    global "require" (1) => modules::lua_require,
    global "$len" (1) => lua_len,
    global "$mret" (0) => lua_mret,
    global "$mget" (1) => lua_mget,
    global "$mclear" (0) => lua_mclear,
    global "$mcall" (1) => lua_mcall,
    global "$vret" (1) => lua_vret,
    global "$lua_mod" (2) => lua_mod,
    global "$lua_idiv" (2) => lua_idiv,
    method "string.format" (1) => stdlib::string_format,
    method "string.len" (1) => stdlib::string_len,
    method "string.sub" (2) => stdlib::string_sub,
    method "string.byte" (1) => stdlib::string_byte,
    method "string.char" (0) => stdlib::string_char,
    method "string.rep" (2) => stdlib::string_rep,
    method "string.lower" (1) => stdlib::string_lower,
    method "string.upper" (1) => stdlib::string_upper,
    method "string.reverse" (1) => stdlib::string_reverse,
    method "table.insert" (2) => stdlib::table_insert,
    method "table.remove" (1) => stdlib::table_remove,
    method "table.concat" (1) => stdlib::table_concat,
    method "table.sort" (1) => stdlib::table_sort,
    method "os.clock" (0) => stdlib::os_clock,
    method "os.exit" (0) => stdlib::os_exit,
    method "io.write" (0) => stdlib::io_write,
    method "io.stdout_write" (1) => modules::io_stdout_write,
    method "bit32.band" (0) => modules::bit32_band,
    method "bit32.bor" (0) => modules::bit32_bor,
    method "bit32.bxor" (0) => modules::bit32_bxor,
    method "bit32.bnot" (1) => modules::bit32_bnot,
    method "bit32.lshift" (2) => modules::bit32_lshift,
    method "bit32.rshift" (2) => modules::bit32_rshift,
    method "bit32.arshift" (2) => modules::bit32_arshift,
    method "$ipairs_next" (2) => stdlib::ipairs_next,
    method "$pairs_next" (2) => stdlib::pairs_next,
};

impl Host for LuaHost {
    fn write_line(&mut self, text: &str) {
        println!("{text}");
    }

    fn clock_millis(&mut self) -> f64 {
        self.start.elapsed().as_secs_f64() * MS_PER_SEC
    }

    fn host_function_runs_beside_activations(&self, index: usize) -> bool {
        LUA_FUNCTIONS.get(index).is_some_and(|f| {
            !matches!(f.name, "pcall" | "$mcall" | "table.sort" | "assert" | "require")
        })
    }

    fn functions(&self) -> &[HostFunction] {
        LUA_FUNCTIONS
    }

    fn initialize(cx: &mut NativeContext<'_>) -> Result<(), RootedError> {
        let global = cx.global_root()?;
        cx.set_named_property_rooted(global, "_G", global)?;
        install_math_table(cx, global)?;
        for &ns in LUA_NAMESPACES {
            install_namespace(cx, global, ns)?;
        }
        modules::install_lua_env(cx, global)?;
        Ok(())
    }
}

fn find_fn_id(name: &str) -> HostFunctionId {
    let idx = LUA_FUNCTIONS
        .iter()
        .position(|f| f.name == name)
        .expect("Lua host function registered");
    HostFunctionId(idx as u32)
}

fn install_math_table(cx: &mut NativeContext<'_>, global: RootId) -> Result<(), RootedError> {
    let tbl = cx.null_object_rooted()?;
    for &name in MATH_METHODS {
        if let Some(fn_root) = cx.math_native_rooted(name) {
            cx.set_named_property_rooted(tbl, name, fn_root)?;
        }
    }
    let pi = cx.number(std::f64::consts::PI);
    let huge = cx.number(f64::INFINITY);
    cx.set_named_property_rooted(tbl, "pi", pi)?;
    cx.set_named_property_rooted(tbl, "huge", huge)?;
    cx.set_named_property_rooted(global, "math", tbl)?;
    Ok(())
}

fn install_namespace(
    cx: &mut NativeContext<'_>,
    global: RootId,
    ns: &str,
) -> Result<(), RootedError> {
    let tbl = cx.null_object_rooted()?;
    let prefix = format!("{ns}.");
    for (idx, entry) in LUA_FUNCTIONS.iter().enumerate() {
        if let Some(method_name) = entry.name.strip_prefix(&prefix) {
            let func = cx.host_function(HostFunctionId(idx as u32))?;
            cx.set_named_property_rooted(tbl, method_name, func)?;
        }
    }
    cx.set_named_property_rooted(global, ns, tbl)?;
    Ok(())
}

fn lua_print(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    use std::io::Write;
    let mut buf = String::new();
    for (idx, &arg) in args.iter().enumerate() {
        if idx > 0 {
            buf.push('\t');
        }
        lua_print_value(cx, arg, &mut buf)?;
    }
    buf.push('\n');
    let _ = std::io::stdout().write_all(buf.as_bytes());
    Ok(cx.undefined())
}

fn lua_tostring_fn(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let val = args.first().copied().unwrap_or_else(|| cx.undefined());
    let text = lua_tostring(cx, val)?;
    Ok(cx.string_rooted(&text))
}

fn lua_tonumber(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let Some(&val) = args.first() else {
        return Ok(cx.undefined());
    };
    let base = args
        .get(1)
        .and_then(|&b| cx.to_number(b).ok())
        .map(|n| n as u32);
    match (cx.value_type_rooted(val), base) {
        (Some(ValueType::Number), None) => Ok(val),
        (Some(ValueType::String), base_opt) => {
            let s = cx.string_text(val)?.unwrap_or_default();
            let parsed = match base_opt {
                Some(b) if (MIN_RADIX..=MAX_RADIX).contains(&b) => {
                    i64::from_str_radix(s.trim(), b).ok().map(|n| n as f64)
                }
                _ => s.trim().parse::<f64>().ok(),
            };
            Ok(match parsed {
                Some(n) => cx.number(n),
                None => cx.undefined(),
            })
        }
        _ => Ok(cx.undefined()),
    }
}

fn lua_type(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let val = args.first().copied().unwrap_or_else(|| cx.undefined());
    let name = match cx.value_type_rooted(val) {
        Some(ValueType::Undefined | ValueType::Null) => "nil",
        Some(ValueType::Boolean) => "boolean",
        Some(ValueType::Number | ValueType::BigInt) => "number",
        Some(ValueType::String) => "string",
        Some(ValueType::Function) => "function",
        _ => "table",
    };
    Ok(cx.string_rooted(name))
}

fn lua_setmetatable(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let (Some(&tbl), Some(&mt)) = (args.first(), args.get(1)) else {
        return Err(cx.type_error_rooted("bad arguments to setmetatable")?
            .into_throw(cx));
    };
    let sym = take_mt_sym(cx)?;
    cx.define_data_property_rooted(tbl, sym, mt, true, false, true)?;
    if matches!(cx.value_type_rooted(mt), Some(ValueType::Object)) {
        let index = cx.get_named_property_rooted(mt, "__index")?;
        if matches!(cx.value_type_rooted(index), Some(ValueType::Object)) {
            cx.set_prototype_rooted(tbl, index)?;
        }
    } else {
        let null = cx.null();
        cx.set_prototype_rooted(tbl, null)?;
    }
    Ok(tbl)
}

fn lua_getmetatable(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let Some(&tbl) = args.first() else {
        return Ok(cx.undefined());
    };
    let sym = take_mt_sym(cx)?;
    if cx.own_property_fields_rooted(tbl, sym)?.is_some() {
        cx.get_property_rooted(tbl, sym)
    } else {
        Ok(cx.undefined())
    }
}

fn lua_pairs(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let tbl = args.first().copied().unwrap_or_else(|| cx.undefined());
    let keys = cx.enumerable_own_keys_rooted(tbl, false, true)?;
    let keys_arr = cx.array_rooted(&keys)?;
    let state = cx.null_object_rooted()?;
    let zero = cx.number(0.0);
    cx.set_named_property_rooted(state, "t", tbl)?;
    cx.set_named_property_rooted(state, "k", keys_arr)?;
    cx.set_named_property_rooted(state, "i", zero)?;
    let next_fn = cx.host_function(find_fn_id("$pairs_next"))?;
    let undef = cx.undefined();
    set_multi(cx, &[state, undef])?;
    Ok(next_fn)
}

fn lua_ipairs(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let tbl = args.first().copied().unwrap_or_else(|| cx.undefined());
    let next_fn = cx.host_function(find_fn_id("$ipairs_next"))?;
    let zero = cx.number(0.0);
    set_multi(cx, &[tbl, zero])?;
    Ok(next_fn)
}

fn lua_next(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let tbl = args.first().copied().unwrap_or_else(|| cx.undefined());
    let key = args.get(1).copied().unwrap_or_else(|| cx.undefined());
    let keys = cx.enumerable_own_keys_rooted(tbl, false, true)?;
    let mut take_next = matches!(cx.value_type_rooted(key), Some(ValueType::Undefined));
    for k in keys {
        if take_next {
            let v = cx.get_property_rooted(tbl, k)?;
            if !matches!(cx.value_type_rooted(v), Some(ValueType::Undefined)) {
                set_multi(cx, &[v])?;
                return Ok(k);
            }
        } else if cx.same_value_rooted(k, key)? {
            take_next = true;
        }
    }
    Ok(cx.undefined())
}

trait IntoThrow {
    fn into_throw(self, cx: &mut NativeContext<'_>) -> RootedError;
}

impl IntoThrow for RootId {
    fn into_throw(self, cx: &mut NativeContext<'_>) -> RootedError {
        cx.throw(self)
    }
}
