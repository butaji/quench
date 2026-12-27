;; THE INTERPRETER of rows, one for Lua and QC alike. pc: the address of a row, at: the address of register 0, f: the function's record.
;; Each step ends in a jump to the next one. The steps stand in a table by op, each mixed with its own; mixed with known rows they are their compiler.
(use "core/rows.qc")
;; HEAT: how many entries and rounds make a function hot (0: nothing gets hot), and who makes code of a hot function and of a hot loop.
(room HEAT 24)
;; One more entry or round of f (its word 44 counts them): is it hot now?
(def (warmer f)
  (let (n (+ (load4 f 44) 1)) (do (store4 f 44 n) (and (= n (load8 HEAT 0)) (do (store4 f 44 0) 1)))))
(room FRAME-AT 8)                            ; where the code of a hot loop finds the registers
(def (reg-of at r) val (loadv (+ at (<< r 3)) 0))
(def (arg-of at r) val (if (= r NONE) (val 0) (reg-of at r)))
(def (interpret f at) val (next-step (fn-rows f) at f))
(def (next-step pc at f) val (val (call (+ STEPS (row-op pc)) pc at f)))
(def (goes-on pc at f (v val)) val (do (store8 (+ at (<< (row-d pc) 3)) 0 v) (next-step (+ pc ROW) at f)))
(def (jumps pc at f to) val (next-step (+ (fn-rows f) (<< to 3)) at f))
(def (row-step op pc at f) val
  (if (>= op FIRST-OWN) (goes-on pc at f (val (call op (reg-of at (row-a pc)) (reg-of at (row-b pc)))))
    (case op
        0 (goes-on pc at f (loadv (+ (fn-constants f) (<< (| (row-a pc) (<< (row-b pc) 16)) 3)) 0))
        2 (if (int (reg-of at (row-a pc))) (next-step (+ pc ROW) at f) (jumps pc at f (+ (row-place pc) 1)))
        1 (goes-on pc at f (reg-of at (row-a pc)))
        9 (calls pc at f (row-a pc))
        39 (goes-on pc at f (loadv (+ (int (reg-of at (row-a pc))) (row-b pc)) 0))
        4 (next-step (+ pc ROW) at f)
        5 (if (row-a pc) (hot-round pc at f) (next-step (+ pc ROW) at f))
        6 (let (l (row-at (fn-rows f) (row-place pc))) (do (if (warmer f) (call (load8 HEAT 16) f l)) (next-step l at f)))
        (3 7) (jumps pc at f (+ (row-place pc) 1))
        8 (reg-of at (row-a pc))
        10 (calls pc at f (int (reg-of at (row-a pc))))
        14 (goes-on pc at f (val (catch (int (reg-of at (row-a pc))) (reg-of at (row-b pc)))))
        15 (val (throw (reg-of at (row-a pc))))
        (let (d (int (reg-of at (row-d pc))) a (int (reg-of at (row-a pc))) p (+ a (row-b pc)))
          (case op
            16 (goes-on pc at f (load1 p 0))
            17 (goes-on pc at f (load2 p 0))
            18 (goes-on pc at f (load4 p 0))
            19 (goes-on pc at f (load8 p 0))
            20 (do (store1 p 0 d) (next-step (+ pc ROW) at f))
            21 (do (store2 p 0 d) (next-step (+ pc ROW) at f))
            22 (do (store4 p 0 d) (next-step (+ pc ROW) at f))
            23 (do (store8 p 0 d) (next-step (+ pc ROW) at f))
            (goes-on pc at f (calc op a (int (reg-of at (row-b pc))))))))))
;; one function for each op, up to the last function that may be one
(family STEPS row-step OPS)
;; the loop at pc has machine code
(def (hot-round pc at f) val (do (store8 FRAME-AT 0 at) (let (to (call (row-a pc))) (if to (jumps pc at f (- to 1)) (reg-of at 0)))))
;; the arguments stand behind the row, three each
(def (calls pc at f g) val
  (let (n (row-b pc) p (+ pc ROW) x (arg-of at (row-d p)) y (arg-of at (row-a p)) z (arg-of at (row-b p)))
    (if (<= n 3) (gives pc at f (+ p (if n ROW 0)) (val (call g x y z)))
      (let (p (+ p ROW) u (arg-of at (row-d p)) v (arg-of at (row-a p)) w (arg-of at (row-b p)))
        (if (<= n 6) (gives pc at f (+ p ROW) (val (call g x y z u v w)))
          (let (p (+ p ROW))
            (gives pc at f (+ p ROW) (val (call g x y z u v w (arg-of at (row-d p)) (arg-of at (row-a p)))))))))))
(def (gives pc at f next (v val)) val (do (store8 (+ at (<< (row-d pc) 3)) 0 v) (next-step next at f)))
