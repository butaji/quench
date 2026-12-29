;; THE INTERPRETER, the one definition of what rows do. Mix binds it to a program, row by row: then a block runs up to its delimiter, yielding 0 for
;; fallthrough, -1 for return or the destination row plus one for a jump, and slot zero carries the return.
;; LIVE: 1 when running the program. Then qx has bound it to the rows of one step (`run-step`), each step goes on to the one that the next row names,
;; and what a function returns is what its last step gives.
(use "core/rows.qc")
(def (reg-slot at r) (+ at (<< r 3)))
(def (reg-of at r) val (loadv (reg-slot at r) 0))
(def (arg-of at r) val (if (= r NONE) (val 0) (reg-of at r)))
;; the same for argument K of N
(def (nth-arg at r k n) val (if (< k n) (reg-of at r) (val 0)))
;; What the row at pc of a program gives or stores, from the object at BASE. A language that knows more of it than its value may say so to mix.
(told (told pc (v val) (base val)) val v)
;; a question of the language itself, which its facts answer; without them nobody knows
(told (facts-say what (v val) (base val)) -1)
(told (deopt-info what pc f) 0)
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
  (row-at (fn-rows f) (branch-end (fn-rows f) (/ (- pc (fn-rows f)) ROW))))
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
;; Both ways of an `if`, up to where they meet. If they have answered the `if` behind it, the ways of that one are gone too, so that all meet again
;; behind the last: what comes there is run, and mixed, once. Then the exit says where that is.
(def (met pc f at exit)
  (if (< exit -1)
      (let (next (+ (end-of pc f) ROW) then (ways next f at (= exit YES)))
        (if then then (- -4 (/ (- (end-of next f) (fn-rows f)) ROW))))
    exit))
(def (ways pc f at yes) (met pc f at (if yes (way pc f at 1) (way pc f at 0))))
(def (ways-of pc f at op (x val) (y val) (z val))
  (let (next (+ pc ROW)) (met next f at (if (int (put-result op pc at x y z)) (way next f at 1) (way next f at 0)))))
;; Values that are read no more go, so that what comes behind doesn't depend on which way was taken. Only mix gains by that. The rows say which.
(def (ended-from end at i n) (ended-at (+ end (row-place end) (* 8 i)) at n))
(def (ended-at p at n) (if n (do (ended-at (+ p 8) at (- n 1)) (store8 (reg-slot at (load8 p 0)) 0 (val 0)))))
(def (past pc f at exit)
  (if (not exit) (run-part (+ (end-of pc f) ROW) at f)
    (< exit -1) (run-part (row-at (fn-rows f) (- -3 exit)) at f)
    exit))
;; STEPS. An item names an operation and the operand taking the previous result.
;; Six fit in a word. The low eight bits hold the operation plus one, the high two select D, A or B.
;; A call is followed by its function and argument count. Pack functions directly behind core operations.
(def ITEM-BITS 10)
(def STEP-GAP (- FIRST-OWN 64))
(def FED-D (<< 1 (- ITEM-BITS 2)))
(def FED-A (* 2 FED-D))
(def FED-B (* 3 FED-D))
(def (item ops) (& ops (- (<< 1 ITEM-BITS) 1)))
(def (more-items ops) (>> ops ITEM-BITS))
(def (fed ops) (& ops FED-B))
(def (source-of pc which) (load2 (+ pc (>> which (- ITEM-BITS 3))) 0))
(def (operand ops pc at which (last val)) val
  (if (= (fed ops) which) last (reg-of at (source-of pc which))))
(def KEEP 64)
(def (handed ops) (!= (fed ops) 0))
(def TAIL FED-A)          ; no operation bits: defer a last call, distinct from feeding a return
(def (item-op ops) (let (i (- (& ops (- FED-D 1)) 1)) (if (< i 64) i (+ i STEP-GAP))))
;; A constant feeds B. Its flag passes the preceding value through to A or D.
;; With D, the consumer shares A with the row before the producer and its result is dead.
(def (paired-source pc) (- pc (* 3 ROW)))
(def ACROSS-D (+ FED-D 1 O-SITE))
(def ACROSS (+ FED-A 1 O-CONST))
(def (across? ops) (or (= (item ops) ACROSS) (= (item ops) ACROSS-D)))
(def (run-step ops pc at f (last val)) (run-row pc ops (item-op ops) at f 1 last))
(def (run-part pc at f) (run-row pc 0 (row-op pc) at f 0 (val 0)))
(def (go-on-with ops pc at f live (last val))
  (if (not live) (run-part pc at f)
    ops (run-step (if (= (item ops) KEEP) (more-items ops) ops) pc at f last)
    (int (call (row-op pc) pc at f))))
(def GONE-ON 1)            ; no value: a last call is left in LATER
;; The next row's place is only worked out where it is needed, so that one register can hold both.
(def (behind-call pc n) (+ pc ROW (* ROW (arg-rows n))))
(def (step-on then next pc at f live (v val))
  (do (if (not (handed then)) (store8 (reg-slot at (row-d pc)) 0 v)) (go-on-with then next at f live v)))
(def (run-row pc ops op at f live (last val))
  (let (pair (across? ops) third (= (item ops) ACROSS-D) inputs (fed ops)
        pc (if pair (+ pc ROW) pc) ops (if pair (more-items ops) ops)
        op (if pair (item-op ops) op) then (more-items ops))
    (if (>= op FIRST-OWN)
        (let (y (if pair (let (p (row-at f (pool-place (- pc ROW)))) (if third (val p) (loadv p 0))) (operand ops pc at FED-B last))
              x (operand inputs (if third (paired-source pc) pc) at FED-A last) z (operand inputs pc at FED-D last))
          (if live
              (if (= then TAIL) (do (store8 LATER 0 (rarely op)) (store8 LATER 8 x) (store8 LATER 16 y) (store8 LATER 24 z) GONE-ON)
                ;; With three inputs D is also the third argument, unless forwarded. KEEP requires a write.
                (let (v (val (call op x y z)))
                  (if (or (handed then) (and (!= (item then) KEEP) (or third (and (!= inputs FED-D) (= (fn-params (+ (functions) (* op FN))) 3) (= v z)))))
                    (go-on-with then (+ pc ROW) at f live v)
                    (step-on then (+ pc ROW) pc at f live v))))
            ;; Only rows from if through return can take the result as a test or end the call.
            (let (step (deopt-info F-DEOPT pc f))
              (if (> step 0)
                (let (v (val (call op x y z)))
                  (if v
                    (do (store8 (reg-slot at (row-d pc)) 0 (told pc v (val 0)))
                        (if (feeds pc (+ pc ROW) 2)
                          (let (next (+ pc ROW)) (past next f at (ways next f at (int v))))
                          (run-part (+ pc ROW) at f)))
                    (do (spill-slots (deopt-info F-LIVE-AT pc f) at)
                        (store8 at 0 (deopt-run step (int y)))
                        -1)))
                (feeds pc (+ pc ROW) 2) (past (+ pc ROW) f at (ways-of pc f at op x y z))
                (do (put-result op pc at x y z) (run-part (+ pc ROW) at f))))))
      (or (= op 0) (= op 55))
        (let (p (row-at (if live f (fn-constants f)) (pool-place pc)))
          (step-on then (+ pc ROW) pc at f live (if (= op 0) (loadv p 0) (val p))))
      (= op 1) (step-on then (+ pc ROW) pc at f live (reg-of at (row-a pc)))
      (= op 9) (let (g (if live (item-op then) (row-a pc)) n (if live (item (more-items then)) (row-b pc)) then (more-items (more-items then)))
                 (if (and live (= then TAIL)) (do (store8 LATER 0 (rarely g)) (copy-args (+ pc ROW) at n (+ LATER 8) 0) GONE-ON)
                   (step-on then (behind-call pc n) pc at f live (if live (invoke pc at g n) (told pc (invoke pc at g n) (val 0))))))
      (= op 8) (let (v (operand ops pc at FED-A last)) (if live (int v) (do (store8 at 0 v) -1)))
      (and live (< op 8))
        (if (and (= op 6) (let (n (load8 FUEL 0))
                            (if (= n 0) 0
                              (> n 0) (do (counted-down n) 0)
                              (= n -1) (row-d pc)
                              (do (store8 FUEL 0 (+ n 1)) 0))))
          (call (load8 OSR-HOOK 0) f (- (row-d pc) 1) at)
          (if (and (= op 2) (int (if (handed ops) last (reg-of at (row-d pc))))) (go-on-with then (+ pc ROW) at f live (val 0))
            (go-on-with 0 (row-at f (pool-place pc)) at f live (val 0))))
      (case op
        2 (past pc f at (ways pc f at (int (reg-of at (row-a pc)))))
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
    (handed (more-items ops)) (made-by op pc at ops last)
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
(def LOOP-FUEL 16384)   ; rounds until a running loop is compiled
(room OSR-HOOK 8)
(def F-DEOPT 28)
(def F-LIVE-AT 30)
(room DEOPT-HOOK 8)
(room DEOPT-FRAME (* 64 8))
(def (spill-1 live i at) (if (& live (<< 1 i)) (store8 (+ DEOPT-FRAME (<< i 3)) 0 (reg-of at i))))
(def (spill-4 live i at)
  (if (& live (<< 15 i)) (do (spill-1 live i at) (spill-1 live (+ i 1) at) (spill-1 live (+ i 2) at) (spill-1 live (+ i 3) at))))
(def (spill-16 live i at)
  (if (& live (<< 0xffff i)) (do (spill-4 live i at) (spill-4 live (+ i 4) at) (spill-4 live (+ i 8) at) (spill-4 live (+ i 12) at))))
(def (spill-slots live at)
  (if live (do (spill-16 live 0 at) (spill-16 live 16 at) (spill-16 live 32 at) (spill-16 live 48 at))))
(rare (deopt-run info site) val (val (call (load8 DEOPT-HOOK 0) info site)))
(rare (counted-down n) (if (= n 1) (throw 0) (store8 FUEL 0 (- n 1))))
(def (counted) (let (n (load8 FUEL 0)) (if (> n 0) (counted-down n))))
(def (only-at-run) (if (> (load8 FUEL 0) 0) (do (store8 FUEL 0 1) (throw 0))))
(def (feeds pc behind op) (and (= (row-op behind) op) (= (row-a behind) (row-d pc))))
;; Is nothing left to do from row R on but to give back what register D holds?
(def (gives-back d r f)
  (if (u< (- (row-op r) 3) 2) (gives-back d (+ (if (= (row-op r) 3) (row-at (fn-rows f) (row-place r)) r) ROW) f)
    (and (= (row-op r) 8) (= (row-a r) d))))
(def (copy-args p at n args k)
  (if (< k n)
    (let (q (+ p (* ROW (/ k 3))))
      (store8 (reg-slot args k) 0 (arg-of at (case (% k 3) 0 (row-d q) 1 (row-a q) (row-b q))))
      (copy-args p at n args (+ k 1)))))
;; Run a unary function before it has machine code.
(def (apply-one n arg)
  (int (execute (fn n) (val arg) (val 0) (val 0) (val 0) (val 0) (val 0) (val 0))))
