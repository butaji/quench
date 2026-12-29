(use "core/write.qc")
(room FD 8)
(room AS-VALUE 65536)         ; 1: a function that is asked for as a value, so that its record is needed too

;; Move compiler state into the finished program's address space.
;; Only parameters that are read and not already exact can carry new facts.
;; Leave code and the result interval in every record.
(def (open-block f)
  (or (and (= (fn-params f) 0) (<= (fn-count f) 10) (not (& (fn-notes f) (| RARE MEMBER))))
    (rec go (i 0)
      (and (< i (fn-params f))
        (let (p (+ (fn-facts f) (* i FACT)) b (param-range f i))
          (or (and (fact-uses p) (!= (fact-lo b) (fact-hi b))) (go (+ i 1))))))))
(def (ship f) (if (open-block f) (ship-open f) (gone-rows f)))
(def (gone-rows f) (do (store8 f 0 0) (store8 f 8 0) (store8 f 16 0) (store4 f 32 0)))
(def (ship-open f)
  (let (n (fn-count f) rows (moved-in (fn-rows f) (* ROW n)))
    (store8 f 8 (moved-in (fn-constants f) (* 8 (rec go (i 0 most 0) (if (= i n) most (let (r (row-at rows i)) (go (+ i 1) (if (= (row-op r) 0) (max most (+ (pool-place r) 1)) most))))))))
    (store8 f 16 (moved-in (fn-facts f) (fact-bytes f)))
    (store8 f 0 rows)))
;; The offset in each function record names its block in the open image, plus one.
;; Restore its address only when a program reaches it.
(def (blocks-kept)
  (let (start (take 0))
    (store8 (fn 1) 8 start)
    (rec go (i 0)
      (if (< i (load8 SEEN-COUNT 0))
        (let (n (load4 (+ SEEN-BLOCKS (* 4 i)) 0) b (reached-block n) to (moved-in b (- (block-behind b) b)))
          (store4 (fn n) 44 (+ (- to start) 1)) (store8 to 0 0) (store8 to 8 0) (go (+ i 1)))))))
;; ELF maps the rows in place. On Darwin point the records at the mapped rows on first use.
(def (open-rows)
  (let (r (fn 1) records (load8 r 24))
    (if records
      (let (from (+ records (load4 r 16)) code (- records (load4 r 20) 1) base (load8 r 32) delta (- from base) bytes (- (load8 r 8) base))
        (rec go (src records f (fn FIRST-OWN))
          (if (< src from)
            (do (if (fn-rows src)
                  (do (store8 f 0 (+ (fn-rows src) delta)) (store8 f 8 (+ (fn-constants src) delta)) (store8 f 16 (+ (fn-facts src) delta))))
                (if (fn-code src) (store8 f 24 (+ code (fn-code src))))
                (copy8 (+ f 32) (+ src 32) 4)
                (go (+ src FN) (+ f FN)))))
        (store8 MAPPED-ROWS 0 from) (store8 MAPPED-ROWS 8 bytes)
        (store8 r 8 (+ from bytes)) (store8 r 24 0)))))
(def (moved-in from bytes) (let (to (take bytes)) (copy8 to from (>> (+ bytes 7) 3)) to))
;; Only an open image needs record 1. The catch chain at byte 16 belongs to this process.
(def (image-header to) (copy8 to (table) (if (load8 RULES 0) 8 11)) (store8 to 16 0))
(def (out at n) (rec go (at at n n) (if (> n 0) (let (done (sys 1 (load8 FD 0) at n)) (if (<= done 0) (sys 231 1) (go (+ at done) (- n done)))))))

;; ONE WAY to a finished program, for quench, qx and what they build from Lua: from function MAIN on all that is asked for is made, by MAKE, and lies in
;; file NAME. The texts end at GAP. A program with RULES for its objects is closed: they lie from AFTER on, and those from START on may change. Without
;; them it is open: it can still mix, so it takes along the rows that new facts can improve, and the list of its blocks.
(def (finished name rooms main make gap after start rules)
  (let (end (take 0))
    (demand main make gap after start rules)
    (if rules (image name rooms main gap after start end)
      (let (after (pages (take 0)))
        (store8 (fn 0) 8 after) (store8 (fn 1) 0 gap)
        (rec go (n FIRST-OWN) (if (< n (made)) (let (f (fn n)) (do (if (load4 f 44) (ship f) (gone-rows f)) (go (+ n 1))))))
        (blocks-kept)
        ;; Keep new allocations off the last page of deferred compiler data.
        (store8 (fn 0) 8 (pages (take 0)))
        (image name rooms main gap after (take 0) (take 0))))))
(def (own-clear n) (let (p (own n)) (do (clear-bytes p n) p)))
