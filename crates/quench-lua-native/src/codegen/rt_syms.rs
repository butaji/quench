//! Declarations of `rt_bare` symbols and runtime signatures in Cranelift `ObjectModule`.

use cranelift_codegen::ir::types::{F64, I16, I64, I8};
use cranelift_codegen::ir::{self, AbiParam};
use cranelift_module::{DataId, FuncId as ClifFuncId, Linkage, Module};
use cranelift_object::ObjectModule;

pub(super) const BUILTIN_SYM_COUNT: usize = 46;

const BUILTIN_SYM_NAMES: [&str; BUILTIN_SYM_COUNT] = [
    "LUA_FN_PRINT",
    "LUA_FN_ERROR",
    "LUA_FN_ASSERT",
    "LUA_FN_PCALL",
    "LUA_FN_TONUMBER",
    "LUA_FN_TOSTRING",
    "LUA_FN_TYPE",
    "LUA_FN_NEXT",
    "LUA_FN_PAIRS",
    "LUA_FN_IPAIRS",
    "LUA_FN_SETMETATABLE",
    "LUA_FN_GETMETATABLE",
    "LUA_FN_SELECT",
    "LUA_FN_RAWGET",
    "LUA_FN_RAWSET",
    "LUA_FN_RAWEQUAL",
    "LUA_FN_RAWLEN",
    "LUA_FN_REQUIRE",
    "LUA_FN_MATH_ABS",
    "LUA_FN_MATH_FLOOR",
    "LUA_FN_MATH_CEIL",
    "LUA_FN_MATH_SQRT",
    "LUA_FN_MATH_SIN",
    "LUA_FN_MATH_COS",
    "LUA_FN_MATH_MIN",
    "LUA_FN_MATH_MAX",
    "LUA_FN_MATH_FMOD",
    "LUA_FN_MATH_TYPE",
    "LUA_FN_BIT_BAND",
    "LUA_FN_BIT_BOR",
    "LUA_FN_BIT_BXOR",
    "LUA_FN_BIT_BNOT",
    "LUA_FN_BIT_LSHIFT",
    "LUA_FN_BIT_RSHIFT",
    "LUA_FN_TBL_NEW",
    "LUA_FN_TBL_INSERT",
    "LUA_FN_TBL_REMOVE",
    "LUA_FN_TBL_CONCAT",
    "LUA_FN_STR_LEN",
    "LUA_FN_STR_SUB",
    "LUA_FN_STR_BYTE",
    "LUA_FN_STR_CHAR",
    "LUA_FN_STR_REP",
    "LUA_FN_STR_FORMAT",
    "LUA_FN_IO_WRITE",
    "LUA_FN_IO_FLUSH",
];

pub(super) struct RtSymbols {
    pub(super) arena_base: DataId,
    pub(super) alloc_bits: DataId,
    pub(super) global_roots_ptr: DataId,
    pub(super) global_roots_len: DataId,
    pub(super) heap_ptr: DataId,
    pub(super) heap_end: DataId,
    pub(super) next_obj_id: DataId,
    pub(super) struct_shapes_ptr: DataId,
    pub(super) lua_arg_table: DataId,
    pub(super) extra_rets: DataId,
    pub(super) extra_ret_count: DataId,
    pub(super) ascii_singles: DataId,
    pub(super) builtin_closures: [DataId; BUILTIN_SYM_COUNT],
    pub(super) tbl_new: ClifFuncId,
    pub(super) tbl_get: ClifFuncId,
    pub(super) tbl_get_int: ClifFuncId,
    pub(super) tbl_set: ClifFuncId,
    pub(super) tbl_set_int: ClifFuncId,
    pub(super) tbl_len: ClifFuncId,
    pub(super) arr_new: ClifFuncId,
    pub(super) sized_arr_new: ClifFuncId,
    pub(super) struct_alloc: ClifFuncId,
    pub(super) arr_get_byte: ClifFuncId,
    pub(super) arr_set_byte: ClifFuncId,
    pub(super) arr_fill_byte: ClifFuncId,
    pub(super) arr_get_i64: ClifFuncId,
    pub(super) arr_set_i64: ClifFuncId,
    pub(super) arr_get_f64: ClifFuncId,
    pub(super) arr_set_f64: ClifFuncId,
    pub(super) arr_len: ClifFuncId,
    pub(super) str_concat: ClifFuncId,
    pub(super) closure_new: ClifFuncId,
    pub(super) closure_set_env: ClifFuncId,
    pub(super) upval_new: ClifFuncId,
    pub(super) call: ClifFuncId,
    pub(super) add: ClifFuncId,
    pub(super) sub: ClifFuncId,
    pub(super) mul: ClifFuncId,
    pub(super) div: ClifFuncId,
    pub(super) idiv: ClifFuncId,
    pub(super) rmod: ClifFuncId,
    pub(super) pow: ClifFuncId,
    pub(super) neg: ClifFuncId,
    pub(super) band: ClifFuncId,
    pub(super) bor: ClifFuncId,
    pub(super) bxor: ClifFuncId,
    pub(super) bnot: ClifFuncId,
    pub(super) shl: ClifFuncId,
    pub(super) shr: ClifFuncId,
    pub(super) val_eq: ClifFuncId,
    pub(super) val_lt: ClifFuncId,
    pub(super) val_le: ClifFuncId,
    pub(super) len: ClifFuncId,
    pub(super) stdlib_table: ClifFuncId,
    pub(super) math_sqrt: ClifFuncId,
    pub(super) math_sin: ClifFuncId,
    pub(super) math_cos: ClifFuncId,
    pub(super) math_floor: ClifFuncId,
    pub(super) math_abs: ClifFuncId,
    pub(super) to_f64: ClifFuncId,
    pub(super) pic_method: ClifFuncId,
    pub(super) intern_meta: ClifFuncId,
    pub(super) setmetatable: ClifFuncId,
    pub(super) assert_fail: ClifFuncId,
    pub(super) raise_index_nil: ClifFuncId,
    pub(super) dead_call: ClifFuncId,
}

impl RtSymbols {
    pub(super) fn declare(m: &mut ObjectModule) -> Result<Self, String> {
        let z = ClifFuncId::from_u32(0);
        let mut builtin_closures = [DataId::from_u32(0); BUILTIN_SYM_COUNT];
        for (idx, name) in BUILTIN_SYM_NAMES.iter().enumerate() {
            builtin_closures[idx] = decl_data(m, name, false)?;
        }
        let mut syms = Self::empty(z, builtin_closures, m)?;
        syms.init_table_and_arr(m)?;
        syms.init_ops_and_math(m)?;
        Ok(syms)
    }

    fn empty(z: ClifFuncId, builtin_closures: [DataId; BUILTIN_SYM_COUNT], m: &mut ObjectModule) -> Result<Self, String> {
        Ok(Self {
            arena_base: decl_data(m, "ARENA_BASE", true)?,
            alloc_bits: decl_data(m, "ALLOC_BITS", true)?,
            global_roots_ptr: decl_data(m, "GLOBAL_ROOTS_PTR", true)?,
            global_roots_len: decl_data(m, "GLOBAL_ROOTS_LEN", true)?,
            heap_ptr: decl_data(m, "HEAP_PTR", true)?,
            heap_end: decl_data(m, "HEAP_END", true)?,
            next_obj_id: decl_data(m, "NEXT_OBJ_ID", true)?,
            struct_shapes_ptr: decl_data(m, "STRUCT_SHAPES_PTR", true)?,
            lua_arg_table: decl_data(m, "LUA_ARG_TABLE", true)?,
            extra_rets: decl_data(m, "EXTRA_RETS", true)?,
            extra_ret_count: decl_data(m, "EXTRA_RET_COUNT", true)?,
            ascii_singles: decl_data(m, "ASCII_SINGLES", false)?,
            builtin_closures,
            tbl_new: z, tbl_get: z, tbl_get_int: z, tbl_set: z, tbl_set_int: z, tbl_len: z,
            arr_new: z, sized_arr_new: z, struct_alloc: z, arr_get_byte: z, arr_set_byte: z, arr_fill_byte: z,
            arr_get_i64: z, arr_set_i64: z, arr_get_f64: z, arr_set_f64: z, arr_len: z,
            str_concat: z, closure_new: z, closure_set_env: z, upval_new: z, call: z,
            add: z, sub: z, mul: z, div: z, idiv: z, rmod: z, pow: z, neg: z,
            band: z, bor: z, bxor: z, bnot: z, shl: z, shr: z,
            val_eq: z, val_lt: z, val_le: z, len: z, stdlib_table: z,
            math_sqrt: z, math_sin: z, math_cos: z, math_floor: z, math_abs: z,
            to_f64: z, pic_method: z, intern_meta: z, setmetatable: z, assert_fail: z,
            raise_index_nil: z, dead_call: z,
        })
    }

    fn init_table_and_arr(&mut self, m: &mut ObjectModule) -> Result<(), String> {
        self.tbl_new = decl_fn(m, "rt_tbl_new", &[I64, I64], Some(I64))?;
        self.tbl_get = decl_fn(m, "rt_tbl_get", &[I64, I64], Some(I64))?;
        self.tbl_get_int = decl_fn(m, "rt_tbl_get_int", &[I64, I64], Some(I64))?;
        self.tbl_set = decl_fn(m, "rt_tbl_set", &[I64, I64, I64], None)?;
        self.tbl_set_int = decl_fn(m, "rt_tbl_set_int", &[I64, I64, I64], None)?;
        self.tbl_len = decl_fn(m, "rt_tbl_len", &[I64], Some(I64))?;
        self.arr_new = decl_fn(m, "rt_arr_new", &[I16, I64], Some(I64))?;
        self.sized_arr_new = decl_fn(m, "rt_sized_arr_new", &[I64, I64], Some(I64))?;
        self.struct_alloc = decl_fn(m, "rt_struct_alloc", &[I16], Some(I64))?;
        self.arr_get_byte = decl_fn(m, "rt_arr_get_byte", &[I64, I64], Some(I64))?;
        self.arr_set_byte = decl_fn(m, "rt_arr_set_byte", &[I64, I64, I64], None)?;
        self.arr_fill_byte = decl_fn(m, "rt_arr_fill_byte", &[I64, I64, I64, I8], None)?;
        self.arr_get_i64 = decl_fn(m, "rt_arr_get_i64", &[I64, I64], Some(I64))?;
        self.arr_set_i64 = decl_fn(m, "rt_arr_set_i64", &[I64, I64, I64], None)?;
        self.arr_get_f64 = decl_fn(m, "rt_arr_get_f64", &[I64, I64], Some(I64))?;
        self.arr_set_f64 = decl_fn(m, "rt_arr_set_f64", &[I64, I64, I64], None)?;
        self.arr_len = decl_fn(m, "rt_arr_len", &[I64], Some(I64))?;
        self.str_concat = decl_fn(m, "rt_str_concat", &[I64, I64], Some(I64))?;
        self.closure_new = decl_fn(m, "rt_closure_new", &[I64, I16, I64], Some(I64))?;
        self.closure_set_env = decl_fn(m, "rt_closure_set_env", &[I64, I64, I64], None)?;
        self.upval_new = decl_fn(m, "rt_upval_new", &[I64], Some(I64))?;
        self.call = decl_fn(m, "rt_call", &[I64, I64, I64], Some(I64))?;
        Ok(())
    }

    fn init_ops_and_math(&mut self, m: &mut ObjectModule) -> Result<(), String> {
        self.add = decl_fn(m, "rt_add", &[I64, I64], Some(I64))?;
        self.sub = decl_fn(m, "rt_sub", &[I64, I64], Some(I64))?;
        self.mul = decl_fn(m, "rt_mul", &[I64, I64], Some(I64))?;
        self.div = decl_fn(m, "rt_div", &[I64, I64], Some(I64))?;
        self.idiv = decl_fn(m, "rt_idiv", &[I64, I64], Some(I64))?;
        self.rmod = decl_fn(m, "rt_mod", &[I64, I64], Some(I64))?;
        self.pow = decl_fn(m, "rt_pow", &[I64, I64], Some(I64))?;
        self.neg = decl_fn(m, "rt_neg", &[I64], Some(I64))?;
        self.band = decl_fn(m, "rt_band", &[I64, I64], Some(I64))?;
        self.bor = decl_fn(m, "rt_bor", &[I64, I64], Some(I64))?;
        self.bxor = decl_fn(m, "rt_bxor", &[I64, I64], Some(I64))?;
        self.bnot = decl_fn(m, "rt_bnot", &[I64], Some(I64))?;
        self.shl = decl_fn(m, "rt_shl", &[I64, I64], Some(I64))?;
        self.shr = decl_fn(m, "rt_shr", &[I64, I64], Some(I64))?;
        self.val_eq = decl_fn(m, "rt_val_eq", &[I64, I64], Some(I8))?;
        self.val_lt = decl_fn(m, "rt_val_lt", &[I64, I64], Some(I8))?;
        self.val_le = decl_fn(m, "rt_val_le", &[I64, I64], Some(I8))?;
        self.len = decl_fn(m, "rt_len", &[I64], Some(I64))?;
        self.stdlib_table = decl_fn(m, "rt_stdlib_table", &[I64], Some(I64))?;
        self.math_sqrt = decl_fn(m, "rt_math_sqrt", &[F64], Some(F64))?;
        self.math_sin = decl_fn(m, "rt_math_sin", &[F64], Some(F64))?;
        self.math_cos = decl_fn(m, "rt_math_cos", &[F64], Some(F64))?;
        self.math_floor = decl_fn(m, "rt_math_floor", &[F64], Some(F64))?;
        self.math_abs = decl_fn(m, "rt_math_abs", &[F64], Some(F64))?;
        self.to_f64 = decl_fn(m, "rt_to_f64", &[I64], Some(F64))?;
        self.pic_method = decl_fn(m, "rt_pic_method", &[I64, I64, I64], Some(I64))?;
        self.intern_meta = decl_fn(m, "rt_intern_meta", &[I64, I64], Some(I64))?;
        self.setmetatable = decl_fn(m, "rt_setmetatable", &[I64, I64], Some(I64))?;
        self.assert_fail = decl_fn(m, "rt_assert_fail", &[I8, I64], None)?;
        self.raise_index_nil = decl_fn(m, "rt_raise_index_nil", &[], None)?;
        self.dead_call = decl_fn(m, "rt_dead_call", &[I64, I64, I64], Some(I64))?;
        Ok(())
    }
}

fn decl_data(m: &mut ObjectModule, name: &str, writable: bool) -> Result<DataId, String> {
    m.declare_data(name, Linkage::Import, writable, false).map_err(|e| e.to_string())
}

fn decl_fn(
    m: &mut ObjectModule,
    name: &str,
    params: &[ir::Type],
    ret: Option<ir::Type>,
) -> Result<ClifFuncId, String> {
    let mut sig = ir::Signature::new(m.isa().default_call_conv());
    for &ty in params {
        sig.params.push(AbiParam::new(ty));
    }
    if let Some(r) = ret {
        sig.returns.push(AbiParam::new(r));
    }
    m.declare_function(name, Linkage::Import, &sig).map_err(|e| e.to_string())
}
