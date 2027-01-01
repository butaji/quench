;; THE INTERPRETER, the one definition of what rows do. Mix binds it to a program, row by row: then a block runs up to its delimiter, yielding 0 for
;; fallthrough, -1 for return or the destination row plus one for a jump, and slot zero carries the return.
;; LIVE: 1 when running the program. Then qx has bound it to the rows of one step (`run-step`), each step goes on to the one that the next row names,
;; and what a function returns is what its last step gives.
(use "core/program.qc")
(use "qx/blocks.qc")
(def (reg-slot at r) (+ at (<< r 3)))
(def (reg-of at r) val (loadv (reg-slot at r) 0))
(def (arg-of at r) val (if (= r NONE) (val 0) (reg-of at r)))
;; the same for argument K of N
(def (nth-arg at r k n) val (if (< k n) (reg-of at r) (val 0)))
;; What the row at pc of a program gives or stores, from the object at BASE. A language that knows more of it than its value may say so to mix.
(told (told pc (v val) (base val)) val v)
;; a question of the language itself, which its facts answer; without them nobody knows
(told (facts-say what (v val) (base val)) -1)
;; 1 in a finished program. Only that has objects whose form was chosen for them, so nothing else asks which one an object has: a finished program makes
;; the functions that do ask anew.
(told (form-asked what (v val)) 0)
;; Two questions about the form of v itself, which mix answers. Is nothing known of it?
(def OF-FORMLESS -3) (def OF-ASTRAY -5)   ; the questions of qx/blocks.qc are powers of two
;; Did it come by a way that says nothing of its form, while others do? Where an operation has one or two usual forms (`has-forms?`), that way is seldom taken.
;; A step ends there and the next row goes on by its own, so no step holds once more for such ways what follows.
(def (astray? (v val)) (form-asked OF-ASTRAY v))
(def (block-on key) (form-asked key (val 0)))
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
(late (ways pc f at yes) (met pc f at (if yes (way pc f at 1) (way pc f at 0))))
;; What its two ways answer meets where it ends: whoever goes on from there does so once, so qx leaves the call.
(late (ways-of pc f at op (x val) (y val) (z val))
  (let (next (+ pc ROW)) (met next f at (if (int (put-result op pc at x y z)) (way next f at 1) (way next f at 0)))))
;; Values that are read no more go, so that what comes behind doesn't depend on which way was taken. Only mix gains by that. The rows say which.
;; Versions share immutable 16-bit register lists. END carries the low 32 bits of their address in its own aligned 4 GiB arena.
(def (ended-from end at i n) (ended-at (pointer (+ (| (& (int end) 0xffffffff00000000) (row-place end)) (* 2 i))) at n))
(def (ended-at p at n) (if n (do (ended-at (+ p 2) at (- n 1)) (store8 (reg-slot at (load2 p 0)) 0 (val 0)))))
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
(def DROP FED-B)          ; no operation bits either: nobody reads the result of the call in front, so it is neither looked at nor stored
(def (dropped? ops) (= (item ops) DROP))
(def (skips? ops) (or (= (item ops) KEEP) (dropped? ops)))
;; A constant marked A or D passes the earlier result through. Only a consumer
;; whose liveness test covers both inputs can omit the earlier store.
(def (keeps-last? ops) (and (= (& ops 255) 1) (u< (- (fed ops) 1) (- FED-B 1))))
(def (handed ops) (and (!= (fed ops) 0) (not (keeps-last? ops))))
(def (forwards-last? ops)
  (and (keeps-last? ops)
       (let (nx (more-items ops) nop (item-op nx) arity (fn-params (+ (functions) (* nop FN))))
         (and (= (fed nx) FED-B) (or (and (= (fed ops) FED-A) (= arity 2)) (and (= (fed ops) FED-D) (= arity 3)))))))
(def TAIL FED-A)          ; no operation bits: a last call, distinct from feeding a return. The language may let it take over the frame of its caller
;; (`takes-over?`, `taken-over`), else it is deferred.
(def (item-op ops) (let (i (- (& ops (- FED-D 1)) 1)) (if (< i 64) i (+ i STEP-GAP))))
;; TO: the address of the first step, in a register from step to step. A row says how far behind it its own step stands (`step-to`).
(def (run-step ops pc at f to (last val)) (run-row pc ops (item-op ops) at f 1 to last))
;; Keep the row cursor first through continuations so mix can prove progress even when a helper stays out of line.
(def (run-part pc at f) (call (+ ROW-READERS (min (row-op pc) ROW-KINDS)) pc at f))
;; What the interpreter does with a row of each kind, mixed when quench is built: who compiles a program starts behind the questions that the kind answers.
;; The last is for all that a language calls.
(def ROW-KINDS 64)
(def (row-read kind pc at f) (run-row pc 0 (if (= kind ROW-KINDS) (max (row-op pc) FIRST-OWN) kind) at f 0 0 (val 0)))
(family ROW-READERS row-read (+ ROW-KINDS 1))
(def (go-on-with pc ops at f live to (last val))
  (if (not live) (run-part pc at f)
    (let (ops (if (skips? ops) (more-items ops) ops))
      (if ops (run-step ops pc at f to last) (int (call (step-to pc to) pc at f to))))))
(def GONE-ON 1)            ; no value: a last call is left in LATER
;; The next row's place is only worked out where it is needed, so that one register can hold both.
(def (behind-call pc n) (+ pc ROW (* ROW (arg-rows n))))
;; Behind a call a constant costs less than a word kept in memory over it.
(def (to-behind g to) (if (remembers? g) (steps-at) to))
(def (step-on pc then next at f live to (v val))
  (do (if (not (handed then)) (store8 (reg-slot at (row-d pc)) 0 v)) (go-on-with next then at f live to v)))
(def LOOKS-NOW 16384)   ; added to a LOOK: this round is looked at, whoever spent the rounds
(def (run-row pc ops op at f live to (last val))
  (let (then (more-items ops))
    (if (>= op FIRST-OWN)
        (let (y (operand ops pc at FED-B last) x (operand ops pc at FED-A last) z (operand ops pc at FED-D last))
          (if live
              (if (= then TAIL) (if (takes-over? op x) (taken-over at x (if (= (fn-params (+ (functions) (* op FN))) 1) 0 y) 0 0 0 0 0) (do (store8 LATER 0 (rarely op)) (store8 LATER 8 x) (store8 LATER 16 y) (store8 LATER 24 z) GONE-ON))
                ;; With three inputs D is also the third argument, unless forwarded. KEEP requires a write.
                (let (v (if (remembers? op) (let (v (called-at pc op x y z (val 0) (val 0) (val 0))) (if (dropped? then) v (result-for op v))) (op-at pc op x y z)))
                  (if (and then (has-forms? op) (astray? v)) (do (store8 (reg-slot at (row-d pc)) 0 v) (go-on-with (+ pc ROW) 0 at f live to v))
                    (or (handed then) (forwards-last? then) (and (not (keeps-last? then)) (!= (item then) KEEP) (!= (fed ops) FED-D) (gives-last? op)))
                    (go-on-with (+ pc ROW) then at f live to v)
                    (step-on pc then (+ pc ROW) at f live (to-behind op to) v))))
            ;; Only rows from if through return can take the result as a test or end the call.
            (if (feeds pc (+ pc ROW) 2) (past (+ pc ROW) f at (ways-of pc f at op x y z))
                (do (put-result op pc at x y z) (run-part (+ pc ROW) at f)))))
      (or (= op 0) (= op 55))
        (let (p (row-at (if live f (fn-constants f)) (pool-place pc)) x (if (= op 0) (loadv p 0) (val p)))
          (if (and live (= op 0) (keeps-last? ops))
            (let (nop (item-op then) arity (fn-params (+ (functions) (* nop FN)))
                  np (+ pc ROW) nthen (more-items then) fd (fed ops))
              (if (and (= (fed then) FED-B)
                       (or (and (or (= fd FED-D) (= fd FED-A)) (= arity 2))
                           (and (= fd FED-D) (= arity 3))))
                (let (nx (if (= arity 3) (operand then np at FED-A last) x)
                      ny (operand then np at FED-B last)
                      nz (if (= arity 3) x (val 0))
                      v (val (call nop nx ny nz)))
                  (if (handed nthen) (go-on-with (+ np ROW) nthen at f live to v)
                    (step-on np nthen (+ np ROW) at f live to v)))
                (do (store8 (reg-slot at (row-d pc)) 0 x)
                    (go-on-with (+ pc ROW) then at f live to last))))
            (step-on pc then (+ pc ROW) at f live to x)))
      (= op O-NUMBER) (step-on pc then (+ pc ROW) at f live to (val (- (pool-place pc) HALF)))
      (= op 1) (step-on pc then (+ pc ROW) at f live to (reg-of at (row-a pc)))
      (= op 9) (let (g (if live (item-op then) (row-a pc)) n (if live (item (more-items then)) (row-b pc)) then (more-items (more-items then)))
                 (if (and live (= then TAIL))
                     (let (p (+ pc ROW) q (+ p ROW) f (reg-of at (row-d p)))
                       (if (takes-over? g f)
                         (taken-over at f (nth-arg at (row-a p) 1 n) (nth-arg at (row-b p) 2 n) (nth-arg at (row-d q) 3 n) (nth-arg at (row-a q) 4 n) (nth-arg at (row-b q) 5 n)
                           (nth-arg at (row-d (+ q ROW)) 6 n))
                         (do (store8 LATER 0 (rarely g)) (copy-args p at n (+ LATER 8) 0) GONE-ON)))
                   (step-on pc then (behind-call pc n) at f live (if live (to-behind g to) to) (if live (let (v (invoke pc at g n 1)) (if (and (remembers? g) (not (dropped? then))) (result-for g v) v)) (told pc (invoke pc at g n 0) (val 0))))))
      (= op 8) (let (v (operand ops pc at FED-A last)) (if live (int v) (do (store8 at 0 v) -1)))
      (and live (or (< op 8) (= op O-ROUND)))   ; ROUND: O-AGAIN where nobody counts the rounds
        (if (and (= op 6) (let (n (load8 FUEL 0)) (if (and (< n -1) (<= (row-d pc) LOOKS-NOW)) (do (store8 FUEL 0 (+ n 1)) 0) (and (!= n 0) (round-counted (row-d pc))))))
          (call (load8 OSR-HOOK 0) f (- (row-d pc) 1) at)
          (if (and (= op 2) (int (if (handed ops) last (reg-of at (row-d pc))))) (go-on-with (+ pc ROW) then at f live to (val 0))
            (go-on-with (if (and (= op O-ROUND) (= then 0)) (looped-to (row-at f (pool-place pc))) (row-at f (pool-place pc))) (if (= op O-ROUND) then 0) at f live to (if (= op O-ROUND) last (val 0)))))
      (case op
        2 (past pc f at (ways pc f at (int (reg-of at (row-a pc)))))
        10 (do (store8 (reg-slot at (row-d pc)) 0 (told pc (invoke pc at (int (reg-of at (row-a pc))) (row-b pc) 0) (val 0)))
               (run-part (behind-call pc (row-b pc)) at f))
        (3 4) 0
        (6 7) (+ (row-place pc) 1)
        5 (let (end (row-at (fn-rows f) (row-place pc)) again (+ 1 (>> (- pc (fn-rows f)) 3)) leave (+ 1 (row-place pc))
                exit (rec repeat-block ()
                       (ended-from end at (row-a end) (row-a pc))
                       (let (x (run-part (+ pc ROW) at f)) (if (= x again) (repeat-block) (= x leave) 0 x))))
            (if exit exit (do (ended-from end at 0 (row-a end)) (run-part (+ end ROW) at f))))
        (let (v (perform op pc at ops last))
          (go-on-with (+ pc ROW) then at f live to v))))))
;; Where the loop at hand begins, if a step ends with its round: the next step goes on from here at once and doesn't wait until the place in the row
;; is loaded. Only another loop than the last one waits.
(room LOOP-TOP 8)
(rare (looped-miss p) (do (store8 LOOP-TOP 0 p) p))
(def (looped-to p) (let (q (load8 LOOP-TOP 0)) (if (= p q) q (looped-miss p))))
(def (perform op pc at ops (last val)) val
  (if (stores op)
    (let (p (+ (pointer (int (operand ops pc at FED-A last))) (row-b pc)) x (int (told pc (reg-of at (row-d pc)) (reg-of at (row-a pc)))))
      (do (case op 20 (store1 p 0 x) 21 (store2 p 0 x) 22 (store4 p 0 x) (store8 p 0 x)) (val 0)))
    (handed (more-items ops)) (made-by op pc at ops last)
    (do (store8 (reg-slot at (row-d pc)) 0 (made-by op pc at ops last)) (val 0))))
(def (made-by op pc at ops (last val)) val
  (let (b (row-b pc) x (int (operand ops pc at FED-A last)) p (+ (pointer x) b))
    (case op
      14 (val (catch x (reg-of at b)))
      15 (val (throw (val x)))
      53 (val (table))    ; the program whose rows are being interpreted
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
(room OSR-HOOK 8)
(room LEFT-HOOK 8)
(rare (leave-code many from) val (val (call (load8 LEFT-HOOK 0) many from)))
;; Are there no rounds left before the running loop, if it has a LOOK, is looked at? Whoever counts none pays one test.
(rare (round-counted look)
  (let (n (load8 FUEL 0))
    (if (> n 0) (do (counted-down n) 0) look)))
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
    (do (store8 (reg-slot args k) 0 (arg-of at (row-d p)))
        (if (< (+ k 1) n) (store8 (reg-slot args (+ k 1)) 0 (arg-of at (row-a p))))
        (if (< (+ k 2) n) (store8 (reg-slot args (+ k 2)) 0 (arg-of at (row-b p))))
        (copy-args (+ p ROW) at n args (+ k 3)))))
;; Run a unary function before it has machine code.
(def (apply-one n arg)
  (int (execute (fn n) (val arg) (val 0) (val 0) (val 0) (val 0) (val 0) (val 0))))
