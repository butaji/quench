//! Lua built-in global and internal runtime helper callbacks.

use super::{LuaHost, clear_multi, set_multi};
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};

const END_ARG_IDX: usize = 2;

pub(super) fn lua_pcall(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(&callee) = args.first() else {
        return Ok(cx.boolean(false));
    };
    let undef = cx.undefined();
    match cx.call_rooted(callee, undef, &args[1..]) {
        Ok(res) => {
            let extra: Vec<RootId> = std::iter::once(res)
                .chain(cx.host_as::<LuaHost>().multi.clone())
                .collect();
            set_multi(cx, &extra)?;
            Ok(cx.boolean(true))
        }
        Err(err) => {
            let msg = err
                .exception
                .unwrap_or_else(|| cx.string_rooted(&err.error.to_string()));
            set_multi(cx, &[msg])?;
            Ok(cx.boolean(false))
        }
    }
}

pub(super) fn lua_error(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let val = args.first().copied().unwrap_or_else(|| cx.undefined());
    Err(cx.throw(val))
}

pub(super) fn lua_assert(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let cond = args.first().copied().unwrap_or_else(|| cx.undefined());
    let is_falsy = matches!(cx.value_type_rooted(cond), Some(ValueType::Undefined))
        || (cx.value_type_rooted(cond) == Some(ValueType::Boolean) && !cx.truthy_rooted(cond)?);
    if is_falsy {
        let msg = args
            .get(1)
            .copied()
            .unwrap_or_else(|| cx.string_rooted("assertion failed!"));
        return Err(cx.throw(msg));
    }
    if args.len() > 1 {
        set_multi(cx, &args[1..])?;
    }
    Ok(cond)
}

pub(super) fn lua_select(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(&sel) = args.first() else {
        return Ok(cx.undefined());
    };
    if cx.string_text(sel)?.as_deref() == Some("#") {
        return Ok(cx.number(args.len().saturating_sub(1) as f64));
    }
    let idx = (cx.to_number(sel)? as isize).max(1) as usize;
    if idx >= args.len() {
        return Ok(cx.undefined());
    }
    set_multi(cx, &args[idx + 1..])?;
    Ok(args[idx])
}

pub(super) fn lua_unpack(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let tbl = args.first().copied().unwrap_or_else(|| cx.undefined());
    let i = args
        .get(1)
        .and_then(|&r| cx.to_number(r).ok())
        .unwrap_or(1.0) as usize;
    let j = args
        .get(END_ARG_IDX)
        .and_then(|&r| cx.to_number(r).ok())
        .map(|n| n as usize)
        .unwrap_or_else(|| lua_seq_len(cx, tbl).unwrap_or(0));
    if i > j {
        return Ok(cx.undefined());
    }
    let mut vals = Vec::with_capacity(j - i + 1);
    for idx in i..=j {
        let k = cx.number(idx as f64);
        vals.push(cx.get_property_rooted(tbl, k)?);
    }
    set_multi(cx, &vals[1..])?;
    Ok(vals[0])
}

pub(super) fn lua_rawget(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (Some(&t), Some(&k)) = (args.first(), args.get(1)) else {
        return Ok(cx.undefined());
    };
    if cx.own_property_fields_rooted(t, k)?.is_some() {
        cx.get_property_rooted(t, k)
    } else {
        Ok(cx.undefined())
    }
}

pub(super) fn lua_rawset(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (Some(&t), Some(&k), Some(&v)) = (args.first(), args.get(1), args.get(END_ARG_IDX)) else {
        return Ok(cx.undefined());
    };
    cx.set_property_rooted(t, k, v, t)?;
    Ok(t)
}

pub(super) fn lua_rawequal(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (Some(&a), Some(&b)) = (args.first(), args.get(1)) else {
        return Ok(cx.boolean(false));
    };
    let eq = cx.same_value_rooted(a, b)?;
    Ok(cx.boolean(eq))
}

pub(super) fn lua_seq_len(cx: &mut NativeContext<'_>, root: RootId) -> Result<usize, RootedError> {
    if let Some(len) = cx.array_len_rooted(root) {
        let mut cur = len.saturating_sub(1);
        while cur > 0 {
            let k = cx.number(cur as f64);
            let v = cx.get_property_rooted(root, k)?;
            if !matches!(cx.value_type_rooted(v), Some(ValueType::Undefined)) {
                return Ok(cur);
            }
            cur -= 1;
        }
        return Ok(0);
    }
    if let Some(s) = cx.string_text(root)? {
        return Ok(s.len());
    }
    let mut i = 1usize;
    loop {
        let k = cx.number(i as f64);
        let v = cx.get_property_rooted(root, k)?;
        if matches!(cx.value_type_rooted(v), Some(ValueType::Undefined)) {
            return Ok(i - 1);
        }
        i += 1;
    }
}

pub(super) fn lua_len(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let val = args.first().copied().unwrap_or_else(|| cx.undefined());
    let len = lua_seq_len(cx, val)?;
    Ok(cx.number(len as f64))
}

pub(super) fn lua_mret(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    set_multi(cx, args)?;
    Ok(cx.undefined())
}

pub(super) fn lua_mget(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let idx = args
        .first()
        .and_then(|&r| cx.to_number(r).ok())
        .unwrap_or(0.0) as usize;
    let val = cx.host_as::<LuaHost>().multi.get(idx).copied();
    Ok(val.unwrap_or_else(|| cx.undefined()))
}

pub(super) fn lua_mclear(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    _args: &[RootId],
) -> Result<RootId, RootedError> {
    clear_multi(cx);
    Ok(cx.undefined())
}

pub(super) fn lua_mcall(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(&callee) = args.first() else {
        return Ok(cx.undefined());
    };
    let old_multi = std::mem::take(&mut cx.host_as::<LuaHost>().multi);
    let mut call_args: Vec<RootId> = args[1..].to_vec();
    call_args.extend(old_multi.iter().copied());
    let undef = cx.undefined();
    let result = cx.call_rooted(callee, undef, &call_args);
    for root in old_multi {
        cx.release_root(root);
    }
    result
}

pub(super) fn lua_vret(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(&arr) = args.first() else {
        clear_multi(cx);
        return Ok(cx.undefined());
    };
    let len = cx.array_len_rooted(arr).unwrap_or(0);
    if len == 0 {
        clear_multi(cx);
        return Ok(cx.undefined());
    }
    let first_k = cx.number(0.0);
    let first = cx.get_property_rooted(arr, first_k)?;
    let mut extra = Vec::with_capacity(len.saturating_sub(1));
    for idx in 1..len {
        let k = cx.number(idx as f64);
        extra.push(cx.get_property_rooted(arr, k)?);
    }
    set_multi(cx, &extra)?;
    Ok(first)
}

fn arg_num(cx: &mut NativeContext<'_>, args: &[RootId], idx: usize) -> Result<f64, RootedError> {
    let val = match args.get(idx) {
        Some(&r) => r,
        None => cx.undefined(),
    };
    cx.to_number(val)
}

pub(super) fn lua_mod(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let a = arg_num(cx, args, 0)?;
    let b = arg_num(cx, args, 1)?;
    Ok(cx.number(a - (a / b).floor() * b))
}

pub(super) fn lua_idiv(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let a = arg_num(cx, args, 0)?;
    let b = arg_num(cx, args, 1)?;
    Ok(cx.number((a / b).floor()))
}
