; loops.qc: numeric and generic for. R[a] is the internal index, R[a+1] the remaining count,
; R[a+2] the step, R[a+3] the control variable (vm/prim/loops.rs).

; Prepares the loop; skips it (to the target) when it runs zero times.
(defop (ForPrep)
  (if (prim for-fast? base (n a))
      (prim for-int-prep base (n a))
      (if (prim for-prep (t 0) base (n a))
          (prim goto (prim pick (t 0) next (j d)))
          (rt (prim for-prep-rt (t 0) vm base (n a))
              (prim goto (prim pick (t 0) next (j d)))))))

; Steps the loop: back to the target while it continues. An unboxed integer step (the kind
; ForPrep chose) counts down in registers; a float or boxed one steps in the runtime.
(defop (ForLoop)
  (if (prim int? (r a 2))
      (if (prim nonzero? (r a 1))
          (seq (prim for-int base (n a))
               (prim goto (j d))))
      (if (prim for-step (t 0) base (n a))
          (prim goto (prim pick (t 0) (j d) next))
          (rt (prim goto (prim pick-word (prim for-step-rt vm base (n a)) (j d) next))))))

(defop (TForPrep) (prim goto (j d)))

; if R[a+4] ~= nil then R[a+2] = R[a+4] and jump back.
(defop (TForLoop)
  (if (prim non-nil (t 0) (r a 4))
      (seq (prim move (r a 2) (t 0))
           (prim goto (j d)))))
