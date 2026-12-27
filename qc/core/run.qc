;; The interpreter. A block runs up to its delimiter, yielding 0 for
;; fallthrough, -1 for return or the destination row plus one for a jump.
;; The frame belongs to this invocation. Slot zero carries the return.
(use "core/rows.qc")
(def (reg-slot at r) (+ at (<< r 3)))
(def (reg-of at r) val (loadv (reg-slot at r) 0))
(def (arg-of at r) val (if (= r NONE) (val 0) (reg-of at r)))
(def (interpret f at) val
  (let (pc (fn-rows f))
    (run-part pc (+ pc (* ROW (fn-count f))) f at)
    (reg-of at 0)))
(def (run-part pc stop f at)
  (if (>= pc stop) 0
    (let (op (row-op pc) next (+ pc ROW))
      (if (>= op FIRST-OWN)
        (do (store8 (reg-slot at (row-d pc)) 0 (val (call op (reg-of at (row-a pc)) (reg-of at (row-b pc)))))
            (run-part next stop f at))
        (< op 2)
        (do (store8 (reg-slot at (row-d pc)) 0
              (if op (reg-of at (row-a pc)) (loadv (+ (fn-constants f) (<< (load4 pc 4) 3)) 0)))
            (run-part next stop f at))
        (case op
          (9 10) (let (a (row-a pc) g (if (= op 9) a (int (reg-of at a))))
                   (store8 (reg-slot at (row-d pc)) 0 (invoke pc at g))
                   (run-part (+ next (* ROW (/ (+ (row-b pc) 2) 3))) stop f at))
          8 (do (store8 at 0 (reg-of at (row-a pc))) -1)
          (6 7) (+ (row-place pc) 1)
          2 (let (e (row-at (fn-rows f) (row-place pc)) other (= (row-op e) 3)
                  end (if other (row-at (fn-rows f) (row-place e)) e)
                  exit (if (int (reg-of at (row-a pc))) (run-part next e f at)
                         other (run-part (+ e ROW) end f at) 0))
              (if exit exit (run-part (+ end ROW) stop f at)))
          5 (let (end (row-at (fn-rows f) (row-place pc)) again (+ 1 (>> (- pc (fn-rows f)) 3)) leave (+ 1 (row-place pc))
                  exit (rec repeat-block () (let (x (run-part next end f at)) (if (= x again) (repeat-block) (= x leave) 0 x))))
              (if exit exit (run-part (+ end ROW) stop f at)))
          (do (perform pc at) (run-part next stop f at)))))))
(def (perform pc at)
  (let (op (row-op pc) d (row-d pc) a (row-a pc) b (row-b pc) dst (reg-slot at d))
    (if (u< (- op 20) 4)
      (let (p (+ (int (reg-of at a)) b) x (int (reg-of at d)))
        (case op 20 (store1 p 0 x) 21 (store2 p 0 x) 22 (store4 p 0 x) (store8 p 0 x)))
      (store8 dst 0
        (case op
          14 (val (catch (int (reg-of at a)) (reg-of at b)))
          15 (val (throw (reg-of at a)))
          (let (x (int (reg-of at a)) p (+ x b))
            (case op
              39 (loadv p 0)
              16 (val (load1 p 0)) 17 (val (load2 p 0))
              18 (val (load4 p 0)) 19 (val (load8 p 0))
              (val (calc op x (int (reg-of at b)))))))))))
(def (invoke pc at g) val
  (let (n (row-b pc) p (+ pc ROW) x (arg-of at (row-d p)) y (arg-of at (row-a p)) z (arg-of at (row-b p)))
    (if (<= n 3) (val (call g x y z))
      (let (p (+ p ROW) u (arg-of at (row-d p)) v (arg-of at (row-a p)) w (arg-of at (row-b p)))
        (if (<= n 6) (val (call g x y z u v w))
          (let (p (+ p ROW))
            (val (call g x y z u v w (arg-of at (row-d p)) (arg-of at (row-a p))))))))))
;; Entry for the register calling convention. The first argument is the
;; program, followed by the seven values of a call.
(def (execute f (w val) (x val) (y val) (z val) (a val) (b val) (c val)) val
  (let (n (fn-registers f) at (frame (if (< n 7) 7 n)))
    (store8 at 0 w) (store8 at 8 x) (store8 at 16 y) (store8 at 24 z)
    (store8 at 32 a) (store8 at 40 b) (store8 at 48 c)
    (interpret f at)))

;; Run a unary function before it has machine code.
(def (apply-one n arg)
  (int (execute (fn n) (val arg) (val 0) (val 0) (val 0) (val 0) (val 0) (val 0))))
