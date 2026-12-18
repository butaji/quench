//! Shared NaN-boxed value representation and object layout constants.

#![allow(dead_code)]

pub const TAG_SHIFT: u32 = 48;
pub const SIGN_EXT_SHIFT: u32 = 16;
pub const PAYLOAD_MASK: u64 = 0x0000_FFFF_FFFF_FFFF;
pub const PTR_ALIGN: usize = 8;

/// Top 16 bits for tagged values start at `0xFFF9` to clear hardware x86-64 NaN (`0xFFF8`).
pub const TAG_NIL_BOOL: u64 = 0xFFF9;
pub const TAG_INT: u64 = 0xFFFA;
pub const TAG_STR: u64 = 0xFFFB;
pub const TAG_TBL: u64 = 0xFFFC;
pub const TAG_ARR: u64 = 0xFFFD;
pub const TAG_FN: u64 = 0xFFFE;
pub const TAG_OBJ: u64 = 0xFFFF;

pub const VAL_NIL: u64 = TAG_NIL_BOOL << TAG_SHIFT;
pub const VAL_FALSE: u64 = VAL_NIL | 1;
pub const VAL_TRUE: u64 = VAL_NIL | 2;
pub const TOMBSTONE_KEY: u64 = (TAG_OBJ << TAG_SHIFT) | 1;

pub const TAG_INT_BASE: u64 = TAG_INT << TAG_SHIFT;
pub const TAG_STR_BASE: u64 = TAG_STR << TAG_SHIFT;
pub const TAG_TBL_BASE: u64 = TAG_TBL << TAG_SHIFT;
pub const TAG_ARR_BASE: u64 = TAG_ARR << TAG_SHIFT;
pub const TAG_FN_BASE: u64 = TAG_FN << TAG_SHIFT;
pub const TAG_OBJ_BASE: u64 = TAG_OBJ << TAG_SHIFT;
pub const QNAN_TAG_MIN: u64 = VAL_NIL;

pub const I48_MIN: i64 = -(1_i64 << 47);
pub const I48_MAX: i64 = (1_i64 << 47) - 1;
pub const INT_NIL_SENTINEL: i64 = i64::MIN;

pub const HDR_FWD_BIT: u64 = 1;
pub const KIND_SHIFT: u32 = 1;
pub const KIND_MASK: u64 = 0x7;
pub const SUB_SHIFT: u32 = 4;
pub const SUB_MASK: u64 = 0xFFF;
pub const META_SHIFT: u32 = 16;

pub const KIND_STR: u64 = 1;
pub const KIND_TBL: u64 = 2;
pub const KIND_ARR: u64 = 3;
pub const KIND_CLOSURE: u64 = 4;
pub const KIND_UPVAL: u64 = 5;
pub const KIND_STRUCT: u64 = 6;
pub const KIND_RAW_BUF: u64 = 7;

pub const RAW_SUB_BYTES: u16 = 0;
pub const RAW_SUB_VALS: u16 = 1;

pub const STR_SUB_INLINE: u16 = 0;
pub const STR_SUB_SLICE: u16 = 1;

pub const ARR_BYTE_BOOL: u16 = 0;
pub const ARR_INT64: u16 = 1;
pub const ARR_FLOAT64: u16 = 2;
pub const ARR_VAL: u16 = 3;
pub const ARR_SIZED_VAL: u16 = 4;

pub const BYTE_NIL: u8 = 0;
pub const BYTE_FALSE: u8 = 1;
pub const BYTE_TRUE: u8 = 2;

pub const RAW_BUF_HDR_OFF: usize = 0;
pub const RAW_BUF_DATA_OFF: usize = 8;

pub const STR_HDR_OFF: usize = 0;
pub const STR_LEN_OFF: usize = 8;
pub const STR_HASH_OFF: usize = 16;
pub const STR_INLINE_DATA_OFF: usize = 24;
pub const STR_SLICE_BASE_OFF: usize = 24;
pub const STR_SLICE_OFFSET_OFF: usize = 32;
pub const STR_SLICE_SIZE: usize = 40;
pub const STATIC_BYTE_STR_SIZE: usize = 32;
pub const STATIC_BYTE_STR_SHIFT: i64 = 5;

pub const ARR_HDR_OFF: usize = 0;
pub const ARR_DATA_OFF: usize = 8;
pub const ARR_CAP_OFF: usize = 16;
pub const ARR_LEN_OFF: usize = 24;
pub const ARR_SIZE: usize = 32;

pub const TBL_HDR_OFF: usize = 0;
pub const TBL_ARR_DATA_OFF: usize = 8;
pub const TBL_ARR_CAP_OFF: usize = 16;
pub const TBL_HASH_DATA_OFF: usize = 24;
pub const TBL_HASH_MASK_OFF: usize = 32;
pub const TBL_HASH_USED_OFF: usize = 40;
pub const TBL_META_OFF: usize = 48;
pub const TBL_SIZE: usize = 56;

pub const CLOSURE_HDR_OFF: usize = 0;
pub const CLOSURE_FN_OFF: usize = 8;
pub const CLOSURE_ENV_OFF: usize = 16;

pub const UPVAL_HDR_OFF: usize = 0;
pub const UPVAL_VAL_OFF: usize = 8;
pub const UPVAL_SIZE: usize = 16;

pub const STRUCT_HDR_OFF: usize = 0;
pub const STRUCT_META_OFF: usize = 8;
pub const STRUCT_FIELDS_OFF: usize = 16;
pub const MAX_STRUCT_FIELDS: usize = 64;

pub const FIELD_VAL: u8 = 0;
pub const FIELD_I64: u8 = 1;
pub const FIELD_F64: u8 = 2;
pub const FIELD_BOOL: u8 = 3;
pub const FIELD_I64_OPT: u8 = 4;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct StructFieldDesc {
    pub key_str_ptr: *const u8,
    pub hash: u64,
    pub offset: u16,
    pub kind: u8,
    pub _pad: [u8; 5],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct StructShapeDesc {
    pub byte_size: u32,
    pub num_fields: u16,
    pub _pad: u16,
    pub ptr_mask: u64,
    pub fields_ptr: *const StructFieldDesc,
}

#[inline]
pub const fn make_hdr(kind: u64, sub: u16, meta: u64) -> u64 {
    ((kind & KIND_MASK) << KIND_SHIFT) | ((sub as u64 & SUB_MASK) << SUB_SHIFT) | (meta << META_SHIFT)
}

#[inline]
pub const fn hdr_kind(hdr: u64) -> u64 {
    (hdr >> KIND_SHIFT) & KIND_MASK
}

#[inline]
pub const fn hdr_sub(hdr: u64) -> u16 {
    ((hdr >> SUB_SHIFT) & SUB_MASK) as u16
}

#[inline]
pub const fn hdr_meta(hdr: u64) -> u64 {
    hdr >> META_SHIFT
}

#[inline]
pub const fn fits_i48(n: i64) -> bool {
    n >= I48_MIN && n <= I48_MAX
}

#[inline]
pub const fn box_i48(n: i64) -> u64 {
    ((n as u64) & PAYLOAD_MASK) | TAG_INT_BASE
}

#[inline]
pub const fn unbox_i48(v: u64) -> i64 {
    ((v as i64) << SIGN_EXT_SHIFT) >> SIGN_EXT_SHIFT
}

#[inline]
pub const fn tag_of(v: u64) -> u64 {
    v >> TAG_SHIFT
}

#[inline]
pub const fn is_int(v: u64) -> bool {
    tag_of(v) == TAG_INT
}

#[inline]
pub const fn is_float(v: u64) -> bool {
    v < QNAN_TAG_MIN
}

#[inline]
pub const fn is_truthy(v: u64) -> bool {
    (v ^ VAL_NIL) > 1
}

#[inline]
pub const fn align_up_8(n: usize) -> usize {
    let mask = PTR_ALIGN - 1;
    (n + mask) & !mask
}

/// FNV-1a 64-bit string hash shared between compile-time string interning and runtime hashing.
pub const fn fnv1a_hash(bytes: &[u8]) -> u64 {
    const OFFSET_BASIS: u64 = 0xCBF2_9CE4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01B3;
    let mut hash = OFFSET_BASIS;
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u64;
        hash = hash.wrapping_mul(PRIME);
        i += 1;
    }
    hash
}
