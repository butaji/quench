; cmp.qc: conditional and plain jumps. A conditional jump goes to the cell's target when its
; condition differs from the flag c (the branch Block, prims.qc).

; Ordered: x < y or x <= y on numbers, else the runtime (strings, __lt, __le, errors).
(defop (ordered ord x y)
  (if (prim order (t 0) ord x y)
      (call branch (t 0))
      (rt (prim rt-order (t 0) vm ord x y)
          (call branch (t 0))))
  (Jlt Order::Lt (r a) (r b)) (Jle Order::Le (r a) (r b))
  (JltI Order::Lt (r a) (i b)) (JleI Order::Le (r a) (i b))
  (JgtI Order::Lt (i b) (r a)) (JgeI Order::Le (i b) (r a)))

; R[a] == R[b], else the runtime (__eq).
(defop (Jeq)
  (if (prim eq (t 0) (r a) (r b))
      (call branch (t 0))
      (rt (prim rt-equal (t 0) vm (r a) (r b))
          (call branch (t 0)))))

; R[a] == a constant: a constant has no metamethod, so raw equality decides.
(defop (eq-const y)
  (seq (or (prim eq (t 0) (r a) y)
           (rt (prim raw-eq (t 0) (r a) y)
               (call branch (t 0))))
       (call branch (t 0)))
  (JeqK (k b)) (JeqI (i b)))

; A constant that equals only itself (nil, a boolean, an interned string; a load-time fact of the
; cell) is compared by identity.
(defop (JeqK:Identity) (call branch (prim same? (r a) (k b))))

(defop (Test) (call branch (prim truthy (r a))))
(defop (JsTest) (call branch (prim js-truthy (r a) (k b))))
(defop (JsNewRet) (prim js-new-ret (r a) (r a) (r b)))
(defop (JsToI32)
  (if (prim int? (r b))
      (prim js-i32-int (r a) (r b))
      (prim js-to-i32 (r a) (r b))))

; if truthy(R[b]) differs from c, jump; else R[a] = R[b].
(defop (TestSet)
  (if (prim differs (prim truthy (r b)) (n c))
      (prim goto (j d))
      (prim move (r a) (r b))))

(defop (Jmp) (prim goto (j d)))

(defop (Not) (prim not (r a) (r b)))

; R[a] = the kind name of R[b], as its interned string value.
(defop (Kind) (prim kind-of (r a) vm (r b)))
