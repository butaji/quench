;; AHEAD OF TIME. What the main function does before anything from outside is needed is done while the program is built: its modules, classes and
;; metatables stand in the finished program as objects. Rows and whole loops are done in order. A row that needs an argument of the command
;; line stays if it only computes, and one that shows plain values stays too: nothing done later changes them. The first other one ends it. If a call
;; turns out to need the outside, all starts again and ends before it.
(use "lua/load.qc")
(def MOST-ROUNDS (<< 1 20))
(def MOST-AHEAD (<< 1 18))   ; bytes of objects: a word needs up to three of the FACT-COUNT facts
(room ROW-DONE (<< 1 16))     ; 1: done now, 2: and its value is read by a row that stays, 3: never done
(room ROW-VALUE 8)        ; the new pool, indexed by row
(room REG-KNOWN (<< 1 16))    ; in the end: a row behind reads it
;; The names are asked for before anything is done ahead: to make one later could need the room that has just run out.
(room MAIN 40)                ; the main function 8, its frame 8, the row that may not be done 8, the names arg 8 and _G 8
(def (main-row i) (row-at (fn-rows (load8 MAIN 0)) i))
(def (known-now? r) (load1 (+ REG-KNOWN r) 0))
(def (knows! r yes) (store1 (+ REG-KNOWN r) 0 yes))
(def (now-in-reg r) val (loadv (load8 MAIN 8) (<< r 3)))
(def (row-behind i) (+ i (row-width (main-row i))))
(room UNKNOWN 8)
(def (unknown-read r x) (if (not (known-now? r)) (store8 UNKNOWN 0 1)))
;; A call reads what the rows behind it say.
(def (all-read i f) (rec go (k i) (if (< k (row-behind i)) (do (reads (main-row k) f 0) (go (+ k 1))))))
(def (all-known? i)
  (do (store8 UNKNOWN 0 0) (all-read i unknown-read)
      (= (load8 UNKNOWN 0) 0)))
;; Its value depends on nothing but values, and it changes nothing: such a row may also run later.
(def (thing? r) (and (known-now? r) (let (v (now-in-reg r)) (and (!= v 0) (= (tag-of v) 0) (not (str? v))))))
(closed (only-computes? i)
  (let (r (main-row i) op (row-op r) g (if (or (= op lua-one-1) (= op lua-call-1)) (row-a r) NONE))
    (or (u< op O-LOOP) (= op lua-truth) (= op lua-rest) (and (= op O-LOADV) (= (row-a r) 0))
        (and (= op lua-index) (not (thing? (row-a r))))
        (and (>= op lua-add) (<= op lua-le) (not (thing? (row-a r))) (not (thing? (row-b r))))
        (and (!= g NONE) (known-now? g) (let (f (now-in-reg g)) (and (= (kind-of f) K-FN) (or (= (number-of f) lib-tonumber) (= (number-of f) lib-tostring))))))))
;; It only shows plain values outside, or looks at the clock: of all that it reads only the function is an object. What it gives isn't known.
(room THINGS 8)
(def (thing-read r x) (if (thing? r) (store8 THINGS 0 (+ (load8 THINGS 0) 1))))
(closed (only-outside? i)
  (let (r (main-row i) op (row-op r) g (if (= op O-CALL) (row-d (+ r ROW)) (u< (- op lua-one-0) 14) (row-a r) NONE))
    (and (!= g NONE) (thing? g) (let (f (now-in-reg g)) (and (is-function (kind-of f)) (case (number-of f) (lib-print lib-io-write lib-clock) 1 0)))
      (do (store8 THINGS 0 0) (all-read i thing-read) (= (load8 THINGS 0) 1)))))
;; A LOOP is done as a whole if it needs nothing unknown: what it reads or writes that was there before is known, and none of it is the name arg.
(def (loop-needs r live) (if (if (known-now? r) (= (int (now-in-reg r)) (load8 MAIN 24)) (or (>= r 63) (& (>> live r) 1))) (store8 UNKNOWN 0 1)))
(closed (loop-known? i e)
  (let (live (live-mask-at (load8 MAIN 0) i))
    (store8 UNKNOWN 0 0)
    (rec go (k i)
      (if (<= k e)
        (let (r (main-row k) op (row-op r))
          (do (reads r loop-needs live) (if (writes op) (loop-needs (row-d r) live))
              (if (and (= op O-CONST) (= (row-constant (load8 MAIN 0) k) (load8 MAIN 24))) (store8 UNKNOWN 0 1)) (go (+ k 1))))))
    (= (load8 UNKNOWN 0) 0)))
;; The interpreter goes from the loop on to the step behind it, which returns: register 0, the main function itself, says that nothing else did.
(def (step-of f i) (+ (steps-of f) (* (- (step-at f i) 1) ROW)))
(closed (do-loop (ends val)) val
  (let (f (load8 MAIN 0) at (load8 MAIN 8) i (& (int ends) 65535) behind (+ (>> (int ends) 16) 1) stop (step-of f behind) first (step-of f i))
    (store8 stop 0 (+ (entry-of STEPS) (- (load1 (+ ONE-STEP (- (just O-RET) 1)) 0) 1)))
    (if (= (int (val (call (row-op first) first at f))) (load8 at 0)) TRUE 0)))
(closed (loop-done? i e)
  (let (f (load8 MAIN 0))
    (if (not (steps-of f)) (steps-made f 1 0))
    (let (stop (step-of f (+ e 1)) was (load8 stop 0) yes (= (catch do-loop (val (| i (<< e 16)))) TRUE))
      (store8 stop 0 was)
      yes)))
;; Is there still work and room left? The newest object may have grown over the end. And a row that made many tables of one layout since FROM stays: they
;; are data, of which the facts know more by the row that makes them all than by each of them.
(def MOST-ALIKE 4)          ; in a loop; from MOST-IN-SET on the facts would be lost
(room LAYOUTS-MADE (<< 2 12))
(def (few-alike? at most) (do (store2 at 0 (+ (load2 at 0) 1)) (<= (load2 at 0) most)))
(closed (within? from most)
  (and (> (load8 FUEL 0) 1) (<= (load8 HEAP 0) (load8 HEAP 8))
    (do (clear-wide LAYOUTS-MADE (<< 2 12))
        (rec go (p from)
          (or (>= p (load8 HEAP 0))
            (and (or (!= (kind-of (val p)) K-TABLE) (few-alike? (+ LAYOUTS-MADE (<< (& (>> (int (layout-of (val p))) 3) 4095) 1)) most)) (go (+ p (size-of (val p))))))))))
(def (names-arg? i)
  (let (r (main-row i)) (and (u< (- (row-op r) FIRST-OWN) 4096) (> (fn-params (fn (row-op r))) 1) (known-now? (row-b r)) (= (load8 (reg-slot (load8 MAIN 8) (row-b r)) 0) (load8 MAIN 24)))))
(closed (do-row (pc val)) val
  (let (r (int pc) op (row-op r) at (load8 MAIN 8))
    (if (= op O-CALL) (store8 (reg-slot at (row-d r)) 0 (invoke r at (row-a r) (row-b r)))
      (>= op FIRST-OWN) (put-result op r at (reg-of at (row-a r)) (if (> (fn-params (fn op)) 1) (reg-of at (row-b r)) (val 0)) (if (> (fn-params (fn op)) 2) (reg-of at (row-d r)) (val 0)))
      (= op O-CONST) (store8 (reg-slot at (row-d r)) 0 (loadv (+ (fn-constants (load8 MAIN 0)) (<< (pool-place r) 3)) 0))
      (= op O-MOVE) (store8 (reg-slot at (row-d r)) 0 (reg-of at (row-a r)))
      (perform op r at 0 (val 0)))
    TRUE))
(closed (row-done! k)
  (let (r (main-row k))
    (store1 (+ ROW-DONE k) 0 1)
    (if (writes (row-op r)) (do (knows! (row-d r) 1) (store8 (saved-row k) 0 (now-in-reg (row-d r)))))))
(def (left-out from to) (if (< from to) (do (store1 (+ ROW-DONE from) 0 3) (left-out (+ from 1) to))))
;; Does rows i..end. Gives the row where it had to stop, or -1.
(closed (done-ahead i end)
  (if (>= i end) -1
    (let (r (main-row i) op (row-op r) known (all-known? i))
      (if (= i (load8 MAIN 16)) i
        (= op O-IF)
          (let (e (row-place r) else (= (row-op (main-row e)) O-ELSE) stop (branch-end (fn-rows (load8 MAIN 0)) i))
            (if (not known) (if (computes-all? i stop) (done-ahead (+ stop 1) end) i)
              (let (yes (int (now-in-reg (row-a r))) from (if yes (+ i 1) else (+ e 1) stop) to (if yes e stop))
                (do (left-out i from) (left-out to (+ stop 1))
                    (let (at (done-ahead from to)) (if (>= at 0) at (done-ahead (+ stop 1) end)))))))
        (and (= op O-LOOP) (loop-known? i (row-place r)) (let (from (load8 HEAP 0)) (and (loop-done? i (row-place r)) (within? from MOST-ALIKE))))
          (let (e (row-place r)) (do (rec go (k i) (if (<= k e) (do (row-done! k) (go (+ k 1))))) (done-ahead (+ e 1) end)))
        (or (u< (- op O-ELSE) 6) (= op 15)) i
        ;; A closure is immutable only after all its captures have been stored.
        (and (= op O-STORE8) (not known) (known-now? (row-a r)) (is-function (kind-of (now-in-reg (row-a r)))))
          (let (f (load8 MAIN 0)) (/ (- (last-put f (row-a r) r) (fn-rows f)) ROW))
        (or (not known) (names-arg? i)) (if (or (only-computes? i) (and known (= op lua-index))) (do (knows! (row-d r) 0) (done-ahead (row-behind i) end)) i)
        (only-outside? i) (do (if (writes op) (knows! (row-d r) 0)) (done-ahead (row-behind i) end))
        (let (from (load8 HEAP 0)) (and (= (catch do-row (val r)) TRUE) (within? from MOST-IN-SET)))
          (do (rec go (k i) (if (< k (row-behind i)) (do (row-done! k) (go (+ k 1))))) (done-ahead (row-behind i) end))
        i))))
;; Rows i..end stay, one way or the other.
(closed (computes-all? i end)
  (do (rec go (k i) (if (< k end) (do (if (writes (row-op (main-row k))) (knows! (row-d (main-row k)) 0)) (go (+ k 1)))))
      (rec go (k i) (or (>= k end) (and (only-computes? k) (go (row-behind k)))))))

;; What the rows that stay read of those that are done. From the last to the first; N values so far.
(def (saved-row i) (+ (load8 ROW-VALUE 0) (<< i 3)))
(def (read-behind r x) (knows! r 1))
(closed (marked-values i depth n)
  (if (< i 0) n
    (let (r (main-row i) op (row-op r) d (row-d r))
      (if (load1 (+ ROW-DONE i) 0)
        (if (and (= (load1 (+ ROW-DONE i) 0) 1) (writes op) (known-now? d))
          (let (v (loadv (saved-row i) 0) move (or (list? v) (not (lasts? v))))
            (knows! d 0) (store1 (+ ROW-DONE i) 0 (if move 2 0))
            (if (not move) (row! r O-CONST d i 0))
            (marked-values (- i 1) depth (+ n move)))
          (marked-values (- i 1) depth n))
        (do (if (= op O-CONST) (do (store8 (saved-row i) 0 (row-constant (load8 MAIN 0) i)) (row! r O-CONST d i 0)))
            (if (and (= depth 0) (writes op)) (knows! d 0)) (if (!= op O-ARGS) (all-read i read-behind))
            (marked-values (- i 1) (if (= op O-END) (+ depth 1) (or (= op O-IF) (= op O-LOOP)) (- depth 1) depth) n))))))
;; Plain words, including untagged truth values, stay in the pool. Only moving values need closure slots.
(closed (main-with n) val
  (let (f (load8 MAIN 0) c (lua-closure (/ (- f (functions)) FN) (+ n 1)))
    (store8 f 8 (load8 ROW-VALUE 0)) (store8 c 16 (loadv ROOTS R-GLOBALS))
    (rec go (i 0 k 1)
      (if (< i (fn-count f))
        (let (r (main-row i) how (load1 (+ ROW-DONE i) 0) keep (= how 2))
          (do (if keep (do (store8 (+ (int c) (up-word k)) 0 (load8 (saved-row i) 0)) (row! r O-LOADV (row-d r) 0 (up-word k)))
                how (row! r O-MOVE 0 0 0))
              (go (+ i 1) (+ k keep))))))
    c))
(def (row-constant f i) (let (r (row-at (fn-rows f) i)) (if (= (row-op r) 0) (load8 (+ (fn-constants f) (* 8 (pool-place r))) 0) 0)))
;; Something may look at the arguments of the command line that this can't see.
(closed (peeks? n)
  (let (arg (load8 MAIN 24) g (load8 MAIN 32))
    (rec go (m (load8 FIRST-LUA 0) i 0)
      (and (< m (made))
        (if (= i (fn-count (fn m))) (go (+ m 1) 0)
          (let (c (row-constant (fn m) i)) (or (= c g) (and (= c arg) (!= m n)) (go m (+ i 1)))))))))
;; Gives the main function N of a program, with all done that can be.
(closed (run-ahead n) val
  (let (f (fn n) regs (max (fn-registers f) 7) at (frame regs) limit (do (arg-made) (collect 0) (store8 MAIN 24 (name-of "arg")) (store8 MAIN 32 (name-of "_G")) (load8 HEAP 8)) base (load8 HEAP 56) free (load8 HEAP 0) size (- (load8 HEAP 64) base) roots (root-bytes) kept (map-room (+ size roots)))
    (store8 MAIN 0 f) (store8 MAIN 8 at) (store8 MAIN 16 -1)
    (copy8 kept ROOTS (>> roots 3)) (copy8 (+ kept roots) base (>> size 3))
    (store8 HEAP 8 (+ free MOST-AHEAD))
    (if (< (fn-count f) 65536)
      (do (store8 ROW-VALUE 0 (row-room (<< (fn-count f) 3)))
          (rec go ()
            (clear-wide ROW-DONE (<< 1 16)) (clear-wide REG-KNOWN (<< 1 16)) (clear-bytes at (* 8 regs))
            (store8 FUEL 0 MOST-ROUNDS) (store8 at 0 (main-closure n)) (knows! 0 1)
            (let (stop (done-ahead 0 (fn-count f)) stop (if (peeks? n) 0 (>= stop 0) (if (all-known? stop) stop -1) -1))
              (store8 FUEL 0 0)
              (if (and (>= stop 0) (!= stop (load8 MAIN 16)))
                (do (copy8 ROOTS kept (>> roots 3)) (copy8 base (+ kept roots) (>> size 3)) (store8 HEAP 0 free) (store8 MAIN 16 stop) (go)))))))
    (store8 (- (fn-rows f) 8) 0 0)
    (sys 11 kept (+ size roots))
    (clear-wide REG-KNOWN (<< 1 16))
    (store8 HEAP 8 (+ (load8 HEAP 0) MOST-AHEAD))
    (let (c (if (< (fn-count f) 65536) (main-with (marked-values (- (fn-count f) 1) 0 0)) (main-closure n)))
      (store8 HEAP 8 limit) c)))
