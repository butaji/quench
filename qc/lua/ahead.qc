;; AHEAD OF TIME. What the main function does before anything from outside is needed is done while the program is built: its modules, classes and
;; metatables stand in the finished program as objects. Only rows that no loop repeats are done, in order. A row that needs an argument of the command
;; line stays if it only computes; the first other one ends it. If a call turns out to need the outside, all starts again and ends before it.
(use "lua/load.qc")
(def MOST-ROUNDS (<< 1 20))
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
(def (only-computes? i)
  (let (r (main-row i) op (row-op r) g (if (or (= op lua-one-1) (= op lua-call-1)) (row-a r) NONE))
    (or (u< op O-LOOP) (= op lua-truth) (= op lua-rest) (and (= op O-LOADV) (= (row-a r) 0))
        (and (= op lua-index) (not (thing? (row-a r))))
        (and (>= op lua-add) (<= op lua-le) (not (thing? (row-a r))) (not (thing? (row-b r))))
        (and (!= g NONE) (known-now? g) (let (f (now-in-reg g)) (and (= (kind-of f) K-FN) (or (= (number-of f) lib-tonumber) (= (number-of f) lib-tostring))))))))
(def (names-arg? i)
  (let (r (main-row i)) (and (u< (- (row-op r) FIRST-OWN) 4096) (> (fn-params (fn (row-op r))) 1) (known-now? (row-b r)) (= (load8 (reg-slot (load8 MAIN 8) (row-b r)) 0) (load8 MAIN 24)))))
(def (do-row (pc val)) val
  (let (r (int pc) op (row-op r) at (load8 MAIN 8))
    (if (= op O-CALL) (store8 (reg-slot at (row-d r)) 0 (invoke r at (row-a r) (row-b r)))
      (>= op FIRST-OWN) (put-result op r at (reg-of at (row-a r)) (if (> (fn-params (fn op)) 1) (reg-of at (row-b r)) (val 0)) (if (> (fn-params (fn op)) 2) (reg-of at (row-d r)) (val 0)))
      (= op O-CONST) (store8 (reg-slot at (row-d r)) 0 (loadv (+ (fn-constants (load8 MAIN 0)) (<< (pool-place r) 3)) 0))
      (= op O-MOVE) (store8 (reg-slot at (row-d r)) 0 (reg-of at (row-a r)))
      (perform op r at 0 (val 0)))
    TRUE))
(def (done! i) (rec go (k i) (if (< k (row-behind i)) (do (store1 (+ ROW-DONE k) 0 1) (go (+ k 1))))))
(def (left-out from to) (if (< from to) (do (store1 (+ ROW-DONE from) 0 3) (left-out (+ from 1) to))))
;; Does rows i..end. Gives the row where it had to stop, or -1.
(def (done-ahead i end)
  (if (>= i end) -1
    (let (r (main-row i) op (row-op r) known (all-known? i))
      (if (= i (load8 MAIN 16)) i
        (= op O-IF)
          (let (e (row-place r) else (= (row-op (main-row e)) O-ELSE) stop (branch-end (fn-rows (load8 MAIN 0)) i))
            (if (not known) (if (computes-all? i stop) (done-ahead (+ stop 1) end) i)
              (let (yes (int (now-in-reg (row-a r))) from (if yes (+ i 1) else (+ e 1) stop) to (if yes e stop))
                (do (left-out i from) (left-out to (+ stop 1))
                    (let (at (done-ahead from to)) (if (>= at 0) at (done-ahead (+ stop 1) end)))))))
        (or (u< (- op O-ELSE) 6) (= op 15)) i
        ;; A closure is immutable only after all its captures have been stored.
        (and (= op O-STORE8) (not known) (known-now? (row-a r)) (is-function (kind-of (now-in-reg (row-a r)))))
          (let (f (load8 MAIN 0)) (/ (- (last-put f (row-a r) r) (fn-rows f)) ROW))
        (or (not known) (names-arg? i)) (if (or (only-computes? i) (and known (= op lua-index))) (do (knows! (row-d r) 0) (done-ahead (row-behind i) end)) i)
        (and (= (catch do-row (val r)) TRUE) (> (load8 FUEL 0) 1))
          (do (done! i) (if (writes op) (do (knows! (row-d r) 1) (store8 (saved-row i) 0 (now-in-reg (row-d r))))) (done-ahead (row-behind i) end))
        i))))
;; Rows i..end stay, one way or the other.
(def (computes-all? i end)
  (do (rec go (k i) (if (< k end) (do (if (writes (row-op (main-row k))) (knows! (row-d (main-row k)) 0)) (go (+ k 1)))))
      (rec go (k i) (or (>= k end) (and (only-computes? k) (go (row-behind k)))))))

;; What the rows that stay read of those that are done. From the last to the first; N values so far.
(def (saved-row i) (+ (load8 ROW-VALUE 0) (<< i 3)))
(def (read-behind r x) (knows! r 1))
(def (marked-values i depth n)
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
(def (main-with n) val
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
(def (peeks? n)
  (let (arg (load8 MAIN 24) g (load8 MAIN 32))
    (rec go (m (load8 FIRST-LUA 0) i 0)
      (and (< m (made))
        (if (= i (fn-count (fn m))) (go (+ m 1) 0)
          (let (c (row-constant (fn m) i)) (or (= c g) (and (= c arg) (!= m n)) (go m (+ i 1)))))))))
;; Gives the main function N of a program, with all done that can be.
(def (run-ahead n) val
  (let (f (fn n) regs (fn-registers f) at (frame regs) limit (do (arg-made) (collect 0) (store8 MAIN 24 (name-of "arg")) (store8 MAIN 32 (name-of "_G")) (load8 HEAP 8)) base (load8 HEAP 56) free (load8 HEAP 0) size (- (load8 HEAP 64) base) roots (root-bytes) kept (map-room (+ size roots)))
    (store8 MAIN 0 f) (store8 MAIN 8 at) (store8 MAIN 16 -1)
    (copy8 kept ROOTS (>> roots 3)) (copy8 (+ kept roots) base (>> size 3))
    (store8 HEAP 8 (- (+ free (>> (load8 HEAP 24) 1)) SPARE))
    (if (< (fn-count f) 65536)
      (do (store8 ROW-VALUE 0 (row-room (<< (fn-count f) 3)))
          (rec go ()
            (clear-bytes ROW-DONE (<< 1 16)) (clear-bytes REG-KNOWN (<< 1 16)) (clear-bytes at (* 8 regs))
            (store8 FUEL 0 MOST-ROUNDS) (store8 at 0 (main-closure n)) (knows! 0 1)
            (let (stop (done-ahead 0 (fn-count f)) stop (if (peeks? n) 0 (>= stop 0) (if (all-known? stop) stop -1) -1))
              (store8 FUEL 0 0)
              (if (and (>= stop 0) (!= stop (load8 MAIN 16)))
                (do (copy8 ROOTS kept (>> roots 3)) (copy8 base (+ kept roots) (>> size 3)) (store8 HEAP 0 free) (store8 MAIN 16 stop) (go)))))))
    (sys 11 kept (+ size roots))
    (clear-bytes REG-KNOWN (<< 1 16))
    (let (c (if (< (fn-count f) 65536) (main-with (marked-values (- (fn-count f) 1) 0 0)) (main-closure n)))
      (store8 HEAP 8 limit) c)))
