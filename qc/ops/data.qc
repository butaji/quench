; data.qc: moves, constants, upvalues, closures and varargs.

(defop (load x) (prim move (r a) x)
  (Move (r b)) (LoadK (k b)) (LoadI (i b)))

(defop (LoadNil) (prim nil-fill base (n a) (n b)))

(defop (LoadBool) (prim bool (r a) (n b)))

(defop (GetUpval) (prim upval-get (r a) base (n b)))

(defop (SetUpval) (prim upval-set base (n b) (r a)))

(defop (Closure)
  (rt (prim closure (r a) vm base (n b))
      (call gc-point)))

(defop (VarArg)
  (or (prim vararg vm base (n a) (n c))
      (rt (prim vararg-rt vm base (n a) (n c)))))

(defop (Close) (prim close vm (p a)))
