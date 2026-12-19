//! Type lattice, 256-site bitsets, whole-program facts, and operator typing rules.

use quench_lua::ast::{BinOp, UnOp};

use crate::hir::{BuiltinFn, FuncId, StrId, TableSiteId};

pub const SITE_WORDS: usize = 8;
pub const BITS_PER_WORD: usize = 64;
pub const MAX_TRACKED_SITES: usize = SITE_WORDS * BITS_PER_WORD;
const FLAG_NIL: u8 = 1;
const FLAG_MIXED: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct SiteMask {
    words: [u64; SITE_WORDS],
    flags: u8,
}

impl SiteMask {
    pub const EMPTY: Self = Self { words: [0; SITE_WORDS], flags: 0 };
    pub const NIL: Self = Self { words: [0; SITE_WORDS], flags: FLAG_NIL };
    pub const MIXED: Self = Self { words: [0; SITE_WORDS], flags: FLAG_MIXED };

    pub fn single(site: TableSiteId) -> Self {
        let idx = site.0 as usize;
        if idx >= MAX_TRACKED_SITES {
            return Self::MIXED;
        }
        let mut out = Self::EMPTY;
        out.words[idx / BITS_PER_WORD] = 1_u64 << (idx % BITS_PER_WORD);
        out
    }

    pub fn union(mut self, other: Self) -> Self {
        for (dst, src) in self.words.iter_mut().zip(other.words) {
            *dst |= src;
        }
        self.flags |= other.flags;
        self
    }

    pub fn with_nil(mut self) -> Self {
        self.flags |= FLAG_NIL;
        self
    }

    pub fn without_nil(mut self) -> Self {
        self.flags &= !FLAG_NIL;
        self
    }

    pub fn is_mixed(self) -> bool {
        (self.flags & FLAG_MIXED) != 0
    }

    pub fn has_nil(self) -> bool {
        (self.flags & FLAG_NIL) != 0
    }

    pub fn has_any_site(self) -> bool {
        self.words.iter().any(|&w| w != 0)
    }

    pub fn overlaps(self, other: Self) -> bool {
        self.words.iter().zip(other.words).any(|(a, b)| (a & b) != 0)
    }

    pub fn contains_site(self, idx: usize) -> bool {
        idx < MAX_TRACKED_SITES
            && (self.words[idx / BITS_PER_WORD] & (1_u64 << (idx % BITS_PER_WORD))) != 0
    }

    pub fn iter_sites(self) -> impl Iterator<Item = usize> {
        iter_word_bits(self.words)
    }
}

fn iter_word_bits(words: [u64; SITE_WORDS]) -> impl Iterator<Item = usize> {
    let mut wi = 0_usize;
    let mut cur = words[0];
    std::iter::from_fn(move || {
        while cur == 0 {
            wi += 1;
            if wi >= SITE_WORDS {
                return None;
            }
            cur = words[wi];
        }
        let bit = cur.trailing_zeros() as usize;
        cur &= cur - 1;
        Some(wi * BITS_PER_WORD + bit)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct FnMask {
    words: [u64; SITE_WORDS],
    mixed: bool,
}

impl FnMask {
    pub const EMPTY: Self = Self { words: [0; SITE_WORDS], mixed: false };
    pub const MIXED: Self = Self { words: [0; SITE_WORDS], mixed: true };

    pub fn single(fid: FuncId) -> Self {
        let idx = fid.0 as usize;
        if idx >= MAX_TRACKED_SITES {
            return Self::MIXED;
        }
        let mut out = Self::EMPTY;
        out.words[idx / BITS_PER_WORD] = 1_u64 << (idx % BITS_PER_WORD);
        out
    }

    pub fn union(mut self, other: Self) -> Self {
        for (dst, src) in self.words.iter_mut().zip(other.words) {
            *dst |= src;
        }
        self.mixed |= other.mixed;
        self
    }

    pub fn is_mixed(self) -> bool {
        self.mixed
    }

    pub fn has_any_fn(self) -> bool {
        self.words.iter().any(|&w| w != 0)
    }

    pub fn iter_fns(self) -> impl Iterator<Item = usize> {
        iter_word_bits(self.words)
    }

    pub fn single_fn(self) -> Option<FuncId> {
        if self.mixed {
            return None;
        }
        let mut it = self.iter_fns();
        let first = it.next()?;
        it.next().is_none().then_some(FuncId(first as u32))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValType {
    Unknown,
    Nil,
    Bool,
    Int,
    IntOrNil,
    Float,
    Str,
    Arr(u16, bool, bool, u16),
    SizedArr(StrId, bool, u16),
    Struct(u16, bool),
    Table,
    Fn(Option<FuncId>),
    Builtin(BuiltinFn),
    Any,
}

impl ValType {
    pub fn join(self, other: Self) -> Self {
        if self == other {
            return self;
        }
        match (self, other) {
            (Self::Unknown, x) | (x, Self::Unknown) => x,
            (Self::Int | Self::Nil, Self::Int | Self::Nil)
            | (Self::IntOrNil, Self::Int | Self::Nil)
            | (Self::Int | Self::Nil, Self::IntOrNil) => Self::IntOrNil,
            (Self::Arr(k, _, l, e), Self::Nil) | (Self::Nil, Self::Arr(k, _, l, e)) => {
                Self::Arr(k, true, l, e)
            }
            (Self::Arr(k1, n1, l1, e1), Self::Arr(k2, n2, l2, e2)) if k1 == k2 => {
                Self::Arr(k1, n1 || n2, l1 || l2, if e1 == e2 { e1 } else { 0 })
            }
            (Self::SizedArr(k, _, e), Self::Nil) | (Self::Nil, Self::SizedArr(k, _, e)) => {
                Self::SizedArr(k, true, e)
            }
            (Self::SizedArr(k1, n1, e1), Self::SizedArr(k2, n2, e2)) if k1 == k2 => {
                Self::SizedArr(k1, n1 || n2, if e1 == e2 { e1 } else { 0 })
            }
            (Self::Struct(s, _), Self::Nil) | (Self::Nil, Self::Struct(s, _)) => Self::Struct(s, true),
            (Self::Struct(s1, n1), Self::Struct(s2, n2)) if s1 == s2 => Self::Struct(s1, n1 || n2),
            (Self::Table, Self::Nil)
            | (Self::Nil, Self::Table)
            | (Self::Table | Self::Arr(..) | Self::SizedArr(..), Self::Struct(..))
            | (Self::Struct(..), Self::Table | Self::Arr(..) | Self::SizedArr(..) | Self::Struct(..))
            | (Self::Table, Self::Arr(..) | Self::SizedArr(..))
            | (Self::Arr(..) | Self::SizedArr(..), Self::Table)
            | (Self::Arr(..), Self::Arr(..))
            | (Self::SizedArr(..), Self::SizedArr(..))
            | (Self::Arr(..), Self::SizedArr(..))
            | (Self::SizedArr(..), Self::Arr(..)) => Self::Table,
            (Self::Fn(a), Self::Fn(b)) => Self::Fn(if a == b { a } else { None }),
            _ => Self::Any,
        }
    }
}

#[derive(Clone, Debug)]
pub struct StructFieldInfo {
    pub key: StrId,
    pub offset: u16,
    pub kind: u8,
    pub val_ty: ValType,
    pub always_init: bool,
}

#[derive(Clone, Debug)]
pub struct StructShapeInfo {
    pub shape_id: u16,
    pub byte_size: u32,
    pub ptr_mask: u64,
    pub fields: Vec<StructFieldInfo>,
}

pub struct ProgramFacts {
    pub local_types: Vec<Vec<ValType>>,
    pub func_returns: Vec<ValType>,
    pub global_types: Vec<ValType>,
    pub field_types: Vec<ValType>,
    pub site_arr_kind: Vec<Option<u16>>,
    pub site_arr_elem_id: Vec<u16>,
    pub site_sized_key: Vec<Option<StrId>>,
    pub arr_elem_types: Vec<ValType>,
    pub site_struct_shape: Vec<Option<u16>>,
    pub struct_shapes: Vec<StructShapeInfo>,
    pub meta_defined_keys: Vec<bool>,
    pub site_uses_len: Vec<bool>,
    pub immutable_methods: Vec<u8>,
    pub single_method_target: Vec<Option<FuncId>>,
    #[cfg_attr(not(test), expect(dead_code))]
    pub func_may_alloc: Vec<bool>,
    pub func_escapes: Vec<bool>,
    pub func_needs_closure: Vec<bool>,
    pub func_called_multi_ret: Vec<bool>,
    pub func_reachable: Vec<bool>,
    pub uses_getmetatable: bool,
    pub has_fn_index_metamethod: bool,
    pub call_mono_target: Vec<Option<FuncId>>,
    pub call_direct_no_pic: Vec<bool>,
    pub call_all_sites_mono: Vec<bool>,
    pub call_ret_types: Vec<ValType>,
    pub shared_struct_field: Vec<Option<(u64, u16, u8, ValType)>>,
}

impl ProgramFacts {
    pub fn arr_elem_ty(&self, elem_id: u16) -> ValType {
        self.arr_elem_types.get(elem_id as usize).copied().unwrap_or(ValType::Any)
    }

    pub fn find_struct_field(&self, shape_id: u16, key: StrId) -> Option<&StructFieldInfo> {
        self.struct_shapes.get(shape_id as usize)?.fields.iter().find(|f| f.key == key)
    }
}

pub fn packed_type_for_sites(
    mask: SiteMask,
    kinds: &[Option<u16>],
    site_uses_len: &[bool],
    site_elem_ids: &[u16],
    site_sized: &[Option<StrId>],
) -> Option<ValType> {
    if !mask.has_any_site() || mask.is_mixed() {
        return None;
    }
    let first_site = mask.iter_sites().next()?;
    if let Some(sk) = site_sized.get(first_site).copied().flatten() {
        return sized_type_for_sites(mask, sk, site_sized, site_elem_ids);
    }
    let mut chosen: Option<u16> = None;
    let mut track_len = false;
    let mut elem_id: Option<u16> = None;
    for site in mask.iter_sites() {
        let k = kinds.get(site).copied().flatten()?;
        if chosen.is_some_and(|prev| prev != k) {
            return None;
        }
        chosen = Some(k);
        track_len |= site_uses_len.get(site).copied().unwrap_or(true);
        let eid = site_elem_ids.get(site).copied().unwrap_or(0);
        elem_id = Some(match elem_id {
            None => eid,
            Some(prev) if prev == eid => prev,
            _ => 0,
        });
    }
    chosen.map(|k| ValType::Arr(k, mask.has_nil(), track_len, elem_id.unwrap_or(0)))
}

fn sized_type_for_sites(
    mask: SiteMask,
    sk: StrId,
    site_sized: &[Option<StrId>],
    site_elem_ids: &[u16],
) -> Option<ValType> {
    let mut elem_id: Option<u16> = None;
    for site in mask.iter_sites() {
        if site_sized.get(site).copied().flatten() != Some(sk) {
            return None;
        }
        let eid = site_elem_ids.get(site).copied().unwrap_or(0);
        elem_id = Some(match elem_id {
            None => eid,
            Some(prev) if prev == eid => prev,
            _ => 0,
        });
    }
    Some(ValType::SizedArr(sk, mask.has_nil(), elem_id.unwrap_or(0)))
}

pub fn join_val(slot: &mut ValType, next: ValType) -> bool {
    let joined = slot.join(next);
    let changed = joined != *slot;
    *slot = joined;
    changed
}

pub fn join_site(slot: &mut SiteMask, next_sites: SiteMask, next_ty: ValType) -> bool {
    let add = match next_ty {
        ValType::Table | ValType::Arr(..) | ValType::SizedArr(..) | ValType::Struct(..) => next_sites,
        ValType::Nil => SiteMask::NIL,
        ValType::Unknown => SiteMask::EMPTY,
        _ => next_sites.union(SiteMask::MIXED),
    };
    let next = slot.union(add);
    let changed = next != *slot;
    *slot = next;
    changed
}

pub fn join_fn(slot: &mut FnMask, next_fns: FnMask, next_ty: ValType) -> bool {
    let add = match next_ty {
        ValType::Unknown | ValType::Nil => FnMask::EMPTY,
        ValType::Fn(Some(fid)) => FnMask::single(fid),
        ValType::Fn(None) => next_fns,
        _ => FnMask::MIXED,
    };
    let next = slot.union(add);
    let changed = next != *slot;
    *slot = next;
    changed
}

pub fn unary_result_type(op: UnOp, inner: ValType) -> ValType {
    match op {
        UnOp::Not => ValType::Bool,
        UnOp::Len | UnOp::BitNot => ValType::Int,
        UnOp::Neg => match inner {
            ValType::Unknown => ValType::Unknown,
            ValType::Int => ValType::Int,
            ValType::Float => ValType::Float,
            _ => ValType::Any,
        },
    }
}

pub fn binary_result_type(op: BinOp, left: ValType, right: ValType) -> ValType {
    match op {
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => ValType::Bool,
        BinOp::Concat => ValType::Str,
        BinOp::Div | BinOp::Pow => ValType::Float,
        BinOp::Band | BinOp::Bor | BinOp::Bxor | BinOp::Shl | BinOp::Shr => ValType::Int,
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::IDiv | BinOp::Mod => numeric_arith_type(left, right),
        BinOp::And => match (left, right) {
            (ValType::IntOrNil, ValType::Int) => ValType::IntOrNil,
            _ => left.join(right),
        },
        BinOp::Or => match (left, right) {
            (ValType::Nil, x) => x,
            (ValType::Int, _) => ValType::Int,
            (ValType::IntOrNil, x) => ValType::Int.join(x),
            _ => left.join(right),
        },
    }
}

fn numeric_arith_type(left: ValType, right: ValType) -> ValType {
    if left == ValType::Unknown || right == ValType::Unknown {
        return ValType::Unknown;
    }
    if matches!(left, ValType::Int | ValType::IntOrNil)
        && matches!(right, ValType::Int | ValType::IntOrNil)
    {
        ValType::Int
    } else if matches!(left, ValType::Float | ValType::Int | ValType::IntOrNil)
        && matches!(right, ValType::Float | ValType::Int | ValType::IntOrNil)
    {
        ValType::Float
    } else {
        ValType::Any
    }
}

pub fn index_result_type(
    tbl: ValType,
    sites: SiteMask,
    elem_types: &[ValType],
    arr_elem_types: &[ValType],
) -> ValType {
    if tbl == ValType::Unknown {
        return ValType::Unknown;
    }
    let mut res = ValType::Unknown;
    for site in sites.iter_sites() {
        res = res.join(elem_types[site]);
    }
    if res == ValType::Unknown && !sites.is_mixed() && sites.has_any_site() {
        return ValType::Unknown;
    }
    if res != ValType::Unknown {
        return res.join(ValType::Nil);
    }
    match tbl {
        ValType::Arr(_, _, _, eid) | ValType::SizedArr(_, _, eid) if eid > 0 => {
            arr_elem_types.get(eid as usize).copied().unwrap_or(ValType::Any).join(ValType::Nil)
        }
        _ => ValType::Any,
    }
}

pub fn index_result_sites(tbl: ValType, sites: SiteMask, site_elem_sites: &[SiteMask]) -> SiteMask {
    if tbl == ValType::Unknown {
        return SiteMask::EMPTY;
    }
    let mut out = SiteMask::NIL;
    if sites.is_mixed() || !sites.has_any_site() {
        return SiteMask::MIXED;
    }
    for site in sites.iter_sites() {
        out = out.union(site_elem_sites[site]);
    }
    out
}

pub fn builtin_return_type(bf: BuiltinFn) -> ValType {
    match bf {
        BuiltinFn::MathSqrt | BuiltinFn::MathSin | BuiltinFn::MathCos => ValType::Float,
        BuiltinFn::BitBand
        | BuiltinFn::BitBor
        | BuiltinFn::BitBxor
        | BuiltinFn::BitBnot
        | BuiltinFn::BitLshift
        | BuiltinFn::BitRshift
        | BuiltinFn::StrLen
        | BuiltinFn::StrByte
        | BuiltinFn::Rawlen => ValType::Int,
        BuiltinFn::Tostring
        | BuiltinFn::Type
        | BuiltinFn::StrSub
        | BuiltinFn::StrChar
        | BuiltinFn::StrRep
        | BuiltinFn::StrFormat
        | BuiltinFn::TblConcat => ValType::Str,
        BuiltinFn::TblNew | BuiltinFn::Setmetatable => ValType::Table,
        BuiltinFn::Rawequal => ValType::Bool,
        _ => ValType::Any,
    }
}

pub fn arr_kind_for_elem(ty: ValType) -> Option<u16> {
    match ty {
        ValType::Unknown => None,
        ValType::Bool => Some(crate::abi::ARR_BYTE_BOOL),
        ValType::Int | ValType::IntOrNil => Some(crate::abi::ARR_INT64),
        ValType::Float => Some(crate::abi::ARR_FLOAT64),
        _ => Some(crate::abi::ARR_VAL),
    }
}
