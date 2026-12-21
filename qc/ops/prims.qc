; prims.qc: the primitive blocks every instruction Block is composed of, one row each:
;   (defprim NAME KIND RUST-FUNCTION COST [BODY])
; RUST-FUNCTION is a function of src/vm/prim (or a Vm runtime method) as the ops module names it;
; a row with a BODY writes it as (PATH PARAM-TYPE... RET-TYPE), the signature its Rust function is
; printed with from the body (qc/rust-prims.qc, the types in its vocabulary);
; COST is its fast path's Ir on x86-64, the number a composition's cost is summed from: measured
; (callgrind, per execution over AWFY) as the Ir of an op built on it less the Move op's operand
; decode, store and dispatch (7 Ir), or read off the printed handler for prims no hot op isolates.
; KIND says how a use reads (first argument the destination where the kind produces a value):
;   val      DST = f(...)                      a value; nested, an expression
;   act      f(...)                            an effect that needs no resume point
;   opt      guard: Some(v) => DST = v, then   None => else
;   refine   an opt guard over an Option a temporary already holds (no call in the lowered code)
;   test     guard: true => then               false => else
;   try      DST = f(...)?                     may raise or reenter: the resume point is saved first
;   try-act  f(...)?                           as try, without a value
;   sync     f(...)                            may collect: the resume point is saved first
;   frame    DST = f(next, ...)?               moves frames and records the resume point itself
;   end      ends the chain: goto PC, enter (PC, BASE), done
; A hot prim also has a body, `(fn (PARAM...) EXPR)` over its arguments (after the destination),
; which qc/unfold-prims.qc unfolds into the op Blocks; the printers lower its machine forms one to
; one. A parameter a `case` dispatches on is static. Machine forms, on words unless named:
;   iadd isub imul udiv sdiv band bor bxor ishl sshr ushr clz srem  word arithmetic
;   eq ne slt sle ult ugt                                    compares, to a bool
;   iadd-ovf isub-ovf  signed overflow of a sum or a difference, to a bool (true: it overflows i64)
;   and or not (bools)  select (bool, word, word)  word (a bool as 0 or 1)
;   f64 (a word's bits as a float)  bits  sitof (a signed word as a float)
;   fadd fsub fmul fdiv fneg ffloor fsqrt ftoi  flt fle fne  floats
;   load load32 (an address's word, u32)  store store32 (address, word; its low 32 bits)  seq
;   frozen (an address's word its object keeps for life: a pure load)
;   fill (address, count, word: the word stored to count words from the address)
;   copy (to, from, count: count words copied forward)
;   let if case some none, (bind (NAME OPT) BODY): BODY with NAME bound to OPT's some, else none
;   constants: Rust paths, (offset-of TYPE FIELD), (size-of TYPE)
; It mirrors the Rust function exactly, a None being the op's slow path.

; ---- the value layout (value.rs names every bit) ----
(defword (tag x) (ushr x crate::value::PAYLOAD_BITS))
(defword (is-tag x t) (eq (tag x) t))
(defword (is-int x) (is-tag x crate::value::TAG_INT))
; TAG_INT is all ones: two words AND to it exactly when both are integers.
(defword (both-int x y) (is-int (band x y)))
(defword (is-float x) (ult (tag x) crate::value::TAG_MIN))
(defword (is-number x) (or (is-int x) (is-float x)))
(defword (box-shift) (isub u64::BITS crate::value::PAYLOAD_BITS))
(defword (int-bits) (ishl crate::value::TAG_INT crate::value::PAYLOAD_BITS))
(defword (as-int x) (sshr (ishl x (box-shift)) (box-shift)))
(defword (box-int i) (bor (band i crate::value::PAYLOAD_MASK) (int-bits)))
(defword (fits? i) (eq (as-int i) i))
; A float result is its own bits: a NaN the hardware made is a NaN word of either sign (value.rs).
(defword (box-float f) (bits f))
; An unboxed integer converts to a float exactly (48 bits).
(defword (number x) (if (is-int x) (sitof (as-int x)) (f64 x)))
; Nil and false differ in one bit: OR it in and compare with false.
(defword (truth x) (ne (bor x (bxor crate::value::NIL_BITS crate::value::FALSE_BITS)) crate::value::FALSE_BITS))
(defword (boolean c) (select c crate::value::TRUE_BITS crate::value::FALSE_BITS))
(defword (flag x) (ne x 0))

; ---- an immediate (i X) is the integer its signed field (z X) holds, boxed: what is known of it
; is read, not tested (qc/unfold-prims.qc applies these laws) ----
(deflaw (tag (i f)) crate::value::TAG_INT)
(deflaw (is-float (i f)) 0)
(deflaw (as-int (i f)) (z f))
(deflaw (top (i f)) (ishl (z f) (box-shift)))
(deflaw (number (i f)) (sitof (z f)))
(deflaw (both-int x (i f)) (is-int x))
(deflaw (both-int (i f) y) (is-int y))
; ---- integer arithmetic: unboxed in and out, else the slow path ----
; The payloads added in the top 48 bits, where signed overflow is the 48-bit overflow.
(defword (top x) (ishl x (box-shift)))
(defword (boxed-sum s) (bor (sshr s (box-shift)) (int-bits)))
(defword (sum-of xs ys s) (if (iadd-ovf xs ys) (none) (some (boxed-sum s))))
(defword (difference-of xs ys s) (if (isub-ovf xs ys) (none) (some (boxed-sum s))))
(defword (fitting r) (if (fits? r) (some (box-int r)) (none)))
(defword (magnitude-bits a) (isub u64::BITS (clz (select (slt a 0) (isub 0 a) a))))
; A product cannot overflow i64 while its factors' magnitudes take fewer bits than its sign bit;
; a larger one does not fit unboxed either, and takes the exact slow path.
(defword (product-of a b)
  (if (ugt (iadd (magnitude-bits a) (magnitude-bits b)) (isub u64::BITS 1)) (none) (fitting (imul a b))))
(defword (modulo-of a b)
  (if (eq b 0) (none)
      (let (r (srem a b)) (some (box-int (select (and (ne r 0) (slt (bxor r b) 0)) (iadd r b) r))))))
; Floor division of unboxed integers: the quotient rounds toward minus infinity (the remainder's
; sign differs from the divisor's: one step down). A quotient outside 48 bits takes the slow path.
(defword (quotient-of a b)
  (if (eq b 0) (none)
      (let (q (sdiv a b))
        (let (r (isub a (imul q b)))
          (fitting (isub q (word (and (ne r 0) (slt (bxor a b) 0)))))))))
(defword (int-arith op x y)
  (case op
    (Arith::Add (let (xs (top x)) (let (ys (top y)) (sum-of xs ys (iadd xs ys)))))
    (Arith::Sub (let (xs (top x)) (let (ys (top y)) (difference-of xs ys (isub xs ys)))))
    (Arith::Mul (product-of (as-int x) (as-int y)))
    (Arith::Mod (modulo-of (as-int x) (as-int y)))
    (Arith::IDiv (quotient-of (as-int x) (as-int y)))
    (Arith::BAnd (some (band x y)))
    (Arith::BOr (some (bor x y)))
    (Arith::BXor (some (box-int (bxor x y))))
    (Arith::AShr (some (box-int (sshr (sshr (ishl (as-int x) 32) 32) (band (as-int y) 31)))))
    (Arith::UShr (some (box-int (ushr (band (as-int x) 4294967295) (band (as-int y) 31)))))
    (Arith::Shl (if (ult (as-int y) 48) (fitting (ishl (as-int x) (as-int y))) (none)))
    (Arith::Shr (if (ult (as-int y) 64) (fitting (ushr (as-int x) (as-int y))) (none)))
    (Arith::Div (some (box-float (fdiv (sitof (as-int x)) (sitof (as-int y))))))
    (Arith::Unm (fitting (isub 0 (as-int x))))
    (Arith::BNot (some (bxor x crate::value::PAYLOAD_MASK)))
    (else (none))))
; The floor of a float quotient below 2^52 in magnitude (its bits under 1075 << 52, the bits of
; 2^52, which excludes nan and inf): truncate, step down for a negative fraction. A zero keeps the sign of q.
(defword (floor-quotient q)
  (if (ult (ushr (ishl (bits q) 1) 1) (ishl 1075 52))
      (let (t (ftoi q))
        (let (n (isub t (word (flt q (sitof t)))))
          (if (eq n 0) (some (bits (fmul q (f64 0)))) (some (bits (sitof n))))))
      (none)))
; Float `%` and `^` call libm: they stay on the slow path.
(defword (float-arith op a b)
  (case op
    (Arith::Add (some (box-float (fadd a b))))
    (Arith::Sub (some (box-float (fsub a b))))
    (Arith::Mul (some (box-float (fmul a b))))
    (Arith::Div (some (box-float (fdiv a b))))
    (Arith::IDiv (floor-quotient (fdiv a b)))
    (Arith::Unm (some (box-float (fneg a))))
    (else (none))))

; ---- comparison ----
(defword (int-order ord a b) (case ord (Order::Lt (slt a b)) (Order::Le (sle a b))))
(defword (float-order ord a b) (case ord (Order::Lt (flt a b)) (Order::Le (fle a b))))

; ---- the numeric for's registers: R[a] index, R[a+1] count, R[a+2] step, R[a+3] control ----
(defword (loop-index) 0)
(defword (loop-count) 1)
(defword (loop-step) 2)
(defword (loop-control) 3)
(defword (reg base a i) (iadd base (imul (iadd a i) (size-of crate::value::Value))))

; ---- tables: the header's fields and the site's (heap/table.rs, vm/site.rs) ----
(defword (address x) (band x crate::value::PAYLOAD_MASK))
(defword (table-shape tp) (load (iadd tp crate::heap::table::layout::SHAPE)))
(defword (table-meta tp) (load (iadd tp crate::heap::table::layout::META)))
(defword (table-slots tp) (load (iadd tp crate::heap::table::layout::SLOTS)))
(defword (table-arr tp) (load (iadd tp crate::heap::table::layout::ARR)))
(defword (table-arr-len tp) (load32 (iadd tp crate::heap::table::layout::ARR_LEN)))
(defword (table-slot-cap tp) (load32 (iadd tp crate::heap::table::layout::SLOT_CAP)))
(defword (table-arr-cap tp) (load32 (iadd tp crate::heap::table::layout::ARR_CAP)))
(defword (table-hash tp) (load (iadd tp crate::heap::table::layout::HASH)))
; The site's ways (vm/site.rs): way 0 and way 1 are its first two entries; a way word takes
; a way's address. Store sites use way 0 only, and `site-next` is the site's.
(defword (way0 s) (iadd s (offset-of crate::vm::site::Site ways)))
(defword (way1 s) (iadd s (iadd (offset-of crate::vm::site::Site ways) (size-of crate::vm::site::Way))))
(defword (way-shape w) (load (iadd w (offset-of crate::vm::site::Way shape))))
(defword (way-mshape w) (load (iadd w (offset-of crate::vm::site::Way mshape))))
(defword (way-holder w) (load (iadd w (offset-of crate::vm::site::Way holder))))
(defword (way-value w) (load (iadd w (offset-of crate::vm::site::Way value))))
(defword (way-slot w) (load32 (iadd w (offset-of crate::vm::site::Way slot))))
(defword (way-mslot w) (load32 (iadd w (offset-of crate::vm::site::Way mslot))))
(defword (item base i) (iadd base (imul i (size-of crate::value::Value))))
(defword (is-table t) (is-tag t crate::value::TAG_TABLE))
; Way W caches a dictionary-mode table's hash entry (vm/site.rs).
(defword (dictionary? w) (eq (way-shape w) crate::vm::site::DICT_ENTRY))
; The value word of the hash entry a dictionary way caches for table TP, while the entry still
; holds the way's key with a non-nil value (heap/hash.rs: the entries follow the block header).
(defword (dict-entry tp w)
  (let (b (table-hash tp))
    (if (eq b 0) (none)
        (let (slot (way-slot w))
          (if (ult slot (load32 (iadd b (offset-of crate::heap::hash::Block cap))))
              (let (e (iadd (iadd b (size-of crate::heap::hash::Block)) (imul slot (size-of crate::heap::hash::Entry))))
                (let (at (iadd e (size-of crate::value::Value)))
                  (if (and (eq (load e) (way-holder w)) (ne (load at) crate::value::NIL_BITS)) (some at) (none))))
              (none))))))
; The receiver of way W's shape: its table, else the next way.
(defword (of-shape t w) (eq (table-shape (address t)) (way-shape w)))
; Its metatable has the shape and `__index` the way was filled with.
(defword (meta-matches tp w)
  (let (m (table-meta tp))
    (if (eq m 0) 0
        (if (eq (table-shape m) (way-mshape w))
            (word (eq (load (item (table-slots m) (way-mslot w))) (way-holder w)))
            0))))
(defword (table-watchers tp) (load (iadd tp crate::heap::table::layout::WATCHERS)))
(defword (site-next s) (load (iadd s (offset-of crate::vm::site::Site next))))
(defword (inherited tp w) (if (flag (meta-matches tp w)) (some (way-value w)) (none)))
(defword (absent tp) (if (eq (table-meta tp) 0) (some crate::value::NIL_BITS) (none)))
; The own field of way W's shape: its slot when set, else the metatable's answer.
(defword (own-get tp w)
  (let (slot (way-slot w))
    (if (ne slot crate::heap::shape::NO_SLOT)
        (let (v (load (item (table-slots tp) slot)))
          (if (ne v crate::value::NIL_BITS) (some v) (absent tp)))
        (absent tp))))
; A way whose key slot may be unset: the slot when set, else the inherited answer.
(defword (slot-or-proto tp w)
  (let (v (load (item (table-slots tp) (way-slot w))))
    (if (ne v crate::value::NIL_BITS) (some v) (inherited tp w))))

; Values.
(defprim move val (prim::id value value) 2 (fn (x) x))
(defprim bool val (prim::boolean usize value) 2 (fn (f) (boolean (flag f))))
(defprim truthy val (Value::truthy value bool) 3 (fn (x) (word (truth x))))
(defprim js-truthy val (prim::js_truthy value value bool) 10
  (fn (x k)
    (if (or (or (eq x crate::value::NIL_BITS) (eq x crate::value::FALSE_BITS)) (eq x k)) 0
        (if (is-int x) (word (ne (as-int x) 0))
            (if (is-float x)
                (let (a (ushr (ishl x 1) 1)) (word (and (ne a 0) (ult a (iadd (ishl 2047 52) 1)))))
                (if (is-tag x crate::value::TAG_STR)
                    (word (ne (load32 (iadd (band x crate::value::PAYLOAD_MASK) (offset-of crate::heap::str::Str len))) 0))
                    1))))))
(defprim js-new-ret val (prim::js_new_ret value value value) 4
  (fn (o r) (select (or (is-table r) (is-tag r crate::value::TAG_FUNC)) r o)))
; JS ToInt32 of a float's bits: the truncation of x mod 2^32, as a signed 32-bit integer. A NaN, an
; infinity and a magnitude below 1 (zero included) are 0. For a finite x in [1, 2^1024) the significand m
; (the implicit bit included) times 2^sh is the integer's magnitude: a left shift by sh < 32 (its low 32
; bits), or a right shift of -sh <= 52 bits. The sign is applied to the magnitude's two's complement.
(defword (int32-of-float x)
  (let (e (band (ushr x 52) 2047))
    (let (live (and (ne e 2047) (not (ult e 1023))))
      (let (sh (select live (isub e 1075) 0))
        (let (m (bor (band x 4503599627370495) (select (ne e 0) 4503599627370496 0)))
          (let (mag (select (slt sh 0)
                            (ushr m (select (slt sh 0) (isub 0 sh) 0))
                            (select (ult sh 32) (ishl m (select (ult sh 32) sh 0)) 0)))
            (let (w (select (ne (ushr x 63) 0) (isub 0 mag) mag))
              (box-int (sshr (ishl (select live w 0) 32) 32)))))))))
(defprim js-i32-int val (prim::js_i32_int value value) 3
  (fn (x) (box-int (sshr (ishl (as-int x) 32) 32))))
; ToInt32 of any value that is not an integer: a float (above), true as 1, every other value as 0.
(defprim js-to-i32 val (prim::js_to_i32 value value) 10
  (fn (x) (if (is-float x) (int32-of-float x) (box-int (word (eq x crate::value::TRUE_BITS))))))
(defprim not val (prim::not value value) 8 (fn (x) (boolean (not (truth x)))))
(defprim arith opt (prim::arith arith value value opt-value) 13
  (fn (op x y)
    (if (both-int x y) (int-arith op x y)
        (if (and (is-float x) (is-float y)) (float-arith op (f64 x) (f64 y)) (none)))))
(defprim arith-float opt (prim::arith_float arith value value opt-value) 8 (fn (op x k) (if (is-number x) (float-arith op (number x) (f64 k)) (none))))
; An integer fact includes boxed i64s. Only inline integers carry the payload
; int-arith reads. A representation miss takes the exact runtime, as arith's does.
(defprim arith-int opt (prim::arith_int arith value value opt-value) 9
  (fn (op x y) (if (both-int x y) (int-arith op x y) (none))))
(defprim arith-num opt (prim::arith_num arith value value opt-value) 9 (fn (op x y) (if (and (is-number x) (is-number y)) (float-arith op (number x) (number y)) (none))))
(defprim kind-of val (crate::vm::prim::kind_of vm value value) 4)
(defprim eq opt (prim::eq value value opt-bool) 12
  (fn (x y)
    (if (eq x y) (some (word (ne (bor x crate::value::SIGN_BIT) crate::value::NAN_WORD)))
        ; Unequal words are unequal values but for two numbers (an integer and a float, -0 and 0)
        ; or two tables (__eq): decided when both are integers, either is a string, or one only
        ; is a table.
        (if (or (or (both-int x y) (or (is-tag x crate::value::TAG_STR) (is-tag y crate::value::TAG_STR)))
                (or (ne (is-table x) (is-table y))
                    (and (is-table x) (and (is-table y)
                         (and (eq (table-meta (address x)) 0) (eq (table-meta (address y)) 0))))))
            (some 0) (none)))))
; Primitive equality (rawequal, `prim::raw_eq`): equal words are equal unless a NaN; unequal words are
; equal only as numbers (number, eq_num): an int or a BigInt (its i64 on the heap), a float exact
; to an integer when it is integral within the i64 range (float_to_int).
(defword (numeric? x) (or (is-number x) (is-tag x crate::value::TAG_BIGINT)))
(defword (big-value x) (load (iadd (address x) (offset-of crate::heap::func::BigInt v))))
(defword (int-of x) (if (is-int x) (as-int x) (big-value x)))
(defword (float-int-eq f i)
  (and (and (not (fne (ffloor f) f)) (fle (fneg (f64 4890909195324358656)) f))
       (and (flt f (f64 4890909195324358656)) (eq (ftoi f) i))))
(defword (num-eq x y)
  (if (is-float x)
      (if (is-float y) (not (fne (f64 x) (f64 y))) (float-int-eq (f64 x) (int-of y)))
      (if (is-float y) (float-int-eq (f64 y) (int-of x)) (eq (int-of x) (int-of y)))))
(defprim raw-eq val (prim::raw_eq value value bool) 12
  (fn (x y)
    (if (eq x y) (word (not (and (is-float x) (fne (f64 x) (f64 x)))))
        (if (numeric? x) (if (numeric? y) (word (num-eq x y)) 0) 0))))
(defprim same? test (prim::same value value bool) 1 (fn (x y) (eq x y)))
(defprim order opt (prim::order order value value opt-bool) 11
  (fn (ord x y)
    (if (both-int x y) (some (word (int-order ord (as-int x) (as-int y))))
        (if (is-float x)
            (if (is-float y) (some (word (float-order ord (f64 x) (f64 y))))
                (if (is-int y) (some (word (float-order ord (f64 x) (sitof (as-int y))))) (none)))
            (if (and (is-int x) (is-float y)) (some (word (float-order ord (sitof (as-int x)) (f64 y))))
                (none))))))
(defprim non-nil opt (prim::non_nil value opt-value) 2 (fn (x) (if (eq x crate::value::NIL_BITS) (none) (some x))))
(defprim some refine prim::some 1)

; Control.
(defprim differs test (prim::differs bool usize bool) 2 (fn (c f) (ne (flag c) (flag f))))
(defprim pick val (prim::pick bool code code code) 3 (fn (c a b) (select c a b)))
(defprim pick-word val (prim::pick_word word code code code) 3 (fn (c a b) (select (flag c) a b)))
(defprim goto end dispatch 3)
(defprim enter end dispatch 3)
; The running frame has returned: its chain ends, and no code reads its registers again.
(defprim leave end Status::Done 1)
(defprim done end Status::Done 1)
; Runs the chain of the frame just pushed to its return (a call's composition): an error, or a
; native stack too deep for another, is the caller's error.
(defprim run frame (Vm::run unit) 6)

; Tables.
(defprim globals val (Vm::globals_value vm value) 1
  (fn (vm) (bor (load (iadd vm (offset-of crate::vm::Vm globals))) (ishl crate::value::TAG_TABLE crate::value::PAYLOAD_BITS))))
(defprim str-of val (prim::str_of value str) 0
  (fn (k) (address k)))
; The hot prims check the site's first entry (way 0; a dictionary entry is way 0 too), as the
; monomorphic hit always did. The `-alt` prims check way 1 right after (table.qc), so a site of two
; shapes is answered in place, in every tier; only a miss of both goes to the runtime.
(defprim field-get opt (prim::field_get value site opt-value) 18
  (fn (t s)
    (if (is-table t)
        (let (tp (address t))
          (if (of-shape t (way0 s)) (own-get tp (way0 s))
              (if (dictionary? (way0 s)) (bind (at (dict-entry tp (way0 s))) (some (load at))) (none))))
        (none))))
(defprim field-get-alt opt (prim::field_get_alt value site opt-value) 10
  (fn (t s) (if (is-table t) (if (of-shape t (way1 s)) (own-get (address t) (way1 s)) (none)) (none))))
(defprim proto-get opt (prim::proto_get value site opt-value) 8
  (fn (t s) (if (is-table t) (if (of-shape t (way0 s)) (inherited (address t) (way0 s)) (none)) (none))))
(defprim proto-get-alt opt (prim::proto_get_alt value site opt-value) 8
  (fn (t s) (if (is-table t) (if (of-shape t (way1 s)) (inherited (address t) (way1 s)) (none)) (none))))
(defprim slot-or-proto-get opt (prim::slot_or_proto_get value site opt-value) 11
  (fn (t s) (if (is-table t) (if (of-shape t (way0 s)) (slot-or-proto (address t) (way0 s)) (none)) (none))))
(defprim slot-or-proto-get-alt opt (prim::slot_or_proto_get_alt value site opt-value) 11
  (fn (t s) (if (is-table t) (if (of-shape t (way1 s)) (slot-or-proto (address t) (way1 s)) (none)) (none))))
(defprim field-set test (prim::field_set vm value site value bool) 26
  (fn (vm t s v)
    (if (is-table t)
        (let (tp (address t))
          (if (eq (table-watchers tp) 0)
              (if (of-shape t (way0 s))
                  ; Its metatable has no `__newindex`: none, or one of the site's shape.
                  (let (m (table-meta tp))
                    (if (eq (site-next s) 0)
                        (let (n (way-slot (way0 s)))
                          ; A set slot is overwritten whatever the metatable (no metamethod applies).
                          (if (or (or (eq m 0) (eq (table-shape m) (way-mshape (way0 s)))) (ne (load (item (table-slots tp) n)) crate::value::NIL_BITS))
                              (if (fits (way-shape (way0 s)) n v) (seq (store-slot tp n v) (some)) (none))
                              (none)))
                        ; A new key: its slot is the next one, the shape the transition's.
                        (if (or (eq m 0) (eq (table-shape m) (way-mshape (way0 s))))
                            (let (n (way-slot (way0 s)))
                              (if (and (ult n (table-slot-cap tp)) (fits (site-next s) n v))
                                  (seq (store-slot tp n v)
                                       (store-shape tp (site-next s))
                                       (some))
                                  (none)))
                            (none))))
                  (if (dictionary? (way0 s)) (bind (at (dict-entry tp (way0 s))) (if (eq v crate::value::NIL_BITS) (none) (seq (store-entry at v) (some)))) (none)))
              (none)))
        (none))))
; The raw value of string key K in table T (nil when absent) through the VM's direct-mapped
; shape/key slot cache (table.rs str_get_cached).
(defprim str-get-cached val (crate::vm::prim::str_get_cached vm value value value) 8)
; The item I of Block T (nil past its items): the Block's own read, through the VM.
(defprim block-get val (crate::vm::Vm::block_get vm value value value) 12)
; T[I] for a string key (its raw value; nil is the answer when T has no metatable) or an integer
; key in the array part (likewise for a nil item); integer keys past the array part and other
; keys go to the runtime.
(defprim index-get opt (prim::index_get vm value value opt-value) 24
  (fn (vm t i)
    (if (is-table t)
        (if (is-int i)
            (let (tp (address t))
              (let (k (isub (as-int i) 1))
                (if (ult k (table-arr-len tp))
                    (let (v (load (item (table-arr tp) k)))
                      (if (ne v crate::value::NIL_BITS) (some v) (absent tp)))
                    (none))))
            (if (is-tag i crate::value::TAG_STR)
                (let (v (prim str-get-cached vm t i))
                  (if (ne v crate::value::NIL_BITS) (some v) (absent (address t))))
                (none)))
        ; A Block's item (nil past its items), read in place rather than by the runtime.
        (if (is-tag t crate::value::TAG_BLOCK) (some (prim block-get vm t i)) (none)))))
; An integer-key store into the array part, or an append with room (the hash part and growth are
; the slow path's).
(defprim index-set test (prim::index_set value value value bool) 23
  (fn (t i v)
    (if (is-table t)
        (if (is-int i)
            (if (eq v crate::value::NIL_BITS) (none)
                (let (tp (address t))
                  (if (eq (table-meta tp) 0)
                      (let (k (isub (as-int i) 1))
                        (if (and (ult k (table-arr-len tp)) (holds-item (table-shape tp) v))
                            (seq (store-arr tp k v) (some))
                            ; An append with room, nothing in the hash part to move after it.
                            (if (and (and (eq k (table-arr-len tp)) (holds-item (table-shape tp) v))
                                     (and (ult k (table-arr-cap tp)) (eq (table-hash tp) 0)))
                                (seq (store-arr tp k v)
                                     (store-arr-len tp (iadd k 1))
                                     (some))
                                (none))))
                      (none))))
            (none))
        (none))))
; #T of a table without a metatable: its array part's length. A Block (its item count lives in the
; runtime's block store) and every other value are None: the Len op's runtime fallback answers them.
(defprim len-raw opt (prim::len_raw vm value opt-value) 6
  (fn (vm v)
    (if (is-table v)
        (if (eq (table-meta (address v)) 0) (some (box-int (table-arr-len (address v)))) (none))
        (none))))
(defprim new-table val (Vm::new_table vm usize usize value) 40)
(defprim kernel val (Vm::kernel_value vm usize value) 8)
(defprim js-alloc try (Vm::js_alloc value value value) 40)
(defprim set-list act (Vm::set_list vm slot usize usize usize unit) 12)

; Frame data: upvalues, closures, varargs.
; Last argument of a fixed-arity call, b includes the callee.
(defprim last-arg act (prim::last_arg slot usize usize value unit) 4
  (fn (base a b v) (store (reg base a (isub b 1)) v)))
(defprim nil-fill act (prim::nil_fill slot usize usize unit) 9 (fn (base a n) (fill (reg base a 0) (iadd n 1) crate::value::NIL_BITS)))
; ---- upvalues: the running closure sits just below the frame's base (vm/frame.rs), its upvalue
; pointers just after its header (heap/func.rs) ----
(defword (closure-of base) (address (load (isub base (size-of crate::value::Value)))))
(defword (upval-var base n)
  (load (iadd (load (iadd (iadd (closure-of base) (size-of crate::heap::func::Func)) (imul n (size-of usize))))
              crate::heap::func::layout::V)))
; The stores a handler makes into a heap object: the words mirror heap/table.rs and heap/func.rs,
; the only raw stores into a table, a dictionary entry or an upvalue.
(defword (store-slot tp i v) (store (item (table-slots tp) i) v))
; Slot I of shape SH may hold V: its kind (`Shape::kinds`, fixed for the shape's life) is any word
; or V's kind. A store that does not fit is the runtime's, which moves the table to a wider shape.
(defword (slot-kind sh i) (frozen (item (iadd sh (offset-of crate::heap::shape::Shape kinds)) i)))
; V is of kind K: one test of its tag (a float's, or the tag K is), none for any word.
(defword (of-kind k v)
  (if (eq k crate::heap::shape::KIND_ANY) 1
      (if (eq k crate::heap::shape::KIND_FLOAT) (is-float v) (is-tag v k))))
(defword (fits sh i v) (of-kind (slot-kind sh i) v))
; Every array item of a table of shape SH may be V (`Shape::items`); a store that may not is the
; runtime's, which moves the table to a shape that holds it.
(defword (holds-item sh v) (of-kind (frozen (iadd sh (offset-of crate::heap::shape::Shape items))) v))
(defword (store-shape tp s) (store (iadd tp crate::heap::table::layout::SHAPE) s))
(defword (store-arr tp k v) (store (item (table-arr tp) k) v))
(defword (store-arr-len tp n) (store32 (iadd tp crate::heap::table::layout::ARR_LEN) n))
(defword (store-entry at v) (store at v))
(defword (store-upval base n v) (store (upval-var base n) v))
(defprim upval-get val (prim::upval_get slot usize value) 5 (fn (base n) (load (upval-var base n))))
(defprim upval-set act (prim::upval_set slot usize value unit) 5 (fn (base n v) (store-upval base n v)))
(defprim closure val (Vm::make_closure vm slot usize value) 60)
; The variable arguments into R[a]...: c - 1 of them, or all (c = 0, setting `mtop`), from the frame
; below the closure: the copy's source lies under the base, its destination at or above it, so a
; forward copy is exact. A destination past the stack's end is the runtime's stack overflow: the guard is false there.
(defprim vararg test (prim::vararg vm slot usize usize bool) 20
  (fn (vm base a c)
    (let (ci (load (vm-ci vm)))
      (let (nvar (load32 (ci-nvar ci)))
        (let (dst (reg base a 0))
          (let (n (select (eq c 0) nvar (isub c 1)))
            (let (end (item dst n))
              (if (ult end (load (iadd vm (offset-of crate::vm::Vm stack_end))))
                  (seq (copy dst (item base (isub 0 (iadd nvar 1))) (select (ult n nvar) n nvar))
                       (fill (item dst nvar) (select (ult nvar n) (isub n nvar) 0) crate::value::NIL_BITS)
                       (if (eq c 0)
                           (seq (store (iadd vm (offset-of crate::vm::Vm mtop)) end)
                                (store (iadd vm (offset-of crate::vm::Vm hwm)) (select (ugt end (vm-hwm vm)) end (vm-hwm vm))))
                           0)
                       (some))
                  (none)))))))))
(defprim vararg-rt try-act (Vm::vararg_rt slot usize usize unit) 20)
; Closing the open upvalues at or above LEVEL: the open list is sorted by slot, and its top (open_top,
; the highest open slot, null when none) below LEVEL means nothing closes, a no-op. Else the runtime closes them.
(defprim close act (prim::close vm slot unit) 12
  (fn (vm level) (if (ult (vm-open-top vm) level) 0 (prim close-rt vm level))))
(defprim close-rt act (crate::vm::Vm::close_upvals vm slot unit) 12)

; Calls and returns.
; ---- frames: the VM's frame records (vm/frame.rs) and a Lua function's prototype (vm/fun.rs) ----
(defword (vm-ci vm) (iadd vm (offset-of crate::vm::Vm ci)))
(defword (ci-base ci) (iadd ci (offset-of crate::vm::frame::Ci base)))
(defword (ci-pc ci) (iadd ci (offset-of crate::vm::frame::Ci pc)))
(defword (ci-ret ci) (iadd ci (offset-of crate::vm::frame::Ci ret)))
(defword (ci-want ci) (iadd ci (offset-of crate::vm::frame::Ci want)))
(defword (ci-nvar ci) (iadd ci (offset-of crate::vm::frame::Ci nvar)))
(defword (vm-open-top vm) (load (iadd vm (offset-of crate::vm::Vm open_top))))
(defword (vm-hwm vm) (load (iadd vm (offset-of crate::vm::Vm hwm))))
(defword (fun-params fun) (frozen (iadd fun (offset-of crate::vm::fun::Fun params))))
(defword (fun-fixed fun) (frozen (iadd fun (offset-of crate::vm::fun::Fun fixed))))
(defword (fun-regs fun) (frozen (iadd fun (offset-of crate::vm::fun::Fun regs))))
(defword (fun-entry fun) (load (iadd fun (offset-of crate::vm::fun::Fun entry))))
; A Lua closure (not a native function): its object.
(defword (lua-closure f)
  (if (is-tag f crate::value::TAG_FUNC)
      (let (fp (address f))
        (if (eq (frozen (iadd fp (offset-of crate::heap::func::Func native))) 0) (some fp) (none)))
      (none)))
(defprim lua-callee opt (prim::lua_callee value opt-func) 4 (fn (f) (lua-closure f)))
(defprim count val (prim::count usize usize) 1 (fn (b) (isub b 1)))
; The values of an open list from FROM up to the top, SKIP of them not counted.
(defprim open-count val (Vm::open_count vm slot usize usize) 4
  (fn (vm from skip)
    (isub (udiv (isub (load (iadd vm (offset-of crate::vm::Vm mtop))) from) (size-of crate::value::Value)) skip)))
(defprim want val (prim::want usize i64) 1 (fn (c) (isub c 1)))
; The caller's resume point saved, the callee's record pushed: where it starts.
(defprim push-fixed opt (Vm::call_fixed vm code func slot usize i64 opt-next) 45
  (fn (vm next fp func nargs want)
    (let (fun (frozen (iadd fp (offset-of crate::heap::func::Func fun))))
      (let (base (item func 1))
        (if (or (or (ult nargs (fun-params fun)) (ugt nargs (fun-fixed fun)))
                (ugt (item base (fun-regs fun)) (vm-hwm vm)))
            (none)
            (let (ci (load (vm-ci vm)))
              (let (up (iadd ci (size-of crate::vm::frame::Ci)))
                (let (entry (fun-entry fun))
                  (seq (store (ci-pc ci) next)
                       (store (ci-base up) base)
                       (store (ci-pc up) entry)
                       (store (ci-ret up) func)
                       (store32 (ci-want up) want)
                       (store32 (ci-nvar up) 0)
                       (store (vm-ci vm) up)
                       (some entry base))))))))))
(defprim push-lua frame (Vm::call_lua code func slot usize i64 next) 60)
(defprim func-of val (prim::func_of value func) 1 (fn (f) (address f)))
; math.sqrt (the standard library's native) of one number, one result wanted: the root.
(defprim native-sqrt opt (prim::native_sqrt value value usize i64 opt-value) 6
  (fn (f x nargs want)
    ; Arity and wanted results are constants for fixed calls. Reject them before reading f.
    (if (and (eq nargs 1) (eq want 1))
        (if (is-tag f crate::value::TAG_FUNC)
            (if (eq (frozen (iadd (address f) (offset-of crate::heap::func::Func native))) crate::image::imports::MATH_SQRT)
                (if (is-number x) (some (box-float (fsqrt (number x)))) (none))
                (none))
            (none))
        (none))))
(defprim invoke try-act (Vm::invoke code slot slot usize i64 unit) 30)
; A tail call of a Lua closure taking no variable arguments, from a frame without open upvalues
; or variable arguments, that fits: the callee and its arguments move down over the frame (a
; forward copy), the missing parameters are nil, and the record is the callee's: where it starts.
(defprim tail-lua opt (Vm::tail_lua vm slot slot usize opt-next) 50
  (fn (vm base func nargs)
    (bind (fp (lua-closure (load func)))
      (let (ci (load (vm-ci vm)))
        (if (or (not (ult (vm-open-top vm) base)) (ne (load32 (ci-nvar ci)) 0)) (none)
            (let (fun (frozen (iadd fp (offset-of crate::heap::func::Func fun))))
              (if (or (or (ne (fun-fixed fun) usize::MAX) (ugt nargs (fun-params fun)))
                      (ugt (item base (fun-regs fun)) (vm-hwm vm)))
                  (none)
                  (seq (copy (isub base (size-of crate::value::Value)) func (iadd nargs 1))
                       (fill (item base nargs) (isub (fun-params fun) nargs) crate::value::NIL_BITS)
                       (store (ci-base ci) base)
                       (some (fun-entry fun) base)))))))))
(defprim tail frame (Vm::tail code slot slot usize opt-next) 40)
(defprim tfor-call try-act (Vm::tfor_call code slot usize usize unit) 30)
; A return with no upvalue open in the frame and a fixed count wanted: the results copied down,
; the rest nil-filled, the record popped. Otherwise the runtime (ret-frame-rt: closing upvalues,
; all results wanted).
(defprim ret-frame test (prim::ret_frame_fast vm slot pslot usize bool) 12
  (fn (vm base src n)
    (let (ci (load (vm-ci vm)))
      (let (want (load32 (ci-want ci)))
        (if (or (not (ult (vm-open-top vm) base)) (not (ult want 2147483648)))
            0
            (let (dst (load (ci-ret ci)))
              (seq (copy dst src n)
                   (fill (item dst n) (select (ugt want n) (isub want n) 0) crate::value::NIL_BITS)
                   (store (vm-ci vm) (isub ci (size-of crate::vm::frame::Ci)))
                   1)))))))
(defprim ret-frame-rt try-act (Vm::ret_frame slot pslot usize unit) 12)
; A return of at most one value to a caller wanting exactly that many, no upvalue open in the
; frame: the record popped.
(defprim ret-fast test (Vm::ret_fast vm slot pslot usize bool) 10
  (fn (vm base src n)
    (let (ci (load (vm-ci vm)))
      (if (or (or (ugt n 1) (not (ult (vm-open-top vm) base)))
              (ne (load32 (ci-want ci)) n))
          0
          (let (dst (load (ci-ret ci)))
            (seq (if (eq n 0) 0 (store dst (load src)))
                 (store (vm-ci vm) (isub ci (size-of crate::vm::frame::Ci)))
                 1))))))

; Loops.
(defprim int? test (Value::is_int value bool) 2 (fn (x) (is-int x)))
(defprim nonzero? test (prim::nonzero value bool) 2 (fn (n) (flag n)))
(defprim for-int act (prim::for_int slot usize unit) 10
  (fn (base a)
    (seq (store (reg base a (loop-count)) (isub (load (reg base a (loop-count))) 1))
         (let (v (box-int (iadd (as-int (load (reg base a (loop-index)))) (as-int (load (reg base a (loop-step)))))))
           (seq (store (reg base a (loop-index)) v) (store (reg base a (loop-control)) v))))))
; The integer prep fast path (prim/loops.rs): all three ints, a nonzero step, at least one step.
(defprim for-fast? test (prim::for_fast slot usize bool) 12
  (fn (base a)
    (let (i (load (reg base a (loop-index))))
      (let (l (load (reg base a (loop-count))))
        (let (s (load (reg base a (loop-step))))
          (let (ii (as-int i))
            (let (li (as-int l))
              (let (si (as-int s))
                (flag (band (word (is-int (band (band i l) s)))
                            (band (word (ne si 0))
                                  (select (slt si 0) (word (sle li ii)) (word (sle ii li))))))))))))))
(defprim for-int-prep act (prim::for_int_prep slot usize unit) 20
  (fn (base a)
    (let (ii (as-int (load (reg base a (loop-index)))))
      (let (li (as-int (load (reg base a (loop-count)))))
        (let (si (as-int (load (reg base a (loop-step)))))
          (seq (store (reg base a (loop-count)) (udiv (select (slt si 0) (isub ii li) (isub li ii)) (select (slt si 0) (isub 0 si) si)))
               (store (reg base a (loop-control)) (load (reg base a (loop-index))))))))))
; A float loop's step, in place (the fast path of for_step): the index advanced, the control
; variable set, when the loop continues; else the loop ends with nothing written. The unboxed
; integer and boxed steps stay in the runtime (for-step-rt).
(defword (loop-continues? i l s) (select (flt (f64 0) s) (word (fle i l)) (word (fle l i))))
(defprim for-step opt (prim::for_step_float slot usize opt-bool) 20
  (fn (base a)
    (if (is-float (load (reg base a (loop-step))))
        (let (s (f64 (load (reg base a (loop-step)))))
          (let (i (fadd (f64 (load (reg base a (loop-index)))) s))
            (let (l (f64 (load (reg base a (loop-count)))))
              (let (go (loop-continues? i l s))
                (seq (store (reg base a (loop-index)) (select (flag go) (box-float i) (load (reg base a (loop-index)))))
                     (store (reg base a (loop-control)) (select (flag go) (box-float i) (load (reg base a (loop-control)))))
                     (some go))))))
        (none))))
(defprim for-step-rt val (Vm::for_step vm slot usize word) 20)
; The float prep fast path (prim/loops.rs for_prep): a number init, step and limit, not both
; integers, a step that is not zero. The loop's registers are the floats; whether it runs.
(defprim for-prep opt (prim::for_prep_float slot usize opt-bool) 40
  (fn (base a)
    (let (init (load (reg base a (loop-index))))
      (let (limit (load (reg base a (loop-count))))
        (let (step (load (reg base a (loop-step))))
          (let (i (number init))
            (let (l (number limit))
              (let (s (number step))
                (if (and (and (is-number init) (is-number step))
                         (and (not (both-int init step)) (and (is-number limit) (fne s (f64 0)))))
                    (seq (store (reg base a (loop-index)) (box-float i))
                         (store (reg base a (loop-count)) (box-float l))
                         (store (reg base a (loop-step)) (box-float s))
                         (store (reg base a (loop-control)) (box-float i))
                         (some (loop-continues? i l s)))
                    (none))))))))))
(defprim for-prep-rt try (Vm::for_prep slot usize bool) 40)

; The runtime: every fallback, exact (coercions, metamethods, errors).
(defprim rt-arith try (Vm::arith arith value value value) 60)
(defprim rt-get-str try (Vm::index_str value str site cell value) 40)
(defprim rt-set-str try-act (Vm::set_field value str value site unit) 40)
(defprim rt-get try (Vm::index value value value) 40)
(defprim rt-set try-act (Vm::newindex value value value grow unit) 40)
; #v: a string's length, a Block's item count, __len (called as a metamethod), a table's array length;
; else the error. The kernel leaves are the runtime's own: block-len-raw, len-metamethod, the call-mm
; funnel, and raise (the one error builder, which sets the message into vm.err).
(defprim rt-len try (Vm::len vm value value) 30
  (fn (vm v)
    (if (is-tag v crate::value::TAG_STR)
        (ok (box-int (load32 (iadd (address v) (offset-of crate::heap::str::Str len)))))
        (if (is-tag v crate::value::TAG_BLOCK)
            (ok (box-int (prim block-len-raw vm v)))
            (let (h (prim metamethod-of vm v crate::vm::Name::Len))
              (if (ne h crate::value::NIL_BITS)
                  (try (prim call-mm vm h v v))
                  (if (is-tag v crate::value::TAG_TABLE)
                      (ok (box-int (table-arr-len (address v))))
                      (seq (prim raise vm crate::vm::error::RAISE_LEN v v) (err)))))))))
(defprim call-mm try (Vm::call_mm2 vm value value value value) 20)
(defprim raise act (Vm::raise vm usize value value unit) 4)
(defprim block-len-raw val (Vm::block_len_raw vm value usize) 6)
(defprim metamethod-of val (Vm::metamethod_of vm value usize value) 6)
(defprim order-raw val (Vm::order_raw vm order value value usize) 10)

; a == b: raw equality, else __eq of a table pair (the first operand's, else the second's): its result's truth.
(defprim rt-equal try (Vm::equal vm value value bool) 30
  (fn (vm a b)
    (if (prim raw-eq a b) (ok 1)
        (if (and (is-tag a crate::value::TAG_TABLE) (is-tag b crate::value::TAG_TABLE))
            (let (ha (prim metamethod-of vm a crate::vm::Name::Eq))
              (let (h (if (ne ha crate::value::NIL_BITS) ha (prim metamethod-of vm b crate::vm::Name::Eq)))
                (if (ne h crate::value::NIL_BITS) (ok (truth (try (prim call-mm vm h a b)))) (ok 0))))
            (ok 0)))))
; a < b or a <= b over two numbers or two strings (order-raw), else __lt or __le (the first operand's,
; else the second's), else the error.
(defprim rt-order try (Vm::order vm order value value bool) 40
  (fn (vm ord a b)
    (let (r (prim order-raw vm ord a b))
      (if (ne r 2)
          (ok (ne r 0))
          (let (ha (prim metamethod-of vm a (case ord (Order::Lt crate::vm::Name::Lt) (Order::Le crate::vm::Name::Le))))
            (let (h (if (ne ha crate::value::NIL_BITS) ha
                        (prim metamethod-of vm b (case ord (Order::Lt crate::vm::Name::Lt) (Order::Le crate::vm::Name::Le)))))
              (if (ne h crate::value::NIL_BITS) (ok (truth (try (prim call-mm vm h a b))))
                  (seq (prim raise vm crate::vm::error::RAISE_COMPARE a b) (err)))))))))
(defprim rt-concat try (Vm::concat_regs slot usize usize value) 80)
; ---- the collector's due point (heap/mod.rs): the arena's bytes past the threshold ----
(defword (vm-heap vm) (iadd vm (offset-of crate::vm::Vm heap)))
(defprim gc-due? test (Vm::gc_due vm bool) 3
  (fn (vm)
    (ugt (load (iadd (vm-heap vm) (iadd (offset-of crate::heap::Heap arena) (offset-of crate::heap::arena::Arena bytes))))
         (load (iadd (vm-heap vm) (offset-of crate::heap::Heap threshold))))))
(defprim collect sync (Vm::collect vm unit) 4)

; A conditional jump: to the cell's target when COND differs from the cell's flag c.
; A point where the collector may run: it runs when it is due.
(defblock (gc-point) (if (prim gc-due? vm) (prim collect vm)))
(defblock (branch cond) (prim goto (prim pick (prim differs cond (n c)) (j d) next)))
