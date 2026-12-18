//! `LuaHost` runtime integration and Lua 5.4 standard library table registration.

pub(crate) mod base;
pub(crate) mod base_load;
pub(crate) mod base_pcall;
pub(crate) mod coroutine;
pub(crate) mod helpers;
pub(crate) mod math;
pub(crate) mod os_io_utf8;
pub(crate) mod package;
mod registry;
pub(crate) mod string;
pub(crate) mod string_arith;
pub(crate) mod table_co;

pub use base::error_location;
use quench_runtime::{Host, HostFunction, HostIntrinsic, NativeContext, RootId, RootedError};
use registry::LUA_HOST_FUNCTIONS;
pub(crate) use registry::CO_WRAP_CALL_ID;
pub use registry::{
    ERROR_ID, LOAD_ID, METAMETHOD_NAMES, PRINT_ID, TONUMBER_ID,
};
use std::time::Instant;

const PRNG_INIT_SEED_0: u64 = 0x853C_49E6_748F_EA9B;
const PRNG_INIT_SEED_1: u64 = 0xDA3E_39CB_94B9_5BDB;
const PRNG_ROT_A: u32 = 24;
const PRNG_SHIFT_B: u32 = 16;
const PRNG_ROT_C: u32 = 37;
const MILLIS_PER_SECOND: f64 = 1000.0;

/// Host implementation providing Lua 5.4 semantics over Quench's bare VM realm.
pub struct LuaHost {
    // Iterator identity is stable within a realm, independent of writes to _G.
    ipairs_next: Option<RootId>,
    utf8_next: Option<RootId>,
    start_instant: Instant,
    script_name: String,
    script_args: Vec<String>,
    prng_state: [u64; 2],
}

impl LuaHost {
    pub fn new(script_name: impl Into<String>, script_args: Vec<String>) -> Self {
        Self {
            ipairs_next: None,
            utf8_next: None,
            start_instant: Instant::now(),
            script_name: script_name.into(),
            script_args,
            prng_state: [PRNG_INIT_SEED_0, PRNG_INIT_SEED_1],
        }
    }

    pub(crate) fn initialize_scalar(cx: &mut NativeContext<'_>) -> Result<(), RootedError> {
        cx.register_meta_hooks(METAMETHOD_NAMES);
        let globals = cx.global_object();
        let g_key = cx.string_rooted(crate::compiler::GLOBAL_ENV_NAME);
        cx.raw_set(globals, g_key, globals)?;
        for &(name, text) in GLOBAL_STRINGS {
            let key = cx.string_rooted(name);
            let value = cx.string_rooted(text);
            cx.raw_set(globals, key, value)?;
        }
        install_arg_table(cx, globals)
    }
}

impl quench_runtime::staged::scalar_realm::closed::io::BareScalarHost for LuaHost {
    type Error = std::convert::Infallible;

    fn argument(&self, index: i64) -> Option<&str> {
        match index {
            0 => Some(&self.script_name),
            1.. => self
                .script_args
                .get(usize::try_from(index - 1).ok()?)
                .map(String::as_str),
            _ => None,
        }
    }

    fn parse_number(
        &mut self,
        index: i64,
        parser: &'static quench_runtime::staged::host_rows::NumberParser,
    ) -> Result<Option<quench_runtime::staged::host_rows::ParsedNumber>, Self::Error> {
        Ok(self.argument(index).and_then(|text| parser.parse(text)))
    }

    fn write_lua_number(
        &mut self,
        number: quench_runtime::staged::host_rows::ParsedNumber,
    ) -> Result<(), Self::Error> {
        let text = match number {
            quench_runtime::staged::host_rows::ParsedNumber::Int(value) => value.to_string(),
            quench_runtime::staged::host_rows::ParsedNumber::Float(value) => {
                quench_runtime::string_patterns::helpers::format_lua_float(value)
            }
        };
        self.write_line(&text);
        Ok(())
    }
}

/// Materialize the iterator on its first use and keep it rooted for the realm.
fn iterator_triple(
    cx: &mut NativeContext<'_>,
    state: RootId,
    slot: fn(&mut LuaHost) -> &mut Option<RootId>,
    make: fn(&mut NativeContext<'_>) -> Result<RootId, RootedError>,
) -> Result<RootId, RootedError> {
    let step = match *slot(cx.host_as::<LuaHost>()) {
        Some(step) => step,
        None => {
            let closure = make(cx)?;
            let step = cx.retain(closure)?;
            *slot(cx.host_as::<LuaHost>()) = Some(step);
            step
        }
    };
    let zero = cx.exact_int64(0);
    cx.return_multiple(&[step, state, zero])
}

pub(crate) fn next_prng(cx: &mut NativeContext<'_>) -> u64 {
    let host = cx.host_as::<LuaHost>();
    let mut s0 = host.prng_state[0];
    let s1 = host.prng_state[1];
    let res = s0.wrapping_add(s1);
    let t = s1 ^ s0;
    s0 = s0.rotate_left(PRNG_ROT_A) ^ t ^ (t << PRNG_SHIFT_B);
    host.prng_state[0] = s0;
    host.prng_state[1] = t.rotate_left(PRNG_ROT_C);
    res
}

pub(crate) fn seed_prng(cx: &mut NativeContext<'_>, a: u64, b: u64) {
    let host = cx.host_as::<LuaHost>();
    host.prng_state = [if a == 0 && b == 0 { 1 } else { a }, b];
}

pub(crate) fn elapsed_secs(cx: &mut NativeContext<'_>) -> f64 {
    let host = cx.host_as::<LuaHost>();
    host.start_instant.elapsed().as_secs_f64()
}

impl Host for LuaHost {
    fn callback_surface() -> quench_runtime::CallbackSurface {
        quench_runtime::CallbackSurface::Opaque
    }

    fn write_line(&mut self, text: &str) {
        println!("{text}");
    }

    fn clock_millis(&mut self) -> f64 {
        self.start_instant.elapsed().as_secs_f64() * MILLIS_PER_SECOND
    }

    fn functions(&self) -> &[HostFunction] {
        LUA_HOST_FUNCTIONS
    }

    fn global_record(&self) -> Option<quench_runtime::HostGlobals> {
        Some(quench_runtime::host_functions!(@global_record LUA_HOST_FUNCTIONS))
    }

    fn host_function_runs_beside_activations(&self, index: usize) -> bool {
        registry::BESIDE_OPERATIONS.contains(index)
    }

    fn host_function_runs_no_guest_code(&self, index: usize) -> bool {
        registry::LEAF_OPERATIONS.contains(index)
    }

    fn global_bodies(&self) -> &'static [quench_runtime::bytecode::GlobalBody] {
        base_pcall::GLOBAL_BODIES
    }

    fn additional_globals(&self) -> Option<Vec<&'static str>> {
        let mut names = registry::library_names();
        names.push(package::NAME);
        Some(names)
    }

    fn global_methods(&self, visit: &mut quench_runtime::staged::host_rows::MethodVisitor<'_>) {
        registry::global_methods(visit);
    }

    fn global_strings(&self) -> &'static [(&'static str, &'static str)] {
        GLOBAL_STRINGS
    }

    fn script_arguments(&self) -> Option<&'static str> {
        Some(ARG_TABLE_NAME)
    }

    fn function_row(&self, index: usize) -> Option<quench_runtime::staged::host_rows::HostRow> {
        use quench_runtime::staged::host_rows::{ExactUnary, Extremum, HostRow};
        match index {
            i if i == registry::MIN_ID.0 as usize => Some(HostRow::Extremum(Extremum::Min)),
            i if i == registry::MAX_ID.0 as usize => Some(HostRow::Extremum(Extremum::Max)),
            i if i == PRINT_ID.0 as usize => Some(base::PRINT_ROW),
            i if i == LOAD_ID.0 as usize => Some(HostRow::LiteralChunk),
            i if i == ERROR_ID.0 as usize => Some(HostRow::Raise),
            i if i == registry::APPEND_TAIL_ID.0 as usize => Some(HostRow::AppendTrailing),
            i if i == registry::RET_TAIL_ID.0 as usize => Some(HostRow::ReturnTrailing),
            i if i == TONUMBER_ID.0 as usize => Some(HostRow::ParseNumber(&base::NUMBER_PARSER)),
            _ => match self.host_function_intrinsic(index)? {
                HostIntrinsic::SetMetaDescriptor => Some(HostRow::SetDescriptor {
                    index: METAMETHOD_NAMES[quench_runtime::MetaHook::Index as usize],
                }),
                intrinsic => ExactUnary::from_intrinsic(intrinsic)
                    .map(HostRow::ExactUnary)
                    .or_else(|| HostRow::result_channel(intrinsic)),
            },
        }
    }

    fn host_function_intrinsic(&self, index: usize) -> Option<HostIntrinsic> {
        registry::host_intrinsic(index)
    }

    fn initialize(cx: &mut NativeContext<'_>) -> Result<(), RootedError> {
        Self::initialize_scalar(cx)?;
        let globals = cx.global_object();
        registry::BODY_INITIALIZER.define_global_bodies(cx, globals)?;
        package::install_package(cx, globals)?;
        Ok(())
    }
}

/// The global that holds the script's arguments: its name at index 0, its arguments from 1.
pub const ARG_TABLE_NAME: &str = "arg";

/// The global that names the language version, and its value: the one home of both, which the realm installs and a
/// residual image reads as a constant (`builtins::lua_value`).
pub const VERSION_NAME: &str = "_VERSION";
pub const VERSION: &str = "Lua 5.4";
pub(crate) const GLOBAL_STRINGS: &[(&str, &str)] = &[(VERSION_NAME, VERSION)];

fn install_arg_table(cx: &mut NativeContext<'_>, globals: RootId) -> Result<(), RootedError> {
    let arg_len = cx.host_as::<LuaHost>().script_args.len();
    let arg_tbl = cx.create_indexed_table(arg_len, true);
    let script = cx.host_as::<LuaHost>().script_name.clone();
    let args = cx.host_as::<LuaHost>().script_args.clone();
    let k0 = cx.exact_int64(0);
    let s0 = cx.string_rooted(&script);
    cx.raw_set(arg_tbl, k0, s0)?;
    for (i, a) in args.iter().enumerate() {
        let ki = cx.exact_int64((i + 1) as i64);
        let va = helpers::alloc_lua_bytes(cx, a.as_bytes());
        cx.raw_set(arg_tbl, ki, va)?;
    }
    let arg_k = cx.string_rooted(ARG_TABLE_NAME);
    cx.raw_set(globals, arg_k, arg_tbl)
}
