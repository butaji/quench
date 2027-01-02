;; THE INTERPRETER, the one definition of what rows do. Mix binds it to a program, row by row: then a block runs up to its delimiter, yielding 0 for
;; fallthrough, -1 for return or the destination row plus one for a jump, and slot zero carries the return.
;; LIVE: 1 when running the program. Then qx has bound it to the rows of one step (`run-step`), each step goes on to the one that the next row names,
;; and what a function returns is what its last step gives.
(use "core/program.qc")
(use "qx/blocks.qc")
(own "core/live.qc")
(own "core/parts.qc")
(def (reg-slot at r) (+ at (<< r 3)))
(def (reg-of at r) val (loadv (reg-slot at r) 0))
(def (arg-of at r) val (if (= r NONE) (val 0) (reg-of at r)))
;; the same for argument K of N
;; The first value of a call whose first row of arguments is P: what the row in front made, if the step feeds it.
(def (first-arg (p place) at n ops (last val)) val (if (fed ops) last (nth-arg at (row-d p) 0 n)))
(def (nth-arg at r k n) val (if (< k n) (reg-of at r) (val 0)))
;; What the row at pc of a program gives or stores, from the object at BASE. A language that knows more of it than its value may say so to mix.
(told (told (pc place) (v val) (base val)) val v)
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
;; The row that is being run, for who has to say where something went wrong. 0 in a finished program: nothing is left of its rows. Asked with 1, also where mix knows it.
(def (row-here) (form-asked OF-ROW (val 0)))
(def (interpret (f place) at) val
  (run-part (fn-rows f) at f)
  (reg-of at 0))
(def (put-result op (pc place) at (x val) (y val) (z val)) val
  (let (v (told pc (val (call op x y z)) (val 0)))
    (store8 (reg-slot at (row-d pc)) 0 v) v))
;; One way of the `if` at pc, and what comes behind both, unless that way jumped. If another `if` comes right behind, each way answers it by itself:
;; what it knows may tell.
(def YES -2)
(def NO -3)
(def (end-of (pc place) (f place)) place
  (row-at (fn-rows f) (branch-end (fn-rows f) (/ (- pc (fn-rows f)) ROW))))
(def (way (pc place) (f place) at yes)
  (let (e (row-at (fn-rows f) (row-place pc))
        exit (if yes (run-part (+ pc ROW) at f)
               (= (row-op e) 3) (run-part (+ e ROW) at f)
               0))
    (if exit exit (following pc f at))))
(def (following (pc place) (f place) at)
  (let (end (end-of pc f) next (+ end ROW))
    (ended-from end at 0 (row-a end))
    (if (!= (row-op next) 2) 0 (int (reg-of at (row-a next))) YES NO)))
;; Both ways of an `if`, up to where they meet. If they have answered the `if` behind it, the ways of that one are gone too, so that all meet again
;; behind the last: what comes there is run, and mixed, once. Then the exit says where that is.
(def (met (pc place) (f place) at exit)
  (if (< exit -1)
      (let (next (+ (end-of pc f) ROW) then (ways next f at (= exit YES)))
        (if then then (- -4 (/ (- (end-of next f) (fn-rows f)) ROW))))
    exit))
(late (ways (pc place) (f place) at yes) (met pc f at (if yes (way pc f at 1) (way pc f at 0))))
;; What its two ways answer meets where it ends: whoever goes on from there does so once, so qx leaves the call.
(late (ways-of (pc place) (f place) at op (x val) (y val) (z val))
  (let (next (+ pc ROW)) (met next f at (if (int (put-result op pc at x y z)) (way next f at 1) (way next f at 0)))))
;; The same where the row between them turns the answer around: what the answer tells of x and y would be lost in a number that is asked again.
(late (ways-turned (pc place) (f place) at op (x val) (y val) (z val))
  (let (next (+ pc ROW ROW)) (met next f at (if (int (put-result op pc at x y z)) (turned-way next f at 0) (turned-way next f at 1)))))
(def (turned-way (pc place) (f place) at yes) (do (store8 (reg-slot at (row-a pc)) 0 (val yes)) (way pc f at yes)))
(def (turns-for-if? (pc place)) (and (turns? (row-op pc)) (feeds pc (+ pc ROW) 2)))
;; Values that are read no more go, so that what comes behind doesn't depend on which way was taken. Only mix gains by that. The rows say which.
;; Versions share immutable 16-bit register lists. END carries the low 32 bits of their address in its own aligned 4 GiB arena.
(def (ended-from (end place) at i n) (ended-at (+ (& end 0xffffffff00000000) (row-place end) (* 2 i)) at n))
(def (ended-at (p place) at n) (if n (do (ended-at (+ p 2) at (- n 1)) (store8 (reg-slot at (load2 p 0)) 0 (val 0)))))
(def (past (pc place) (f place) at exit)
  (if (not exit) (run-part (+ (end-of pc f) ROW) at f)
    (< exit -1) (run-part (row-at (fn-rows f) (- -3 exit)) at f)
    exit))
;; STEPS. An item names an operation and the operand taking the previous result.
;; Six fit in a word; a longer step ends its word with LINK and which rest follows (`step-rest`). The low eight bits hold the operation plus one, the high two select D, A or B.
;; A call is followed by its function and argument count. Pack functions directly behind core operations.
(def ITEM-BITS 10)
(def STEP-GAP (- FIRST-OWN 64))
(def FED-D (<< 1 (- ITEM-BITS 2)))
(def FED-A (* 2 FED-D))
(def FED-B (* 3 FED-D))
(def (item ops) (& ops (- (<< 1 ITEM-BITS) 1)))
(def LINK FED-D)           ; no operation bits
(def (more-items ops) (let (rest (>> ops ITEM-BITS)) (if (= (item rest) LINK) (step-rest (>> rest ITEM-BITS)) rest)))
;; LIVE in a running step: 1, or 2 + the number of the rest that follows this word. Mix goes on as long as a number comes nearer to 0: OPS does within a word,
;; this one from word to word, so a rest may only go on by one with a smaller number.
(def (words-left ops) (if (= ops 0) 1 (let (rest (>> ops ITEM-BITS)) (if (= (item rest) LINK) (+ 2 (>> rest ITEM-BITS)) (words-left rest)))))
(def (fed ops) (& ops FED-B))
(def (source-of (pc place) which) (load2 (+ pc (>> which (- ITEM-BITS 3))) 0))
(def (operand ops (pc place) at which (last val)) val
  (if (= (fed ops) which) last (reg-of at (source-of pc which))))
(def KEEP 64)
(def DROP FED-B)          ; no operation bits either: nobody reads the result of the call in front, so it is neither looked at nor stored
(def (dropped? ops) (= (item ops) DROP))
;; A step carries two values. HOLD: what the row in front made is held, not stored. TWO-IN: the next operation takes it as A, beside the last one as B.
;; Behind KEEP both are stored too: HOLD then saves a read, and arithmetic behind TWO-IN that takes nothing of the last value has the held one on both sides.
;; PUT-BACK, with a number: a name and the write under it. That goes to the place that the name so many rows further up was read from: what is known of it still holds.
(def HOLD (+ KEEP FED-D))
(def TWO-IN (+ KEEP FED-A))
(def PUT-BACK (+ KEEP FED-B))
;; A step that ends early stores what it holds, for the row that would have taken it.
;; Is that nothing, a read under a name was not asked for it (`held-late?`): that row is done again.
(def (held-stored ops (pc place) at (f place) (held val))
  (if (or (not ops) (= (item ops) HOLD)) 0
    (= (item ops) TWO-IN) (store8 (reg-slot at (row-a pc)) 0 (if (= held (val 0)) (held-found (- pc ROW) (row-a pc) at f) held))
    (held-stored (more-items ops) (if (skips? ops) pc (+ pc ROW)) at f held)))
(rare (held-found (pc place) d at (f place)) val (if (= (row-d pc) d) (found-again pc at f) (held-found (- pc ROW) d at f)))
(def (skips? ops) (or (= (item ops) KEEP) (dropped? ops)))
;; A constant marked A or D passes the earlier result through. Only a consumer
;; whose liveness test covers both inputs can omit the earlier store.
(def (keeps-last? ops) (and (= (& ops 255) 1) (u< (- (fed ops) 1) (- FED-B 1))))
;; What a constant's row gives: the value, or the place of a name (O-SITE).
(def (pool-value op (pc place) (pool place)) val (let (p (row-at pool (pool-place pc))) (if (= op 0) (loadv p 0) (noted-at p))))
;; A name marked B stands between a value and the write that puts it under that name: the value goes past it.
(def (names-key? ops) (= ops (+ O-SITE 1 FED-B)))
(def (handed ops) (and (!= (fed ops) 0) (not (keeps-last? ops))))
(def (forwards-last? ops)
  (and (keeps-last? ops)
       (let (nx (more-items ops) nop (item-op nx) arity (fn-params (+ (functions) (* nop FN))))
         (and (= (fed nx) FED-B) (or (and (= (fed ops) FED-A) (= arity 2)) (and (= (fed ops) FED-D) (= arity 3)))))))
(def TAIL FED-A)          ; no operation bits: a last call, distinct from feeding a return. The language may let it take over the frame of its caller
;; (`takes-over?`, `taken-over`), else it is deferred.
(def (item-op ops) (let (i (- (& ops (- FED-D 1)) 1)) (if (< i 64) i (+ i STEP-GAP))))
;; TO: the address of the first step, in a register from step to step. A row says how far behind it its own step stands (`step-to`).
(def (run-step ops (pc place) at (f place) live to (last val) (held val)) (run-row pc ops (+ (item-op (if (= (item ops) TWO-IN) (more-items ops) ops)) (<< live 16)) at f to last held))
;; Keep the row cursor first through continuations so mix can prove progress even when a helper stays out of line.
(def (run-part (pc place) at (f place)) (call (+ ROW-READERS (min (row-op pc) ROW-KINDS)) pc at f))
;; What the interpreter does with a row of each kind, mixed when quench is built: who compiles a program starts behind the questions that the kind answers.
;; The last is for all that a language calls.
(def ROW-KINDS 64)
(def (row-read kind (pc place) at (f place)) (run-row pc 0 (if (= kind ROW-KINDS) (max (row-op pc) FIRST-OWN) kind) at f 0 (val 0) (val 0)))
(family ROW-READERS row-read (+ ROW-KINDS 1))
(def (go-on-with (pc place) ops at (f place) live to (last val) (held val))
  (if (not live) (run-part pc at f)
    (let (ops (if (skips? ops) (more-items ops) ops) hold (= (item ops) HOLD) ops (if hold (more-items ops) ops) held (if hold last held))
      (if ops (run-step ops pc at f live to last held) (int (run-steps pc at f to))))))
(def GONE-ON 1)            ; no value: a last call is left in LATER
;; The next row's place is only worked out where it is needed, so that one register can hold both.
(def (behind-call (pc place) n) place (+ pc ROW (* ROW (arg-rows n))))
;; Behind a call a constant costs less than a word kept in memory over it.
(def (to-behind g to) (if (remembers? g) (steps-at) to))
(def LOOKS-NOW 16384)   ; added to a LOOK: this round is looked at, whoever spent the rounds
;; A CHAIN: operations on fractions, each of which takes what the one in front made. What is no fraction makes no number, and that goes through to the end: so one question
;; there answers for all of them. If the answer is no, the first is done by itself, and what is behind it may be a chain again.
(def (one-item ops) (if (= (item ops) TWO-IN) (more-items ops) ops))
;; LEFT, `words-left`, is for mix alone, which goes on as long as a number gets smaller.
(def (chained? ops left) (let (ops (one-item ops)) (and left (!= (item ops) KEEP) (handed ops) (chains? (item-op ops)))))
;; Is something held that the chain in OPS takes? Then whoever starts without a fraction has most to do again, but nothing is kept for them.
(def (waited-for? ops left) (and ops left (or (= (item ops) TWO-IN) (let (then (more-items ops)) (waited-for? then (words-left then))))))
(def (long-chain? then) (and (chained? then (words-left then)) (let (more (more-items (one-item then))) (chained? more (words-left more)))))
;; One that is stored too, in front of a chain that waits, is a chain of its own.
(def (one-for-chain? then) (and (= (item then) KEEP) (waited-for? then (words-left then))))
(def (chain-rest ops live) (let (then (more-items (one-item ops))) (if (chained? then (words-left then)) (chain-rest then (words-left then)) then)))
(def (chain-rows ops live bytes) (let (then (more-items (one-item ops))) (if (chained? then (words-left then)) (chain-rows then (words-left then) (+ bytes ROW)) bytes)))
(def (chain-made ops live (pc place) at (last num) (held val)) num
  (let (two (= (item ops) TWO-IN) ops (one-item ops) then (more-items ops)
        x (if two (num-in held) (= (fed ops) FED-A) last (num-in (reg-of at (row-a pc)))) y (if (= (fed ops) FED-B) last (and two (not (fed ops))) x (num-in (reg-of at (row-b pc))))
        r (in-chain (item-op ops) x y))
    (if (chained? then (words-left then)) (chain-made then (words-left then) (+ pc ROW) at r held) r)))
(def (number-next? ops) (or (= (item ops) HOLD) (and (handed (one-item ops)) (chains? (item-op (one-item ops))))))
;; What was found under a name is asked for nil by a chain behind it: nil is no fraction either. So NIL-TOO, in HOW, says that a chain that fails may have found nothing,
;; and the row in front is done again.
(def NIL-TOO 32768)
(def (nil-asked-late? ops left) (and (chained? ops left) (or (= (item ops) TWO-IN) (let (then (more-items ops)) (and (chained? then (words-left then)) (or (= (fed ops) FED-A) (waited-for? then (words-left then))))))))
(def (held-for-chain? ops left behind)
  (and ops left
    (if (= (item ops) TWO-IN) (and behind (chained? ops left))
      (let (op (item-op ops) chain (chains? op) then (more-items ops))
        (and (or chain (= (item ops) (+ O-SITE 1)) (usual-of op)) (held-for-chain? then (words-left then) (or chain (usual-of op))))))))
(def CHAINED (val 1))      ; held in front of a PUT-BACK: a chain made the last value, from the one that stands at that place
(def (run-chain (pc place) ops how at (f place) to (last val) (held val))
  (let (live (>> how 16) then (more-items ops) rest (chain-rest ops live) bytes (chain-rows ops live ROW) r (chain-made ops live pc at (num-in last) held))
    (if (chain-ends? r)
        (let (v (chain-val r) end (+ pc bytes))
          (do (if (not (handed rest)) (store8 (reg-slot at (row-d (- end ROW))) 0 v)) (go-on-with end rest at f (words-left rest) to v (if (= (item rest) PUT-BACK) CHAINED held))))
      (do (if (= (item ops) TWO-IN) (held-stored ops pc at f held))
          (done-alone pc at (& how (- NIL-TOO 1)) (fed (one-item ops)) (if (and (& how NIL-TOO) (= last (val 0))) (found-again (- pc ROW) at f) last))
          (held-stored then (+ pc ROW) at f held) (go-on-with (+ pc ROW) 0 at f (if live (words-left then) 0) to (val 0) held)))))
;; A row that does an operation of the language.
(def (run-own (pc place) ops how at (f place) to (last val) (held val))
  (let (two (= (item ops) TWO-IN) ops (if two (more-items ops) ops) op (& how 65535) then (more-items ops) live (if (>> how 16) (words-left then) 0))
    (let (y (operand ops pc at FED-B last) x (if two held (operand ops pc at FED-A last)) z (operand ops pc at FED-D last))
      (if (and live (= (item then) KEEP) (counts? op))
          (if (counts-whole? x y) (let (v (count-made x y)) (do (store8 (reg-slot at (row-d pc)) 0 v) (go-on-with (+ pc ROW) then at f live to v held)))
            (do (found-out pc op then x y at f held) (go-on-with (+ pc ROW) 0 at f live to (val 0) held)))
        live
          (if (= then TAIL) (if (takes-over? op x) (taken-over at x (if (= (fn-params (+ (functions) (* op FN))) 1) 0 y) 0 0 0 0 0) (do (store8 LATER 0 (rarely op)) (store8 LATER 8 x) (store8 LATER 16 y) (store8 LATER 24 z) GONE-ON))
            ;; With three inputs D is also the third argument, unless forwarded. KEEP requires a write.
            (let (v (if (remembers? op) (let (v (called-at pc op x y z (val 0) (val 0) (val 0))) (if (dropped? then) v (result-for op v))) (and (own-before-chain? op) (long-chain? then)) (before-chain x y) (op-at pc op x y z)))
              (if (and then (has-forms? op) (astray? v)) (do (store8 (reg-slot at (row-d pc)) 0 v) (held-stored then (+ pc ROW) at f held) (go-on-with (+ pc ROW) 0 at f live to v held))
                (or (handed then) (forwards-last? then) (and (not (keeps-last? then)) (!= (item then) KEEP) (!= (fed ops) FED-D) (gives-last? op)))
                (go-on-with (+ pc ROW) then at f live to v held)
                (do (if (not (handed then)) (store8 (reg-slot at (row-d pc)) 0 v)) (go-on-with (+ pc ROW) then at f live (to-behind op to) v held)))))
        ;; Only rows from if through return can take the result as a test or end the call.
        (if (feeds pc (+ pc ROW) 2) (past (+ pc ROW) f at (ways-of pc f at op x y z))
            (and (feeds pc (+ pc ROW) (row-op (+ pc ROW))) (turns-for-if? (+ pc ROW))) (past (+ pc ROW ROW) f at (ways-turned pc f at op x y z))
            (do (put-result op pc at x y z) (run-part (+ pc ROW) at f)))))))
;; The row at PC in full, where its operation wasn't the usual one.
(rare (found-out (pc place) op then (x val) (y val) at (f place) (held val))
  (do (held-stored then (+ pc ROW) at f held) (store8 (reg-slot at (row-d pc)) 0 (op-at pc op x y (val 0)))))
;; HOW: the operation, and above it LIVE. Nobody reads a count of what is still to come but mix.
(def (run-row (pc place) ops how at (f place) to (last val) (held val))
  (let (two (= (item ops) TWO-IN) whole ops ops (if two (more-items ops) ops) op (& how 65535) then (more-items ops) live (if (>> how 16) (words-left then) 0))
    (if (and live (or (> (>> how 16) 1) (number-next? then)) (usual-of op))
        (let (x (operand ops pc at FED-A last) y (operand ops pc at FED-B last) next (+ pc ROW))
          (if (call (usual-of op) x y)
              (let (v (loadv (usual-place x (int y)) 0))
                (if (and (nil-asked-late? then (words-left then)) (or (and (= (fed then) FED-B) (!= (item then) TWO-IN)) (chain-starts? (item-op (one-item then)) v v)))
                    (run-chain next then (| (item-op (one-item then)) NIL-TOO (<< live 16)) at f to v held)
                  (and v (or (!= (item then) TWO-IN) held)) (do (if (not (handed then)) (store8 (reg-slot at (row-d pc)) 0 v)) (go-on-with next then at f live to v held))
                  (do (found-out pc op then x y at f held) (go-on-with next 0 at f live to (val 0) held))))
            (do (found-out pc op then x y at f held) (go-on-with next 0 at f live to (val 0) held))))
      (and live two (not (fed ops)) (chains? op)) (run-chain pc whole how at f to last held)
      (and live (not two) (chains? op) (or (chained? then (words-left then)) (one-for-chain? then)) (or (waited-for? then (words-left then)) (chain-starts? op (operand ops pc at FED-A last) (operand ops pc at FED-B last))))
        (run-chain pc ops how at f to last held)
      (>= op FIRST-OWN) (run-own pc whole how at f to last held)
      (and live (= (item ops) PUT-BACK))
        (let (from (- pc (* ROW (item then))) set (more-items then) np (+ pc ROW) nthen (more-items set)
              o (reg-of at (row-a (+ from ROW))) site (pool-value O-SITE from f) v (if (= held CHAINED) (put-like o (int site) last) (val (call (item-op set) o site last))))
          (do (if (not (handed nthen)) (store8 (reg-slot at (row-d np)) 0 v)) (go-on-with (+ np ROW) nthen at f (words-left nthen) to v held)))
      (and live (names-key? (item ops)))
        (let (np (+ pc ROW) nthen (more-items then) v (val (call (item-op then) (reg-of at (source-of np FED-A)) (noted-at (row-at f (pool-place pc))) last)))
          (if (handed nthen) (go-on-with (+ np ROW) nthen at f (words-left nthen) to v held) (do (if (not (handed nthen)) (store8 (reg-slot at (row-d np)) 0 v)) (go-on-with (+ np ROW) nthen at f (words-left nthen) to v held))))
      (or (= op 0) (= op 55))
        (let (x (pool-value op pc (if live f (fn-constants f))))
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
                  (if (handed nthen) (go-on-with (+ np ROW) nthen at f (words-left nthen) to v held)
                    (do (if (not (handed nthen)) (store8 (reg-slot at (row-d np)) 0 v)) (go-on-with (+ np ROW) nthen at f (words-left nthen) to v held))))
                (do (store8 (reg-slot at (row-d pc)) 0 x)
                    (go-on-with (+ pc ROW) then at f live to last held))))
            (do (if (not (handed then)) (store8 (reg-slot at (row-d pc)) 0 x)) (go-on-with (+ pc ROW) then at f live to x held))))
      (= op O-NUMBER) (let (v (val (- (pool-place pc) NUMBERS-FROM))) (if (not (handed then)) (store8 (reg-slot at (row-d pc)) 0 v)) (go-on-with (+ pc ROW) then at f live to v held))
      (= op 1) (let (v (reg-of at (row-a pc))) (if (not (handed then)) (store8 (reg-slot at (row-d pc)) 0 v)) (go-on-with (+ pc ROW) then at f live to v held))
      (= op 9) (let (g (if live (item-op then) (row-a pc)) n (if live (item (more-items then)) (row-b pc)) then (more-items (more-items then)))
                 (if (and live (= then TAIL))
                     (let (p (+ pc ROW) q (+ p ROW) f (first-arg p at n ops last))
                       (if (takes-over? g f)
                         (taken-over at f (nth-arg at (row-a p) 1 n) (nth-arg at (row-b p) 2 n) (nth-arg at (row-d q) 3 n) (nth-arg at (row-a q) 4 n) (nth-arg at (row-b q) 5 n)
                           (nth-arg at (row-d (+ q ROW)) 6 n))
                         (do (store8 LATER 0 (rarely g)) (copy-args p at n (+ LATER 8) 0) GONE-ON)))
                   (let (v (if live (let (v (invoke pc at g n 1 (first-arg (+ pc ROW) at n ops last))) (if (and (remembers? g) (not (dropped? then))) (result-for g v) v)) (told pc (invoke pc at g n 0 (first-arg (+ pc ROW) at n 0 last)) (val 0)))) (if (not (handed then)) (store8 (reg-slot at (row-d pc)) 0 v)) (go-on-with (behind-call pc n) then at f live (if live (to-behind g to) to) v held))))
      (= op 8) (let (v (operand ops pc at FED-A last)) (if live (int v) (do (store8 at 0 (if (in-parts? f) (told pc v (val 0)) v)) -1)))
      (and live (or (< op 8) (= op O-ROUND)))   ; ROUND: O-AGAIN where nobody counts the rounds
        (if (and (= op 6) (let (n (load8 FUEL 0)) (if (and (< n -1) (<= (row-d pc) LOOKS-NOW)) (do (store8 FUEL 0 (+ n 1)) 0) (and (!= n 0) (round-counted (row-d pc))))))
          (loop-seen f (- (row-d pc) 1) at (row-at f (pool-place pc)))
          (if (and (= op 2) (int (if (handed ops) last (reg-of at (row-d pc))))) (go-on-with (+ pc ROW) then at f live to (val 0) held)
            (go-on-with (if (and (= op O-ROUND) (= then 0)) (looped-to (row-at f (pool-place pc))) (row-at f (pool-place pc))) (if (= op O-ROUND) then 0) at f live to (if (= op O-ROUND) last (val 0)) held)))
      (case op
        2 (past pc f at (ways pc f at (int (reg-of at (row-a pc)))))
        10 (do (store8 (reg-slot at (row-d pc)) 0 (told pc (invoke pc at (int (reg-of at (row-a pc))) (row-b pc) 0 (first-arg (+ pc ROW) at (row-b pc) 0 last)) (val 0)))
               (run-part (behind-call pc (row-b pc)) at f))
        (3 4) 0
        (6 7) (let (p (part-behind pc f)) (if (< p 0) (+ (row-place pc) 1) (goes-to-part p f at)))
        GONE (let (p (part-behind pc f)) (if (< p 0) (run-part (+ pc ROW) at f) (goes-to-part p f at)))
        5 (let (end (row-at (fn-rows f) (row-place pc)) again (+ 1 (>> (- pc (fn-rows f)) 3)) leave (+ 1 (row-place pc))
                exit (if (>= (part-behind pc f) 0) (run-part (+ pc ROW) at f)
                       (rec repeat-block ()
                         (ended-from end at (row-a end) (row-a pc))
                         (let (x (run-part (+ pc ROW) at f)) (if (= x again) (repeat-block) (= x leave) 0 x)))))
            (if exit exit (do (ended-from end at 0 (row-a end)) (if (not (loop-ends? pc)) (run-part (+ end ROW) at f) (beyond-loop (+ end ROW) at f)))))
        (let (v (perform op pc at ops last))
          (go-on-with (+ pc ROW) then at f live to v held))))))
;; Where the loop at hand begins, if a step ends with its round: the next step goes on from here at once and doesn't wait until the place in the row
;; is loaded. Only another loop than the last one waits.
(room LOOP-TOP 8)
(rare (looped-miss (p place)) place (do (store8 LOOP-TOP 0 (pointer (int p))) p))
(def (looped-to (p place)) place (let (q (load8 LOOP-TOP 0)) (if (= p q) q (looped-miss p))))
(def (perform op (pc place) at ops (last val)) val
  (if (stores op)
    (let (p (+ (pointer (int (operand ops pc at FED-A last))) (row-b pc)) x (int (told pc (reg-of at (row-d pc)) (reg-of at (row-a pc)))))
      (do (case op 20 (store1 p 0 x) 21 (store2 p 0 x) 22 (store4 p 0 x) (store8 p 0 x)) (val 0)))
    (handed (more-items ops)) (made-by op pc at ops last)
    (do (store8 (reg-slot at (row-d pc)) 0 (made-by op pc at ops last)) (val 0))))
(def (made-by op (pc place) at ops (last val)) val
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
(def (execute (f place) (w val) (x val) (y val) (z val) (a val) (b val) (c val)) val
  (let (p (part-behind (fn-rows f) f))
    (if (< p 0)
        (let (at (frame (frame-size f)))
          (store8 at 0 w)
          (entered f at x y z a b c)
          (interpret f at))
      (let (l (part-slots (pointer p)))
        (argument-left l 0 w) (argument-left l 1 x) (argument-left l 2 y) (argument-left l 3 z) (argument-left l 4 a) (argument-left l 5 b) (argument-left l 6 c)
        (told F-GAVE (run-parts (part-number (pointer p)) (frame-size f)) (val (row-noted f)))))))
(room PART-ARGS 56)      ; what the first part (core/parts.qc) finds
(rare (run-parts p n) val
  (let (at (frame (+ n 1)))
    (rec go (i 0) (if (< i 7) (do (store8 (reg-slot at i) 0 (loadv (reg-slot PART-ARGS i) 0)) (go (+ i 1)))))
    (rec go (p p)
      (store8 (reg-slot at n) 0 (val 0))
      (call p at)
      (let (next (int (reg-of at n))) (if next (go next) (reg-of at 0))))))
;; What stands around a row goes on behind it: of what comes to the end of its arm, behind the whole `if`. RUN: row R runs, else it is only passed.
(late (run-outwards (r place) at (f place) run) (if (or (not run) (= (run-part r at f) 0)) (past-arm r at f)))
(def (past-arm (r place) at (f place))
  (let (op (row-op r))
    (if (>= r (row-at (fn-rows f) (fn-count f))) 0
      (= op O-END) (run-outwards (+ r ROW) at f 1)
      (= op O-ELSE) (run-outwards (row-at (fn-rows f) (+ (row-place r) 1)) at f 1)
      (run-outwards (+ (if (or (= op O-IF) (= op O-LOOP)) (end-of r f) r) (* ROW (row-width r))) at f 0))))
(def (frame-size (f place)) (let (n (fn-registers f)) (if (< n 7) 7 n)))
(def (entered (f place) at (x val) (y val) (z val) (a val) (b val) (c val))
  (given f at 8 x) (given f at 16 y) (given f at 24 z)
  (given f at 32 a) (given f at 40 b) (given f at 48 c))
(def (given (f place) at i (x val)) (store8 (+ at i) 0 (told (+ f i) x (val 0))))
;; A call that is left for later: the function and its values. Nothing is allocated before it is made.
(room LATER 72)
;; FUEL: while a program is built, how many more rounds and calls may be done for it; at 1 it has asked for too much, or for what only the run has.
(given FUEL 8)
(given OSR-HOOK 8)
(given LEFT-HOOK 8)
(rare (leave-code many from) val (val (call (load8 LEFT-HOOK 0) many from)))
;; Are there no rounds left before the running loop, if it has a LOOK, is looked at? Whoever counts none pays one test.
(rare (round-counted look)
  (let (n (load8 FUEL 0))
    (if (> n 0) (do (counted-down n) 0) look)))
(rare (counted-down n) (if (= n 1) (throw 0) (store8 FUEL 0 (- n 1))))
(def (counted) (let (n (load8 FUEL 0)) (if (> n 0) (counted-down n))))
(def (only-at-run) (if (> (load8 FUEL 0) 0) (do (store8 FUEL 0 1) (throw 0))))
(def (feeds (pc place) (behind place) op) (and (= (row-op behind) op) (= (row-a behind) (row-d pc))))
;; Is nothing left to do from row R on but to give back what register D holds?
(def (gives-back d (r place) (f place))
  (if (u< (- (row-op r) 3) 2) (gives-back d (+ (if (= (row-op r) 3) (row-at (fn-rows f) (row-place r)) r) ROW) f)
    (and (= (row-op r) 8) (= (row-a r) d))))
(def (copy-args (p place) at n args k)
  (if (< k n)
    (do (store8 (reg-slot args k) 0 (arg-of at (row-d p)))
        (if (< (+ k 1) n) (store8 (reg-slot args (+ k 1)) 0 (arg-of at (row-a p))))
        (if (< (+ k 2) n) (store8 (reg-slot args (+ k 2)) 0 (arg-of at (row-b p))))
        (copy-args (+ p ROW) at n args (+ k 3)))))
