//! Static shape-specialized object runtime allocation, field lookup, and field mutation.

use crate::abi::*;
use crate::gc;
use crate::sys;

#[unsafe(no_mangle)]
pub static mut STRUCT_SHAPES_PTR: *const StructShapeDesc = core::ptr::null();

#[inline]
pub unsafe fn struct_shape(shape_id: u16) -> &'static StructShapeDesc {
    unsafe { &*STRUCT_SHAPES_PTR.add(shape_id as usize) }
}

#[inline]
pub unsafe fn struct_byte_size(shape_id: u16) -> usize {
    unsafe { struct_shape(shape_id).byte_size as usize }
}

#[inline]
pub unsafe fn struct_ptr_mask(shape_id: u16) -> u64 {
    unsafe { struct_shape(shape_id).ptr_mask }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rt_struct_alloc(shape_id: u16) -> u64 {
    let shape = unsafe { struct_shape(shape_id) };
    let id = unsafe { gc::next_obj_id() };
    let ptr = unsafe { gc::alloc_bytes(shape.byte_size as usize) };
    unsafe {
        *(ptr.add(STRUCT_HDR_OFF) as *mut u64) = make_hdr(KIND_STRUCT, shape_id, id);
        *(ptr.add(STRUCT_META_OFF) as *mut u64) = VAL_NIL;
        let fields = ptr.add(STRUCT_FIELDS_OFF) as *mut u64;
        let n = shape.num_fields as usize;
        let mask = shape.ptr_mask;
        let mut i = 0;
        while i < n {
            *fields.add(i) = if ((mask >> i) & 1) != 0 { VAL_NIL } else { 0 };
            i += 1;
        }
    }
    (ptr as u64 & PAYLOAD_MASK) | TAG_OBJ_BASE
}

unsafe fn find_field(shape: &StructShapeDesc, key: u64) -> Option<&'static StructFieldDesc> {
    if tag_of(key) != TAG_STR {
        return None;
    }
    let key_hash = unsafe { crate::string::str_hash(key) };
    let key_ptr = (key & PAYLOAD_MASK) as *const u8;
    let (kp, kl) = unsafe { crate::string::str_bytes(key) };
    let n = shape.num_fields as usize;
    let mut i = 0;
    while i < n {
        let fd = unsafe { &*shape.fields_ptr.add(i) };
        if fd.hash == key_hash {
            if fd.key_str_ptr == key_ptr {
                return Some(fd);
            }
            let flen = unsafe { *(fd.key_str_ptr.add(STR_LEN_OFF) as *const u64) } as usize;
            let fbytes = unsafe { fd.key_str_ptr.add(STR_INLINE_DATA_OFF) };
            if flen == kl && unsafe { sys::memcmp(kp.cast(), fbytes.cast(), kl) } == 0 {
                return Some(fd);
            }
        }
        i += 1;
    }
    None
}

pub unsafe fn struct_raw_get(obj_val: u64, key: u64) -> u64 {
    let ptr = (obj_val & PAYLOAD_MASK) as *const u8;
    let shape_id = hdr_sub(unsafe { *(ptr.add(STRUCT_HDR_OFF) as *const u64) });
    let shape = unsafe { struct_shape(shape_id) };
    let Some(fd) = (unsafe { find_field(shape, key) }) else {
        return VAL_NIL;
    };
    let raw = unsafe { *(ptr.add(fd.offset as usize) as *const u64) };
    match fd.kind {
        FIELD_VAL => raw,
        FIELD_I64 => crate::string::box_int_or_float(raw as i64),
        FIELD_F64 => raw,
        FIELD_BOOL => if raw != 0 { VAL_TRUE } else { VAL_FALSE },
        _ => VAL_NIL,
    }
}

pub unsafe fn struct_set(obj_val: u64, key: u64, val: u64) {
    let ptr = (obj_val & PAYLOAD_MASK) as *mut u8;
    let shape_id = hdr_sub(unsafe { *(ptr.add(STRUCT_HDR_OFF) as *const u64) });
    let shape = unsafe { struct_shape(shape_id) };
    let Some(fd) = (unsafe { find_field(shape, key) }) else {
        unsafe { crate::stdlib::raise_msg(b"struct field missing") };
    };
    let word = match fd.kind {
        FIELD_VAL => val,
        FIELD_I64 => crate::val::to_i64_checked(val) as u64,
        FIELD_F64 => crate::val::to_f64_checked(val).to_bits(),
        FIELD_BOOL => u64::from(is_truthy(val)),
        _ => val,
    };
    unsafe { *(ptr.add(fd.offset as usize) as *mut u64) = word };
}
