; prims.qc: the primitive blocks every instruction Block is composed of, one row each:
;   (defprim NAME KIND RUST-FUNCTION COST)
; RUST-FUNCTION is a function of src/vm/prim (or a Vm runtime method) as the ops module names it;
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

; Values.
(defprim move val prim::id 2)
(defprim bool val prim::boolean 2)
(defprim truthy val Value::truthy 3)
(defprim not val prim::not 8)
(defprim arith opt prim::arith 13)
(defprim arith-float opt prim::arith_float 8)
(defprim eq opt prim::eq 12)
(defprim raw-eq val raw_eq 12)
(defprim same? test prim::same 1)
(defprim order opt prim::order 11)
(defprim non-nil opt prim::non_nil 2)
(defprim some refine prim::some 1)

; Control.
(defprim differs test prim::differs 2)
(defprim pick val prim::pick 3)
(defprim goto end dispatch 3)
(defprim enter end dispatch 3)
(defprim done end Status::Done 1)

; Tables.
(defprim globals val Vm::globals_value 1)
(defprim str-of val prim::str_of 0)
(defprim field-get opt prim::field_get 18)
(defprim proto-get opt prim::proto_get 8)
(defprim slot-or-proto-get opt prim::slot_or_proto_get 11)
(defprim field-set test prim::field_set 26)
(defprim index-get opt prim::index_get 24)
(defprim index-set test prim::index_set 23)
(defprim len-raw opt prim::len_raw 6)
(defprim new-table val Vm::new_table 40)
(defprim set-list act Vm::set_list 12)

; Frame data: upvalues, closures, varargs.
(defprim nil-fill act prim::nil_fill 9)
(defprim upval-get val prim::upval_get 5)
(defprim upval-set act prim::upval_set 5)
(defprim closure val Vm::make_closure 60)
(defprim vararg try-act Vm::vararg 20)
(defprim close act Vm::close_upvals 12)

; Calls and returns.
(defprim lua-callee opt prim::lua_callee 4)
(defprim arg-count val Vm::arg_count 5)
(defprim want val prim::want 1)
(defprim push-fixed opt Vm::call_fixed 45)
(defprim push-lua frame Vm::call_lua 60)
(defprim func-of val prim::func_of 1)
(defprim invoke frame Vm::invoke 30)
(defprim tail-lua opt Vm::tail_lua 50)
(defprim tail frame Vm::tail 40)
(defprim tfor-call frame Vm::tfor_call 30)
(defprim ret-count val Vm::ret_count 2)
(defprim ret-frame opt Vm::ret_frame 12)

; Loops.
(defprim int? test Value::is_int 2)
(defprim nonzero? test prim::nonzero 2)
(defprim for-int act prim::for_int 10)
(defprim for-step val Vm::for_step 20)
(defprim for-prep try Vm::for_prep 40)

; The runtime: every fallback, exact (coercions, metamethods, errors).
(defprim rt-arith try Vm::arith 60)
(defprim rt-equal try Vm::equal 30)
(defprim rt-order try Vm::order 40)
(defprim rt-get-str try Vm::index_str 40)
(defprim rt-set-str try-act Vm::set_field 40)
(defprim rt-get try Vm::index 40)
(defprim rt-set try-act Vm::newindex 40)
(defprim rt-len try Vm::len 30)
(defprim rt-concat try Vm::concat_regs 80)
(defprim gc sync Vm::gc_point 4)

; A conditional jump: to the cell's target when COND differs from the cell's flag c.
(defblock (branch cond) (prim goto (prim pick (prim differs cond (n c)) (j d) next)))
