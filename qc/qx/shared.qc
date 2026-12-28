(use "core/write.qc")
(def TABLE (* 65536 FN))
(room FD 8)
(room AS-VALUE 65536)         ; 1: a function that is asked for as a value, so that its record is needed too

;; Move compiler state into the finished program's address space.
;; Only parameters that are read and not already exact can carry new facts.
;; Leave code and the result interval in every record.
(def (open-block f)
  (rec go (i 0)
    (and (< i (fn-params f))
      (let (p (+ (fn-facts f) (* i FACT)) b (param-range f i))
        (or (and (fact-uses p) (!= (fact-lo b) (fact-hi b))) (go (+ i 1)))))))
(def (ship f) (if (open-block f) (ship-open f) (gone-rows f)))
(def (gone-rows f) (do (store8 f 0 0) (store8 f 8 0) (store8 f 16 0) (store4 f 32 0)))
(def (ship-open f)
  (let (n (fn-count f) rows (moved-in (fn-rows f) (* ROW n)))
    (store8 f 8 (moved-in (fn-constants f) (* 8 (rec go (i 0 most 0) (if (= i n) most (let (r (row-at rows i)) (go (+ i 1) (if (= (row-op r) 0) (max most (+ (pool-place r) 1)) most))))))))
    (store8 f 16 (moved-in (fn-facts f) (fact-bytes f)))
    (store8 f 0 rows)))
;; Quench can make programs too: record 1 says where the texts end 8, and where and how long the list of its own blocks is 8 + 8.
(def (blocks-kept)
  (let (start (take 0))
    (store8 (fn 1) 8 start)
    (rec go (i 0)
      (if (< i (load8 SEEN-COUNT 0))
        (let (n (load4 (+ SEEN-BLOCKS (* 4 i)) 0) b (lies-at n) to (moved-in b (- (block-behind b) b)))
          (store8 to 0 n) (store8 to 8 0) (go (+ i 1)))))
    (store8 (fn 1) 16 (- (take 0) start))))
;; ELF maps these rows in place. Darwin leaves them in the image until the program mixes itself.
(def (open-rows)
  (let (r (fn 1) from (load8 r 24) to (load8 r 32) bytes (- (load8 r 8) to))
    (if (and from (>= bytes 0)) (do (copy8 to from (>> bytes 3)) (store8 r 8 (+ from bytes)) (store8 r 24 0)))))
;; Function numbers remain valid when the loader slides the code.
(def (blocks-again)
  (let (r (fn 1))
    (open-rows)
    (store8 BLOCKS-SIZE 0 (load8 r 16))
    (copy8 BLOCKS (load8 r 8) (>> (load8 r 16) 3))
    (store8 r 8 0)
    (rec go (b BLOCKS) (if (< b (block-end)) (do (store8 b 0 (fn-code (fn (load8 b 0)))) (go (block-behind b)))))))
(def (moved-in from bytes) (let (to (take bytes)) (copy8 to from (>> (+ bytes 7) 3)) to))
;; Only the first eleven words describe the image. The catch chain at byte 16 belongs to this process.
(def (image-header to) (copy8 to (table) 11) (store8 to 16 0))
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
        (rec go (n FIRST-OWN) (if (< n (made)) (let (f (fn n)) (do (if (fn-code f) (ship f) (gone-rows f)) (go (+ n 1))))))
        (blocks-kept)
        ;; Keep new allocations off the last page of deferred compiler data.
        (store8 (fn 0) 8 (pages (take 0)))
        (image name rooms main gap after (take 0) (take 0))))))
(def (own-clear n) (let (p (own n)) (do (clear-bytes p n) p)))
