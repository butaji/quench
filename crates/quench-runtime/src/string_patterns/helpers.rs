//! Lua value conversions, string byte codecs and error raising that the string pattern and format
//! engines share. The runtime hosts them so its intrinsics need no Lua library crate.

use crate::vm::wtf16::Units;
use crate::staged::host_rows::NumberParser;
use crate::{NativeContext, RootId, RootedError, ValueType};

pub fn alloc_lua_bytes(cx: &mut NativeContext<'_>, bytes: &[u8]) -> RootId {
    if bytes.iter().all(u8::is_ascii) {
        let text = std::str::from_utf8(bytes).expect("verified ascii");
        return cx.string_rooted(text);
    }
    let units: Vec<u16> = bytes.iter().map(|&b| u16::from(b)).collect();
    cx.string_units_rooted(&units)
}

/// `read` of the Lua bytes of the string at `root`, in place for a one-byte string; a wide
/// one's are its units where each fits a byte, else its UTF-8. `None` for a non-string.
pub fn with_lua_bytes<R>(
    cx: &mut NativeContext<'_>,
    root: RootId,
    read: impl FnOnce(&[u8]) -> R,
) -> Result<Option<R>, RootedError> {
    cx.string_units_with(root, |units| match units {
        Units::Ascii(bytes) | Units::Latin1(bytes) => read(bytes),
        Units::Wide(wide) if wide.iter().all(|&u| u <= u16::from(u8::MAX)) => {
            read(&wide.iter().map(|&u| u as u8).collect::<Vec<u8>>())
        }
        Units::Wide(wide) => read(String::from_utf16_lossy(wide).as_bytes()),
    })
}

pub fn extract_lua_bytes(cx: &mut NativeContext<'_>, root: RootId) -> Result<Option<Vec<u8>>, RootedError> {
    with_lua_bytes(cx, root, <[u8]>::to_vec)
}

pub fn format_lua_float(v: f64) -> String {
    crate::vm::exact_float_text(v)
}

pub use crate::staged::host_rows::ParsedNumber as LuaNum;

/// The number `val` converts to: an exact integer or a float as itself, or a string the host's
/// numeral grammar `numbers` parses. The grammar is the host's, so the runtime takes it as input.
pub fn opt_lua_num(
    cx: &mut NativeContext<'_>,
    val: RootId,
    numbers: &NumberParser,
) -> Result<Option<LuaNum>, RootedError> {
    if let Some(i) = cx.from_exact_int64(val) {
        return Ok(Some(LuaNum::Int(i)));
    }
    if cx.value_type_rooted(val) == Some(ValueType::Number) {
        return Ok(Some(LuaNum::Float(cx.to_number(val)?)));
    }
    if let Some(bytes) = extract_lua_bytes(cx, val)? {
        return Ok(numbers.parse(&String::from_utf8_lossy(&bytes)));
    }
    Ok(None)
}

pub fn to_lua_integer(cx: &mut NativeContext<'_>, val: RootId) -> Option<i64> {
    if let Some(i) = cx.from_exact_int64(val) {
        return Some(i);
    }
    if cx.value_type_rooted(val) == Some(ValueType::Number)
        && let Ok(f) = cx.to_number(val)
    {
        return float_as_exact_i64(f);
    }
    None
}

pub const ARG_2: usize = 2;
pub const ARG_3: usize = 3;

pub const I64_MIN_F64: f64 = -9223372036854775808.0;
pub const I64_BOUND_F64: f64 = 9223372036854775808.0;

pub fn float_as_exact_i64(f: f64) -> Option<i64> {
    if f.is_finite() && f.fract() == 0.0 && (I64_MIN_F64..I64_BOUND_F64).contains(&f) {
        Some(f as i64)
    } else {
        None
    }
}

pub fn lua_type_name(cx: &NativeContext<'_>, val: RootId) -> &'static str {
    if cx.is_coroutine_rooted(val) {
        return "thread";
    }
    match cx.value_type_rooted(val) {
        Some(ValueType::Undefined | ValueType::Null) | None => "nil",
        Some(ValueType::Boolean) => "boolean",
        Some(ValueType::Number) => "number",
        Some(ValueType::String) => "string",
        Some(ValueType::Function) => "function",
        Some(_) => "table",
    }
}

pub fn raise_msg(cx: &mut NativeContext<'_>, msg: &str) -> RootedError {
    let err = cx.string_rooted(msg);
    cx.throw(err)
}

pub fn bad_arg(
    cx: &mut NativeContext<'_>,
    fn_name: &str,
    idx: usize,
    msg: &str,
) -> RootedError {
    raise_msg(cx, &format!("bad argument #{idx} to '{fn_name}' ({msg})"))
}

pub fn check_arg(args: &[RootId], cx: &mut NativeContext<'_>, fn_name: &str, idx: usize) -> Result<RootId, RootedError> {
    args.get(idx - 1)
        .copied()
        .ok_or_else(|| bad_arg(cx, fn_name, idx, "value expected"))
}

pub fn lookup_meta_field(
    cx: &mut NativeContext<'_>,
    val: RootId,
    field: &str,
) -> Option<RootId> {
    let mt = cx.get_meta_descriptor(val);
    if matches!(cx.value_type_rooted(mt), None | Some(ValueType::Undefined | ValueType::Null)) {
        return None;
    }
    let key = cx.string_rooted(field);
    let hook = cx.raw_get(mt, key);
    if matches!(cx.value_type_rooted(hook), None | Some(ValueType::Undefined | ValueType::Null)) {
        None
    } else {
        Some(hook)
    }
}

pub fn tostring_bytes(cx: &mut NativeContext<'_>, val: RootId) -> Result<Vec<u8>, RootedError> {
    if let Some(hook) = lookup_meta_field(cx, val, "__tostring") {
        let undef = cx.undefined();
        let res = cx.call_rooted(hook, undef, &[val])?;
        if let Some(bytes) = extract_lua_bytes(cx, res)? {
            return Ok(bytes);
        }
        return Err(raise_msg(cx, "'__tostring' must return a string"));
    }
    if let Some(bytes) = extract_lua_bytes(cx, val)? {
        return Ok(bytes);
    }
    if let Some(i) = cx.from_exact_int64(val) {
        return Ok(i.to_string().into_bytes());
    }
    match cx.value_type_rooted(val) {
        Some(ValueType::Undefined | ValueType::Null) | None => Ok(b"nil".to_vec()),
        Some(ValueType::Boolean) => Ok(if cx.truthy_rooted(val)? { b"true".to_vec() } else { b"false".to_vec() }),
        Some(ValueType::Number) => Ok(format_lua_float(cx.to_number(val)?).into_bytes()),
        Some(_) => {
            let kind = lua_type_name(cx, val);
            let name_prefix = meta_name_prefix(cx, val)?.unwrap_or_else(|| kind.to_owned());
            let ptr = cx.heap_identity_rooted(val).unwrap_or(0);
            Ok(format!("{name_prefix}: 0x{ptr:x}").into_bytes())
        }
    }
}

fn meta_name_prefix(cx: &mut NativeContext<'_>, val: RootId) -> Result<Option<String>, RootedError> {
    let Some(name_val) = lookup_meta_field(cx, val, "__name") else {
        return Ok(None);
    };
    Ok(extract_lua_bytes(cx, name_val)?.map(|b| String::from_utf8_lossy(&b).into_owned()))
}
