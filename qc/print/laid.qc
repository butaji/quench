;; A TINY LOOP IS LAID OUT SEVERAL TIMES. A processor goes back once in a round of its own at most, and it knows a way by the turns that led there: so a loop
;; of a few instructions waits for its jump and guesses its end wrong. Laid out LOOP-COPIES times (a word of each printer) it jumps back only behind the last,
;; and each end has a place of its own. The rows in front of `again` stand behind each other then, and those behind it in the opposite order:
;; they close what those have opened. What only one round knows has a register for each copy. Only the text that is printed gets longer: whoever opens the function sees one loop.
(def MOST-LAID 12)       ; rows
(def (laid-row? op) (or (< op 5) (u< (- op 6) 2) (and (u< (- op 16) 44) (not (u< (- op 51) 3)) (!= op 56))))
;; The row that goes back, if the loop at I is one of those.
(def (goes-back f i)
  (let (r (row-at (fn-rows f) i) end (row-place r))
    (if (or (!= (row-op r) O-LOOP) (> (- end i) (+ MOST-LAID 1))) 0
      (rec go (k (+ i 1) back 0)
        (let (op (row-op (row-at (fn-rows f) k)))
          (if (= k end) back
            (not (laid-row? op)) 0
            (= op O-AGAIN) (if back 0 (go (+ k 1) k))
            (go (+ k 1) back)))))))
;; A loop that stores one word side by side has a better way (`note-simple-loop`): nothing in it loads, and one of its sums adds 1.
(def (one-made? f r) (rec go (i 0) (and (< i (fn-count f)) (let (w (row-at (fn-rows f) i)) (or (and (= (row-op w) 0) (= (row-d w) r) (= (load8 (+ (fn-constants f) (* 8 (pool-place w))) 0) 1)) (go (+ i 1)))))))
(def (side-by-side? f i)
  (let (end (row-place (row-at (fn-rows f) i)))
    (rec go (k (+ i 1) stored 0 one 0)
      (if (= k end) (and stored one)
        (let (r (row-at (fn-rows f) k) op (row-op r))
          (and (not (loads op)) (go (+ k 1) (or stored (stores op)) (or one (and (= op 24) (or (one-made? f (row-a r)) (one-made? f (row-b r))))))))))))
(def (laid-back f i) (let (back (goes-back f i)) (if (and back (not (side-by-side? f i))) back 0)))
(def (laid-more f i) (let (back (laid-back f i)) (if back (* (- LOOP-COPIES 1) (- (row-place (row-at (fn-rows f) i)) i 2)) 0)))
(def (all-laid f) (rec go (i 0 more 0) (if (= i (fn-count f)) more (go (+ i 1) (+ more (laid-more f i))))))
;; Is register d written once, in rows FROM up to END, and read only behind that and in front of END?
(def (one-round? f d from end)
  (let (n (fn-count f))
    (rec go (i 0 made 0)
      (if (= i n) made
        (let (r (row-at (fn-rows f) i) in (and (>= i from) (< i end)))
          (if (and (reads-reg? r d) (not (and in made))) 0
            (and (writes (row-op r)) (= (row-d r) d)) (and in (not made) (go (+ i 1) 1))
            (go (+ i 1) made)))))))
(room LAID-NAMES (* 8 (+ MOST-LAID 2)))   ; for each row of the loop the register that it writes, if only one round knows it, else NONE
(def (laid-name p by)
  (rec go (k 0) (if (<= k MOST-LAID) (if (= (load8 (+ LAID-NAMES (* 8 k)) 0) (load2 p 0)) (store2 p 0 (+ by k)) (go (+ k 1))))))
(room LAID 32)           ; the loop at hand: its row, the row that goes back, its end, and where the new places of all rows are
(def (new-place i copy)
  (let (from (load8 LAID 0) back (load8 LAID 8) end (load8 LAID 16))
    (+ (load4 (+ (load8 LAID 24) (* 4 i)) 0) (if (and (> i from) (< i back)) (* copy (- back from 1)) (and (> i back) (< i end)) (* copy (- back (- end 1))) 0))))
;; Row i of f as copy C of it, whose own registers begin at BY.
(def (row-laid f out i copy by)
  (let (r (row-at (fn-rows f) i) to (row-at out (new-place i copy)) op (row-op r))
    (store8 to 0 (load8 r 0))
    (if (or (= op O-IF) (= op O-ELSE) (u< (- op O-LOOP) 3)) (place! to (new-place (row-place r) copy)))
    (if copy (do (operands to laid-name by 1) (if (writes op) (laid-name (+ to 2) by))))))
(closed (laid-out f)
  (let (more (if (> LOOP-COPIES 1) (all-laid f) 0) n (fn-count f) rows (fn-rows f) registers (fn-registers f) params (fn-params f))
    (if (or (not more) (> (+ n registers more more) 60000)) f
      (let (to (own FN) out (own (* ROW (+ n more))) at (own (* 4 (+ n 1))) facts (own (facts-size (+ registers more more) params)))
        (copy8 to f (/ FN 8)) (store8 to 0 out) (store8 to 16 facts) (store8 LAID 24 at)
        (rec go (r 0) (if (< r registers) (do (store8 (+ facts (* r FACT)) 0 (<< (fact-kind (+ (fn-facts f) (* r FACT))) 48)) (go (+ r 1)))))
        ;; Where each row lies, of those in a loop its first copy.
        (rec go (i 0 m 0 back -2 front 0)
          (if (< i n)
            (let (b (laid-back f i) more (- LOOP-COPIES 1)
                  m (+ m (if (= i back) (* more front) (= i (+ back 1)) (- (laid-more f (- back front 1)) (* more front)) 0)))
              (do (store4 (+ at (* 4 i)) 0 m)
                  (if b (go (+ i 1) (+ m 1) b (- b i 1)) (go (+ i 1) (+ m 1) back front))))))
        (store8 LAID 0 0) (store8 LAID 8 0) (store8 LAID 16 0)
        (rec go (i 0 next registers)
          (if (= i n)
              (do (store4 to 32 (+ (load4 to 32) more)) (store2 to 36 next) (copy8 (param-range to 0) (param-range f 0) (* params 2)))
            (let (back (laid-back f i) end (row-place (row-at rows i)))
              (if back
                (do (store8 LAID 0 i) (store8 LAID 8 back) (store8 LAID 16 end)
                    (rec name (k 0)
                      (if (<= k MOST-LAID)
                        (let (r (row-at rows (+ i 1 k)) own (and (< (+ i 1 k) end) (writes (row-op r)) (one-round? f (row-d r) (+ i 1) end)))
                          (store8 (+ LAID-NAMES (* 8 k)) 0 (if own (row-d r) NONE)) (name (+ k 1)))))
                    (row-laid f out i 0 0)
                    (rec each (j (+ i 1))
                      (if (< j end)
                        (do (rec copies (c 0) (if (< c (if (= j back) 1 LOOP-COPIES)) (do (row-laid f out j c (+ next (* (- c 1) (- end i)))) (copies (+ c 1)))))
                            (each (+ j 1)))))
                    (rec kinds (c 1 by next)
                      (if (< c LOOP-COPIES)
                        (do (rec each (k 0) (if (< k (- end i)) (let (d (load8 (+ LAID-NAMES (* 8 k)) 0)) (do (store8 (+ facts (* (+ by k) FACT)) 0 (if (= d NONE) 0 (load8 (+ facts (* d FACT)) 0))) (each (+ k 1))))))
                            (kinds (+ c 1) (+ by (- end i))))))
                    (go end (+ next (* (- LOOP-COPIES 1) (- end i)))))
                (do (row-laid f out i 0 0) (go (+ i 1) next))))))
        (lives to 1)
        to))))
