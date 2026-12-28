;; THE INTERPRETER, the one definition of what rows do. Mix binds it to a program, row by row: then a block runs up to its delimiter, yielding 0 for
;; fallthrough, -1 for return or the destination row plus one for a jump, and slot zero carries the return.
;; LIVE: 1 when running the program. Then qx has bound it to the rows of one step (`run-step`), each step goes on to the one that the next row names,
;; and what a function returns is what its last step gives.
(use "core/rows.qc")
(def (reg-slot at r) (+ at (<< r 3)))
(def (reg-of at r) val (loadv (reg-slot at r) 0))
(def (arg-of at r) val (if (= r NONE) (val 0) (reg-of at r)))
;; What the row at pc of a program gives or stores, from the object at BASE. A language that knows more of it than its value may say so to mix.
(told (told pc (v val) (base val)) val v)
;; a question of the language itself, which its facts answer; without them nobody knows
(told (facts-say what (v val) (base val)) -1)
(def (interpret f at) val
  (run-part (fn-rows f) at f)
  (reg-of at 0))
(def (put-result op pc at (x val) (y val) (z val)) val
  (let (v (told pc (val (call op x y z)) (val 0)))
    (store8 (reg-slot at (row-d pc)) 0 v) v))
;; One way of the `if` at pc, and what comes behind both, unless that way jumped. If another `if` comes right behind, each way answers it by itself:
;; what it knows may tell.
(def YES -2)
(def NO -3)
(def (end-of pc f)
  (let (e (row-at (fn-rows f) (row-place pc))) (if (= (row-op e) 3) (row-at (fn-rows f) (row-place e)) e)))
(def (way pc f at yes)
  (let (e (row-at (fn-rows f) (row-place pc))
        exit (if yes (run-part (+ pc ROW) at f)
               (= (row-op e) 3) (run-part (+ e ROW) at f)
               0))
    (if exit exit (following pc f at))))
(def (following pc f at)
  (let (end (end-of pc f) next (+ end ROW))
    (ended-from end at 0 (row-a end))
    (if (!= (row-op next) 2) 0 (int (reg-of at (row-a next))) YES NO)))
(def (answered-if pc f at yes) (past pc f at (way pc f at yes)))
;; Values that are read no more go, so that what comes behind doesn't depend on which way was taken. Only mix gains by that. The rows say which.
(def (ended-from end at i n) (ended-at (+ end (row-place end) (* 8 i)) at n))
(def (ended-at p at n) (if n (do (ended-at (+ p 8) at (- n 1)) (store8 (reg-slot at (load8 p 0)) 0 (val 0)))))
(def (past pc f at exit)
  (if (not exit) (run-part (+ (end-of pc f) ROW) at f)
    (< exit -1) (answered-if (+ (end-of pc f) ROW) f at (= exit YES))
    exit))
;; STEPS. A step is this interpreter for rows whose operations are known: OPS holds an item of 16 bits for each, the first one lowest: the operation + 1,
;; and which operand reads the previous result. Nobody else reads that then, and it is not stored, unless the item KEEP stands in between. A `call` is followed by an item with its function, and one with how many arguments it has.
(def FED-D (<< 1 14))
(def FED-A (<< 2 14))
(def FED-B (<< 3 14))
;; The high two bits select the halfword D, A or B in the row. Zero means no forwarding.
(def (fed ops) (& ops FED-B))
(def (source-of pc which) (load2 (+ pc (>> which 13)) 0))
(def (operand ops pc at which (last val)) val
  (if (= (fed ops) which) last (reg-of at (source-of pc which))))
(def KEEP 64)
(def (handed ops) (!= (fed ops) 0))
(def TAIL (+ 9 FED-A))     ; what the row in front made is given back at once: a last call takes no room
(def (item-op ops) (- (& ops (- FED-D 1)) 1))
(def (run-step ops pc at f (last val)) (run-row pc ops (item-op ops) at f 1 last))
(def (run-part pc at f) (run-row pc 0 (row-op pc) at f 0 (val 0)))
(def (go-on-with ops pc at f live (last val))
  (if (not live) (run-part pc at f)
    ops (run-step (if (= (& ops 0xffff) KEEP) (>> ops 16) ops) pc at f last)
    (int (call (row-op pc) pc at f))))
(def GONE-ON 1)            ; no value: a last call is left in LATER
;; The next row's place is only worked out where it is needed, so that one register can hold both.
(def (behind-call pc n) (+ pc ROW (* ROW (/ (+ n 2) 3))))
(def (run-row pc ops op at f live (last val))
  (let (then (>> ops 16))
    (if (>= op FIRST-OWN)
        (let (y (operand ops pc at FED-B last) x (operand ops pc at FED-A last) z (operand ops pc at FED-D last))
          (if live
              (if (= then TAIL) (do (store8 LATER 0 (rarely op)) (store8 LATER 8 x) (store8 LATER 16 y) (store8 LATER 24 z) GONE-ON)
                (let (v (if live (val (call op x y z)) (told pc (val (call op x y z)) (val 0)))) (do (if (not (handed then)) (store8 (reg-slot at (row-d pc)) 0 v)) (go-on-with then (+ pc ROW) at f live v))))
            ;; Only rows from if through return can take the result as a test or end the call.
            (feeds pc (+ pc ROW) 2) (let (next (+ pc ROW)) (past next f at (if (int (put-result op pc at x y z)) (way next f at 1) (way next f at 0))))
            (do (put-result op pc at x y z) (run-part (+ pc ROW) at f))))
      (= op 0) (let (v (loadv (row-at (if live f (fn-constants f)) (pool-place pc)) 0)) (do (if (not (handed then)) (store8 (reg-slot at (row-d pc)) 0 v)) (go-on-with then (+ pc ROW) at f live v)))
      (and live (= op 55)) ; what takes the place of a constant instead of the constant
        (go-on-with then (+ pc ROW) at f live (val (row-at f (pool-place pc))))
      (= op 1) (let (v (reg-of at (row-a pc))) (do (if (not (handed then)) (store8 (reg-slot at (row-d pc)) 0 v)) (go-on-with then (+ pc ROW) at f live v)))
      (= op 9) (let (g (if live (& then 0xffff) (row-a pc)) n (if live (& (>> then 16) 0xffff) (row-b pc)) then (>> then 32))
                 (if (and live (= then TAIL)) (do (store8 LATER 0 (rarely g)) (invoke-later (+ pc ROW) at n 0) GONE-ON)
                   (let (v (if live (invoke pc at g n) (told pc (invoke pc at g n) (val 0))))
                     (do (if (not (handed then)) (store8 (reg-slot at (row-d pc)) 0 v)) (go-on-with then (behind-call pc n) at f live v)))))
      (= op 8) (let (v (operand ops pc at FED-A last)) (if live (int v) (do (store8 at 0 v) -1)))
      (and live (< op 8))
        (do (if (= op 6) (counted))
            (if (and (= op 2) (int (if (handed ops) last (reg-of at (row-d pc))))) (go-on-with then (+ pc ROW) at f live (val 0))
              (go-on-with 0 (row-at f (pool-place pc)) at f live (val 0))))
      (case op
        2 (past pc f at (if (int (reg-of at (row-a pc))) (way pc f at 1) (way pc f at 0)))
        10 (do (store8 (reg-slot at (row-d pc)) 0 (told pc (invoke pc at (int (reg-of at (row-a pc))) (row-b pc)) (val 0)))
               (run-part (behind-call pc (row-b pc)) at f))
        (3 4) 0
        (6 7) (+ (row-place pc) 1)
        5 (let (end (row-at (fn-rows f) (row-place pc)) again (+ 1 (>> (- pc (fn-rows f)) 3)) leave (+ 1 (row-place pc))
                exit (rec repeat-block ()
                       (ended-from end at (row-a end) (row-a pc))
                       (let (x (run-part (+ pc ROW) at f)) (if (= x again) (repeat-block) (= x leave) 0 x))))
            (if exit exit (do (ended-from end at 0 (row-a end)) (run-part (+ end ROW) at f))))
        (let (v (perform op pc at ops last))
          (go-on-with then (+ pc ROW) at f live v))))))
(def (perform op pc at ops (last val)) val
  (if (stores op)
    (let (p (+ (int (operand ops pc at FED-A last)) (row-b pc)) x (int (told pc (reg-of at (row-d pc)) (reg-of at (row-a pc)))))
      (do (case op 20 (store1 p 0 x) 21 (store2 p 0 x) 22 (store4 p 0 x) (store8 p 0 x)) (val 0)))
    (handed (>> ops 16)) (made-by op pc at ops last)
    (do (store8 (reg-slot at (row-d pc)) 0 (made-by op pc at ops last)) (val 0))))
(def (made-by op pc at ops (last val)) val
  (let (b (row-b pc) x (int (operand ops pc at FED-A last)) p (+ x b))
    (case op
      14 (val (catch x (reg-of at b)))
      15 (val (throw (val x)))
      39 (told pc (loadv p 0) (reg-of at (row-a pc)))
      16 (val (load1 p 0)) 17 (val (load2 p 0))
      18 (val (load4 p 0)) 19 (val (load8 p 0))
      (val (calc op x (int (reg-of at b)))))))
(def (invoke pc at g n) val
  (let (p (+ pc ROW) x (arg-of at (row-d p)) y (arg-of at (row-a p)) z (arg-of at (row-b p)))
    (if (<= n 3) (val (call g x y z))
      (let (p (+ p ROW) u (arg-of at (row-d p)) v (arg-of at (row-a p)) w (arg-of at (row-b p)))
        (if (<= n 6) (val (call g x y z u v w))
          (let (p (+ p ROW))
            (val (call g x y z u v w (arg-of at (row-d p)) (arg-of at (row-a p))))))))))
;; Entry for the register calling convention. The first argument is the
;; program, followed by the seven values of a call.
(def (execute f (w val) (x val) (y val) (z val) (a val) (b val) (c val)) val
  (let (at (frame (frame-size f)))
    (store8 at 0 w)
    (entered f at x y z a b c)
    (interpret f at)))
(def (frame-size f) (let (n (fn-registers f)) (if (< n 7) 7 n)))
(def (entered f at (x val) (y val) (z val) (a val) (b val) (c val))
  (given f at 8 x) (given f at 16 y) (given f at 24 z)
  (given f at 32 a) (given f at 40 b) (given f at 48 c))
(def (given f at i (x val)) (store8 (+ at i) 0 (told (+ f i) x (val 0))))
;; A call that is left for later: the function and its values. Nothing is allocated before it is made.
(room LATER 72)
;; FUEL: while a program is built, how many more rounds and calls may be done for it; at 1 it has asked for too much, or for what only the run has.
(room FUEL 8)
(def (counted) (let (n (load8 FUEL 0)) (if n (if (= n 1) (throw 0) (store8 FUEL 0 (- n 1))))))
(def (only-at-run) (if (load8 FUEL 0) (do (store8 FUEL 0 1) (throw 0))))
(def (feeds pc behind op) (and (= (row-op behind) op) (= (row-a behind) (row-d pc))))
;; Is nothing left to do from row R on but to give back what register D holds?
(def (gives-back d r f)
  (if (u< (- (row-op r) 3) 2) (gives-back d (+ (if (= (row-op r) 3) (row-at (fn-rows f) (row-place r)) r) ROW) f)
    (and (= (row-op r) 8) (= (row-a r) d))))
(def (invoke-later p at n k)
  (if (< k n)
    (let (q (+ p (* ROW (/ k 3))))
      (store8 (+ LATER 8 (* 8 k)) 0 (arg-of at (case (% k 3) 0 (row-d q) 1 (row-a q) (row-b q))))
      (invoke-later p at n (+ k 1)))))
;; The steps of a function stand where the word in front of its rows says.
(def (steps-of f) (load8 (- (fn-rows f) 8) 0))
(def (execute-live (w val) (x val) (y val) (z val) (a val) (b val) (c val) f) val
  (let (at (frame (frame-size f)))
    (counted)
    (store8 at 0 w) (store8 at 8 x) (store8 at 16 y)
    (if (> (fn-params f) 3) (do (store8 at 24 z) (store8 at 32 a) (store8 at 40 b) (store8 at 48 c)))
    (let (v (call (row-op (steps-of f)) (steps-of f) at f))
      (if (!= v GONE-ON) (val v)
        (val (call (load8 LATER 0) (loadv LATER 8) (loadv LATER 16) (loadv LATER 24) (loadv LATER 32) (loadv LATER 40) (loadv LATER 48) (loadv LATER 56) (loadv LATER 64)))))))

;; Run a unary function before it has machine code.
(def (apply-one n arg)
  (int (execute (fn n) (val arg) (val 0) (val 0) (val 0) (val 0) (val 0) (val 0))))
