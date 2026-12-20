; data.qc: moves, constants, upvalues, closures and varargs.

(defop (load x) (prim move (r a) x)
  (Move (r b)) (LoadK (k b)) (LoadI (i b)))

; Consecutive pairs used by the compiler for two adjacent loads.
(defop (load-pair x y)
  (seq (prim move (r a) x) (prim move (r a 1) y))
  (Move2 (r b) (r c)) (MoveK (r b) (k c)) (MoveI (r b) (i c))
  (KMove (k b) (r c)) (IMove (i b) (r c)) (I2 (i b) (i c))
  (KI (k b) (i c)) (IK (i b) (k c)))

(defop (LoadNil) (prim nil-fill base (n a) (n b)))

(defop (LoadBool) (prim bool (r a) (n b)))

(defop (GetUpval) (prim upval-get (r a) base (n b)))

(defop (SetUpval) (prim upval-set base (n b) (r a)))

(defop (Closure)
  (rt (prim closure (r a) vm base (n b))
      (call gc-point)))

; Closure a b followed by SetGlobal a c d. Keep the allocation safepoint before publishing it.
(defop (ClosureGlobal)
  (rt (prim closure (r a) vm base (n b))
      (call gc-point)
      (or (prim field-set vm (prim globals vm) (s d) (r a))
          (prim rt-set-str vm (prim globals vm) (prim str-of (k c)) (r a) (s d)))))

(defop (VarArg)
  (or (prim vararg vm base (n a) (n c))
      (rt (prim vararg-rt vm base (n a) (n c)))))

(defop (Close) (prim close vm (p a)))
