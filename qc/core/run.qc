;; The interpreter follows jumps directly. During mix a block runs up to its delimiter, yielding 0 for
;; fallthrough, -1 for return or the destination row plus one for a jump.
;; The frame belongs to this invocation. Slot zero carries the return.
;; LIVE: 1 when running the program. Its frame has to go before a last call, so that call is left for `execute-live`.
;; In what mix makes of it a last call is a jump anyway.
(use "core/rows.qc")
(def (reg-slot at r) (+ at (<< r 3)))
(def (reg-of at r) val (loadv (reg-slot at r) 0))
(def (arg-of at r) val (if (= r NONE) (val 0) (reg-of at r)))
;; What the row at pc of a program gives or stores, from the object at BASE. A language that knows more of it than its value may say so to mix.
(told (told pc (v val) (base val)) val v)
;; a question of the language itself, which its facts answer; without them nobody knows
(told (facts-say what (v val) (base val)) -1)
(def (interpret f at) val
  (run-part (fn-rows f) at f 0)
  (reg-of at 0))
(def (transfer pc f at)
  (store8 (reg-slot at (row-d pc)) 0
    (if (row-op pc) (reg-of at (row-a pc)) (loadv (+ (fn-constants f) (<< (pool-place pc) 3)) 0))))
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
        exit (if yes (run-part (+ pc ROW) at f 0)
               (= (row-op e) 3) (run-part (+ e ROW) at f 0)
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
  (if (not exit) (run-part (+ (end-of pc f) ROW) at f 0)
    (< exit -1) (answered-if (+ (end-of pc f) ROW) f at (= exit YES))
    exit))
;; Both fallthrough and jumps resume one row beyond their delimiter.
(def (continue-at pc f jump)
  (+ (if jump (row-at (fn-rows f) (row-place pc)) pc) ROW))
;; After a call or constant, consume a following constant without dispatching again.
(def (resume next at f live)
  (if (= (row-op next) 0)
    (do (transfer next f at) (run-part (+ next ROW) at f live))
    (run-part next at f live)))
(def (run-part pc at f live)
  (let (op (row-op pc) next (+ pc ROW))
    ;; Test constants directly. A known opcode lets mix drop the move test in transfer.
    (if (= op 0) (do (transfer pc f at) (resume next at f live))
      (>= op FIRST-OWN)
        (let (y (reg-of at (row-b pc)) x (reg-of at (row-a pc)) z (reg-of at (row-d pc)))
          ;; Only rows from if through return can take the result as a test or end the call.
          (if (not (u< (- (row-op next) 2) 7)) (do (put-result op pc at x y z) (resume next at f live))
            (feeds pc next 2)
              (if live (run-part (continue-at next f (not (int (put-result op pc at x y z)))) at f live)
                (past next f at (if (int (put-result op pc at x y z)) (way next f at 1) (way next f at 0))))
            (and live (gives-back pc next f))
              (do (store8 LATER 0 (rarely op)) (store8 LATER 8 x) (store8 LATER 16 y) (store8 LATER 24 z) -1)
            (do (put-result op pc at x y z) (run-part next at f live))))
      (= op 1) (do (transfer pc f at) (run-part next at f live))
      (and live (< op 8))
        (let (jump (if (= op 2) (not (int (reg-of at (row-a pc)))) (or (= op 3) (>= op 6))))
          (if (or (= op 5) (= op 6)) (counted))
          (run-part (continue-at pc f jump) at f live))
      (case op
        2 (past pc f at (if (int (reg-of at (row-a pc))) (way pc f at 1) (way pc f at 0)))
        (9 10) (let (a (row-a pc) g (if (= op 9) a (int (reg-of at a))) behind (+ next (* ROW (/ (+ (row-b pc) 2) 3))))
                 (if (and live (gives-back pc behind f)) (do (store8 LATER 0 g) (invoke-later next at (row-b pc) 0) -1)
                   (do (store8 (reg-slot at (row-d pc)) 0 (told pc (invoke pc at g) (val 0)))
                       (run-part behind at f live))))
        8 (do (store8 at 0 (reg-of at (row-a pc))) -1)
        (3 4) 0
        (6 7) (+ (row-place pc) 1)
        5 (let (end (row-at (fn-rows f) (row-place pc)) again (+ 1 (>> (- pc (fn-rows f)) 3)) leave (+ 1 (row-place pc))
                exit (rec repeat-block ()
                       (ended-from end at (row-a end) (row-a pc))
                       (let (x (run-part next at f 0)) (if (= x again) (repeat-block) (= x leave) 0 x))))
            (if exit exit (do (ended-from end at 0 (row-a end)) (run-part (+ end ROW) at f live))))
        (do (perform pc at) (run-part next at f live))))))
(def (perform pc at)
  (let (op (row-op pc) d (row-d pc) a (row-a pc) b (row-b pc) dst (reg-slot at d))
    (if (u< (- op 20) 4)
      (let (p (+ (int (reg-of at a)) b) x (int (told pc (reg-of at d) (reg-of at a))))
        (case op 20 (store1 p 0 x) 21 (store2 p 0 x) 22 (store4 p 0 x) (store8 p 0 x)))
      (store8 dst 0
        (case op
          14 (val (catch (int (reg-of at a)) (reg-of at b)))
          15 (val (throw (reg-of at a)))
          (let (x (int (reg-of at a)) p (+ x b))
            (case op
              39 (told pc (loadv p 0) (reg-of at a))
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
  (let (at (frame (frame-size f)))
    (store8 at 0 w)
    (entered f at x y z a b c)
    (interpret f at)))
(def (frame-size f) (let (n (fn-registers f)) (if (< n 7) 7 n)))
(def (entered f at (x val) (y val) (z val) (a val) (b val) (c val))
  (given f at 8 x) (given f at 16 y) (given f at 24 z)
  (given f at 32 a) (given f at 40 b) (given f at 48 c))
(def (given f at i (x val)) (store8 (+ at i) 0 (told (+ f i) x (val 0))))
;; A call that is left for later: the function, or 0, and its values. Nothing is allocated before it is made.
(room LATER 72)
;; FUEL: while a program is built, how many more rounds and calls may be done for it; at 1 it has asked for too much, or for what only the run has.
(room FUEL 8)
(def (counted) (let (n (load8 FUEL 0)) (if n (if (= n 1) (throw 0) (store8 FUEL 0 (- n 1))))))
(def (only-at-run) (if (load8 FUEL 0) (do (store8 FUEL 0 1) (throw 0))))
(def (feeds pc behind op) (and (= (row-op behind) op) (= (row-a behind) (row-d pc))))
;; Nothing is left to do behind a call but to give back what it gave.
(def (gives-back pc r f)
  (if (u< (- (row-op r) 3) 2) (past-end pc r f) (feeds pc r 8)))
(rare (past-end pc r f)
  (gives-back pc (+ (if (= (row-op r) 3) (row-at (fn-rows f) (row-place r)) r) ROW) f))
(def (invoke-later p at n k)
  (if (< k n)
    (let (q (+ p (* ROW (/ k 3))))
      (store8 (+ LATER 8 (* 8 k)) 0 (arg-of at (case (% k 3) 0 (row-d q) 1 (row-a q) (row-b q))))
      (invoke-later p at n (+ k 1)))))
(def (execute-live f (w val) (x val) (y val) (z val) (a val) (b val) (c val)) val
  (let (v (run-live f w x y z a b c) g (load8 LATER 0))
    (if (not g) v
      (do (store8 LATER 0 0)
          (val (call g (loadv LATER 8) (loadv LATER 16) (loadv LATER 24) (loadv LATER 32) (loadv LATER 40) (loadv LATER 48) (loadv LATER 56) (loadv LATER 64)))))))
(def (run-live f (w val) (x val) (y val) (z val) (a val) (b val) (c val)) val
  (let (at (frame (frame-size f)))
    (counted)
    (store8 at 0 w)
    (entered f at x y z a b c)
    (run-part (fn-rows f) at f 1)
    (reg-of at 0)))

;; Run a unary function before it has machine code.
(def (apply-one n arg)
  (int (execute (fn n) (val arg) (val 0) (val 0) (val 0) (val 0) (val 0) (val 0))))
