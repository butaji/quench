(use "core/write.qc")
(def TABLE (* 65536 FN))
(def VALUES-AT (<< 1 30))
(def ROOMS-AT (<< 1 31))
(room FD 8)
(room NO-ROWS 8)            ; 1: the finished program has no interpreter
(room VALUED 65536)        ; 1: a function that is used as a value, so that its record is needed too

;; Move compiler state into the finished program's address space.
;; Only parameters that are read and not already exact can carry new facts.
;; Leave code and the result interval in every record.
(def (open-block f)
  (rec go (i 0)
    (and (< i (fn-params f))
      (let (p (+ (fn-facts f) (* i FACT)))
        (or (and (fact-uses p) (!= (fact-lo p) (fact-hi p))) (go (+ i 1)))))))
(def (ship f)
  (if (open-block f) (ship-open f)
    (do (store8 f 0 0) (store8 f 8 0) (store8 f 16 0) (store4 f 32 0))))
(def (ship-open f)
  (let (n (fn-count f) rows (moved-in (fn-rows f) (* ROW n)))
    (store8 f 8 (moved-in (fn-constants f) (* 8 (rec go (i 0 most 0) (if (= i n) most (let (r (row-at rows i)) (go (+ i 1) (if (= (row-op r) 0) (max most (+ (pool-place r) 1)) most))))))))
    (store8 f 16 (moved-in (fn-facts f) (* FACT (fn-registers f))))
    (store8 f 0 rows)))
;; Quench can make programs too: record 1 says where the texts end 8, and where and how long the list of its own blocks is 8 + 8.
(def (blocks-kept) (do (store8 (fn 1) 16 (load8 BLOCKS-SIZE 0)) (store8 (fn 1) 8 (take (load8 BLOCKS-SIZE 0)))))
;; ELF maps these rows in place. Darwin leaves them in the image until the program mixes itself.
(def (open-rows)
  (let (r (fn 1) from (load8 r 24))
    (if (and from (< (load8 r 32) (load8 r 8))) (let (to (load8 r 32)) (copy8 to from (>> (- (load8 r 8) to) 3)) (store8 r 24 0)))))
(def (blocks-again) (do (open-rows) (store8 BLOCKS-SIZE 0 (load8 (fn 1) 16)) (copy8 BLOCKS (load8 (fn 1) 8) (>> (load8 (fn 1) 16) 3)) (store8 (fn 1) 8 0)))
(def (moved-in from bytes) (let (to (take bytes)) (copy8 to from (>> (+ bytes 7) 3)) to))
(def (out at n) (rec go (at at n n) (if (> n 0) (let (done (sys 1 (load8 FD 0) at n)) (if (<= done 0) (sys 231 1) (go (+ at done) (- n done)))))))
