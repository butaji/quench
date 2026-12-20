; table.qc: table access. String keys go through the cell's inline-cache site (s d); integer keys
; through the array part; anything else, and every miss, through the runtime.

; R[a] = T.K, cached at the site: own fields through the generic handler (HIT field-get); an
; inherited answer through the cell's Proto variant (HIT proto-get), which the fill specializes the
; cell to and the answer's dependencies revert (vm/depend.rs). A miss of way 0 tries way 1 (ALT)
; in place, so a site of two shapes never leaves the handler; a miss of both is the runtime's.
(defop (get-str hit alt t key)
  (or (prim hit (r a) t (s d))
      (or (prim alt (r a) t (s d))
          (rt (prim rt-get-str (r a) vm t (prim str-of key) (s d) cell))))
  (GetGlobal field-get field-get-alt (prim globals vm) (k b)) (GetField field-get field-get-alt (r b) (k c))
  (GetField:Proto proto-get proto-get-alt (r b) (k c))
  (GetField:ProtoUnset slot-or-proto-get slot-or-proto-get-alt (r b) (k c)))

; T.K = V, cached at the site.
(defop (set-str t key v)
  (or (prim field-set vm t (s d) v)
      (rt (prim rt-set-str vm t (prim str-of key) v (s d))))
  (SetGlobal (prim globals vm) (k b) (r a)) (SetField (r a) (k b) (r c)))

; R[a+1] = R[b]; R[a] = R[b][K[c]]: the method lookup of a self call, cached as get-str.
(defop (self-op hit alt)
  (seq (prim move (t 0) (r b))
       (prim move (r a 1) (t 0))
       (or (prim hit (r a) (t 0) (s d))
           (or (prim alt (r a) (t 0) (s d))
               (rt (prim rt-get-str (r a) vm (r a 1) (prim str-of (k c)) (s d) cell)))))
  (SelfOp field-get field-get-alt) (SelfOp:Proto proto-get proto-get-alt)
  (SelfOp:ProtoUnset slot-or-proto-get slot-or-proto-get-alt))

(defblock (get-index dst table key)
  (or (prim index-get dst vm table key)
      (rt (prim rt-get dst vm table key))))

(defop (get-index key)
  (call get-index (r a) (r b) key)
  (GetIndex (r c)) (GetIndexI (i c)))

; The global's value as an intermediate register: an error returns through the current handler,
; while a successful lookup falls through to the fused instruction's next operation.
(defblock (global-value dst key site)
  (or (prim field-get dst (prim globals vm) site)
      (or (prim field-get-alt dst (prim globals vm) site)
          (prim rt-get-str dst vm (prim globals vm) (prim str-of key) site cell))))

; A global into R[a], followed by the fused operation's second result or argument in R[a+1].
(defblock (global-move key site src)
  (seq (call global-value (r a) key site)
       (prim move (r a 1) src)))

; R[a] = kernel row b: the native of qc/kernel.qc's row, by index (no name is looked up).
(defop (GetKernel) (prim kernel (r a) vm (n b)))

; GetKernel followed by its argument move, and the unary call of that (as GlobalMove and GlobalCall1).
(defop (KernelMove)
  (seq (prim kernel (r a) vm (n b))
       (prim move (r a 1) (r c))))

(defop (KernelCall1)
  (seq (seq (prim kernel (r a) vm (n b))
            (prim move (r a 1) (r c)))
       (call call-operation 1 1)))

(defop (KernelTail1)
  (seq (seq (prim kernel (r a) vm (n b))
            (prim move (r a 1) (r c)))
       (call tail-operation 1)))

(defop (GlobalMove)
  (call global-move (k b) (s d) (r c)))

(defop (GlobalI)
  (call global-move (k b) (s d) (i c)))

(defop (GlobalUp)
  (seq (call global-value (r a) (k b) (s d))
       (prim upval-get (r a 1) base (n c))))

(defop (GlobalIndexI)
  (seq (call global-value (r a) (k b) (s d))
       (call get-index (r a 1) (r c) (i d))))

(defop (GlobalIndex)
  (seq (call global-value (r a) (k b) (s d))
       (call get-index (r a 1) (r c) (r d))))

(defop (set-index key)
  (or (prim index-set (r a) key (r c))
      (rt (prim rt-set vm (r a) key (r c) Grow::Follow)))
  (SetIndex (r b)) (SetIndexI (i b)))

(defop (NewTable)
  (seq (prim new-table (r a) vm (n b) (n c))
       (call gc-point)))

(defop (JsAlloc)
  (seq (prim js-alloc (r a) vm (r b) (k c))
       (call gc-point)))

(defop (SetList) (rt (prim set-list vm base (n a) (n b) (n c))))

; #R[b]: a table without a metatable directly, else the runtime (strings, __len, errors).
(defop (Len)
  (or (prim len-raw (r a) vm (r b))
      (rt (prim rt-len (r a) vm (r b)))))
