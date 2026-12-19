; prims.qc: the standard library's primitives, the small generic Rust functions qc/lib/*.qc is
; written over, one row each:
;   (defprim NAME KIND (PARAM...) RUST-FUNCTION COST)
; This row is the primitive's only registration: native code calls RUST-FUNCTION directly, and
; the library's bytecode (a qc/lib edited on disk) calls the native qc_program! derives from it.
; RUST-FUNCTION takes the VM and its argument values; KIND says what it returns:
;   try      one value, or raises
;   try-all  all its values, or raises (the native code passes the program's results to fill)
; A KIND that names an operation (here `put!`, the guest-heap write) is that op at each call: the
;   call compiles to the inline op, and the row's function serves the primitive as a value.
; COST is its fast path's Ir on x86-64, the number a library function's cost is summed from.

; lib::prim::num
(defprim integer? try (x) lib::prim::num::is_integer 3)
(defprim float? try (x) lib::prim::num::is_float 3)
(defprim to-num try (x) lib::prim::num::to_num 6)
(defprim to-int try (x) lib::prim::num::to_int 8)
(defprim float->int try (x) lib::prim::num::float_to_int 6)
(defprim float-floor try (x) lib::prim::num::float_floor 8)
(defprim ftrunc try (x) lib::prim::num::ftrunc 3)
(defprim float-ceil try (x) lib::prim::num::float_ceil 8)
(defprim fsqrt try (x) lib::prim::num::fsqrt 3)
(defprim fsin try (x) lib::prim::num::fsin 20)
(defprim fcos try (x) lib::prim::num::fcos 20)
(defprim ftan try (x) lib::prim::num::ftan 20)
(defprim fasin try (x) lib::prim::num::fasin 20)
(defprim facos try (x) lib::prim::num::facos 20)
(defprim fatan2 try (x y) lib::prim::num::fatan2 20)
(defprim fexp try (x) lib::prim::num::fexp 20)
(defprim fln try (x) lib::prim::num::fln 20)
(defprim flog2 try (x) lib::prim::num::flog2 20)
(defprim flog10 try (x) lib::prim::num::flog10 20)
(defprim fabs try (x) lib::prim::num::fabs 3)
(defprim frem try (x y) lib::prim::num::frem 20)
(defprim trunc-rem try (x y) lib::prim::num::trunc_rem 6)
(defprim ult try (x y) lib::prim::num::ult 4)

; lib::prim::error
(defprim arg-error try (x y z) lib::prim::error::arg_error 0)
(defprim lib-error try (x) lib::prim::error::lib_error 0)

; qc::primitives
(defprim fail try (x) qc::primitives::fail 1)

; qc::par: the map of a pure function on worker VMs, its cost the inline map's dispatch
(defprim par-map try (f xs) qc::par::par_map 40)

; lib::prim::base
(defprim to-string try (x) lib::prim::base::to_string 40)
(defprim to-number try (x) lib::prim::base::to_number 15)
(defprim parse-radix try (x y) lib::prim::base::parse_radix 30)
(defprim where try (x) lib::prim::base::where_at 60)
(defprim write try (x) lib::prim::base::write 30)
(defprim raw-equal try (x y) lib::prim::base::raw_equal 12)
(defprim raw-len try (x) lib::prim::base::raw_len 10)
(defprim raw-get try (x y) lib::prim::base::raw_get 20)
(defprim raw-set try (x y z) lib::prim::base::raw_set 30)
(defprim heap-set put! (x y z) lib::prim::base::heap_set 30)
(defprim get-metatable try (x) lib::prim::base::get_metatable 8)
(defprim set-metatable try (x y) lib::prim::base::set_metatable 12)
(defprim metafield try (x y) lib::prim::base::metafield 60)
(defprim next* try-all (x y) lib::prim::base::next 40)
(defprim lib-len try (x) lib::prim::base::lib_len 10)
(defprim spread* try-all (x y) lib::prim::base::spread 30)

; lib::prim::string
(defprim to-str try (x) lib::prim::string::to_str 4)
(defprim str-len try (x) lib::prim::string::len 6)
(defprim str-sub try (x y z) lib::prim::string::sub 60)
(defprim str-byte try (x y) lib::prim::string::byte 8)
(defprim str-char try (x) lib::prim::string::char 50)
(defprim str-prefix? try (x y) lib::prim::string::has_prefix 10)
(defprim str-lower try (x) lib::prim::string::lower 60)
(defprim str-upper try (x) lib::prim::string::upper 60)
(defprim str-reverse try (x) lib::prim::string::reverse 60)
(defprim str-rep try (x y z) lib::prim::string::rep 60)
(defprim str-join try (x y z) lib::prim::string::join 60)

; lib::prim::text
(defprim nil? try (x) lib::prim::text::is_nil 2)
(defprim boolean? try (x) lib::prim::text::is_boolean 4)
(defprim number? try (x) lib::prim::text::is_number 4)
(defprim string? try (x) lib::prim::text::is_string 2)
(defprim table? try (x) lib::prim::text::is_table 2)
(defprim function? try (x) lib::prim::text::is_function 2)
