; table.qc: table access. String keys go through the cell's inline-cache site (s d); integer keys
; through the array part; anything else, and every miss, through the runtime.

; R[a] = T.K, cached at the site.
(defop (get-str t key)
  (or (prim field-get (r a) t (s d))
      (rt (prim rt-get-str (r a) vm t (prim str-of key) (s d))))
  (GetGlobal (prim globals vm) (k b)) (GetField (r b) (k c)))

; T.K = V, cached at the site.
(defop (set-str t key v)
  (or (prim field-set vm t (s d) v)
      (rt (prim rt-set-str vm t (prim str-of key) v (s d))))
  (SetGlobal (prim globals vm) (k b) (r a)) (SetField (r a) (k b) (r c)))

; R[a+1] = R[b]; R[a] = R[b][K[c]]: the method lookup of a self call.
(defop (SelfOp)
  (seq (prim move (t 0) (r b))
       (prim move (r a 1) (t 0))
       (or (prim field-get (r a) (t 0) (s d))
           (rt (prim rt-get-str (r a) vm (r a 1) (prim str-of (k c)) (s d))))))

(defop (get-index key)
  (or (prim index-get (r a) (r b) key)
      (rt (prim rt-get (r a) vm (r b) key)))
  (GetIndex (r c)) (GetIndexI (i c)))

(defop (set-index key)
  (or (prim index-set vm (r a) key (r c))
      (rt (prim rt-set vm (r a) key (r c) Grow::Follow)))
  (SetIndex (r b)) (SetIndexI (i b)))

(defop (NewTable)
  (rt (prim new-table (r a) vm (n b) (n c))
      (prim gc vm)))

(defop (SetList) (rt (prim set-list vm base (n a) (n b) (n c))))

; #R[b]: a table without a metatable directly, else the runtime (strings, __len, errors).
(defop (Len)
  (or (prim len-raw (r a) (r b))
      (rt (prim rt-len (r a) vm (r b)))))
