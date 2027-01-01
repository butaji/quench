(use "core/write.qc")
(room FD 8)
(room OPEN-ROWS-FN 8)
(room WRITE-SUMMARY-FN 8)
(def (opens?) (let (n (load8 OPEN-ROWS-FN 0)) (and n (reached-block n))))
(room IMAGE-FLOOR 8)
;; A function can need an entry at startup (bit 0), a record for later specialization (bit 1), or both.
(room RECORD-USE 65536)
(def (entry-needed n) (& (load1 (+ RECORD-USE n) 0) 1))
(def (record-needed n) (& (load1 (+ RECORD-USE n) 0) 2))

;; Move compiler state into the finished program's address space.
;; Only parameters that are read and not already exact can carry new facts.
;; Leave code and the result interval in every record.
(def (open-block f)
  (or (and (= (fn-params f) 0) (<= (fn-count f) 10) (not (& (fn-notes f) MEMBER)) (or (not (& (fn-notes f) RARE)) (& (fn-notes f) LATE)))
    (rec go (i 0)
      (and (< i (fn-params f))
        (let (p (+ (fn-facts f) (* i FACT)) b (param-range f i))
          (or (and (fact-uses p) (!= (fact-lo b) (fact-hi b))) (go (+ i 1))))))))
(def (gone-rows f) (do (store8 f 0 0) (store8 f 8 0) (store8 f 16 0) (store4 f 32 (& (load4 f 32) (| KEEPS-LAYOUTS PURE-ALLOC ELDEST)))))
;; finish packs rows, constants and facts together. Move the whole span once.
(def (ship f)
  (let (rows (fn-rows f) end (+ (fn-facts f) (fact-bytes f)) delta (- (moved-in rows (- end rows)) rows))
    (store8 f 0 (+ rows delta)) (store8 f 8 (+ (fn-constants f) delta)) (store8 f 16 (+ (fn-facts f) delta))))
;; What mix opens for a user program lies together: each function that asks for facts, then all that it calls, then what is ours alone. The rest is opened
;; only for a finished program. What lies from FROM on has been moved.
(def (shipped? f from) (u< (- (fn-rows f) from) (- (take 0) from)))
(def (ship-with n from)
  (let (f (fn n))
    (if (and (= (load4 f 44) 2) (not (shipped? f from)))
      (do (ship f)
          (rec go (i 0) (if (< i (fn-count f)) (let (g (callee (row-at (fn-rows f) i))) (do (if (and g (or (not (rare g)) (& (fn-notes (fn g)) LATE))) (ship-with g from)) (go (+ i 1))))))))))
(rare (ship-those flag other from) (rec go (n FIRST-OWN) (if (< n (made)) (do (if (and (& (load4 (fn n) 32) flag) (= (& (load4 (fn n) 32) OF-OTHER) other)) (ship-with n from)) (go (+ n 1))))))
;; The offset in each function record names its block in the open image, plus one.
;; Restore its address only when a program reaches it.
(def (keep-need kind to)
  (if (and (or (= kind TO-FUNCTION) (= kind TO-VALUE)) (u< to (made))) (keep-rec to)))
(closed (keep-rec n)
  (if (not (record-needed n))
    (let (f (fn n) b (reached-block n))
      (store1 (+ RECORD-USE n) 0 (| (entry-needed n) 2))
      (if (fn-rows f)
        (rec go (i 0)
          (if (< i (fn-count f))
            (let (g (callee (row-at (fn-rows f) i)))
              (do (if g (keep-rec g)) (go (+ i 1)))))))
      (if b (each-need b keep-need))
      (if (& (fn-notes f) FAMILY)
        (do (if (kin? (+ n 1) n) (keep-rec (+ n 1))) (if (kin? (- n 1) n) (keep-rec (- n 1))))))))
;; Where records lie in the file as in memory (HOLED), a small block stands in those that nobody asks for. HOLE is where the last one ended.
(def MOST-IN-HOLES 200)
(room HOLE 8)
(def (used? n) (or (= n (made)) (load1 (+ RECORD-USE n) 0)))
;; How many records the file has. Only who can mix its own functions asks for others than those that are values.
(def (records-kept) (rec go (n (made)) (if (or (opens?) (= n (+ FIRST-OWN 1)) (used? (- n 1))) n (go (- n 1)))))
;; Who is of a form or a family reads the notes of those beside it: a block that stands there must not say that it is one.
(def (says-none? data at bytes)
  (rec go (k (& (- 40 at) (- FN 1)))
    (or (>= k bytes) (and (not (& (load4 (+ data k) 0) (| FORM FAMILY))) (go (+ k FN))))))
(def (hole-for data bytes)
  (if (or (not HOLED) (> bytes MOST-IN-HOLES)) 0
    (rec go (at (pointer (load8 HOLE 0)))
      (let (n (rec on (n (number-of-fn at)) (if (used? n) n (on (+ n 1)))))
        (if (<= (+ at bytes) (fn n)) (if (says-none? data at bytes) (do (store8 HOLE 0 (+ at bytes)) at) (go (+ at 8)))
          (= n (made)) 0
          (go (fn (rec on (n n) (if (and (used? n) (!= n (made))) (on (+ n 1)) n)))))))))
;; Those blocks go into SHARED, the records as the file has them.
(rare (holes-filled shared)
  (rec go (i 0)
    (if (< i (load8 SEEN-COUNT 0))
      (let (n (seen-number i) b (reached-block n) to (if (record-needed n) (block-saved (fn n)) (fn (made))))
        (if (< to (fn (made)))
          (rec word (k 0)
            (let (a (- (+ to k) (table)))
              (if (< (+ b 16 k) (block-behind b)) (do (store8 (+ (record-in shared (/ a FN)) (& a (- FN 1))) 0 (load8 (+ b 16 k) 0)) (word (+ k 8)))))))
        (go (+ i 1))))))
(closed (blocks-kept)
  (let (start (take 0))
    (store8 (fn 1) 8 start)
    ;; Prefix saved blocks with the functions whose result depends on the chosen form.
    (rec mark (n FIRST-OWN p start)
      (if (< n (made))
        (let (f (fn n))
          (if (or (fn-rows f) (entry-needed n)) (keep-rec n))
          (mark (+ n 1) (if (asks-form? f) (do (store2 p 0 n) (+ p 2)) p)))
        (do (store2 p 0 0) (take (- (+ p 2) start)))))
    (store8 HOLE 0 (fn FIRST-OWN))
    (rec go (i 0)
      (if (< i (load8 SEEN-COUNT 0))
        (let (n (seen-number i))
          (if (record-needed n)
            (let (b (reached-block n) data (+ b 16) bytes (- (block-behind b) data) hole (hole-for data bytes) to (if hole hole (moved-in data bytes)))
              (store4 (fn n) 44 (+ (- to start) 1))))
          (go (+ i 1)))))))
;; Even headers are negative twice the number skipped or two aligned offsets into
;; the row area (below ROOMS-AT). Facts and code follow as two more 32-bit offsets.
;; Closed records reuse the zero row count for an odd tag, a 28-bit code offset
;; plus one, a flag omitting the default result bounds and one for a function that keeps layouts.
(def HAS-WRITE (<< 1 29))
(def UNBOUNDED (<< 1 30))
(def LAYOUTS-KEPT (<< 1 31))
;; On ARM64 bind the records to the mapped rows on first use.
(rare (open-rows)
  (let (r (fn 1) records (load8 r 24))
    (if records
      (let (from (+ records (load4 r 16)) code (- records (load4 r 20) 1) base (load8 r 32) bytes (- (load8 r 8) base))
        (rec go (src records f (fn FIRST-OWN))
          (if (< src from)
            (let (w (load8 src 0))
              (if (& w 1)
                (let (wide (& w UNBOUNDED) has-w (& w HAS-WRITE) at (>> (& w (- HAS-WRITE 1)) 1) base-sz (if wide 16 32))
                  (if at (store8 f 24 (+ code at)))
                  (store8 f 32 (| (& w 0xffffffff00000000) (if (& w LAYOUTS-KEPT) KEEPS-LAYOUTS 0)))
                  (copy8 (+ f 40) (+ src 8) (if wide 1 3))
                  (if has-w (store8 f 8 (load8 (+ src base-sz) 0)))
                  (if wide (gives-between f LOWEST HIGHEST))
                  (go (+ src (+ base-sz (if has-w 8 0))) (+ f FN)))
                (< w 0) (go (+ src 8) (+ f (* (- 0 w) (/ FN 2))))
                (do (store8 f 0 (+ from (load4 src 0))) (store8 f 8 (+ from (load4 src 4))) (store8 f 16 (+ from (load4 src 8)))
                    (if (load4 src 12) (store8 f 24 (+ code (load4 src 12))))
                    (copy8 (+ f 32) (+ src 16) 4)
                    (go (+ src 48) (+ f FN)))))))
        (free-records records from)
        (store8 MAPPED-ROWS 0 from) (store8 MAPPED-ROWS 8 bytes)
        (store8 r 8 (+ from bytes)) (store8 r 24 0)))))
(def (moved-in from bytes) (let (to (take bytes)) (copy8 to from (>> (+ bytes 7) 3)) to))
;; Only an open image needs record 1. The catch chain at byte 16 belongs to this process.
(def (image-header to)
  (copy8 to (table) (if (load8 RULES 0) 8 11)) (store8 to 16 0)
  (if (load8 RULES 0) (store8 to 32 0)))
;; Page by page: the system keeps what came in one piece in one piece, and then a run loads all of it for one page that it needs.
(rare (out at n) (rec go (at at n n) (if (> n 0) (let (done (sys 1 (load8 FD 0) at (min n PAGE))) (if (<= done 0) (sys 231 1) (go (+ at done) (- n done)))))))

(room LAST-GIVEN 8)    ; list of: next, function, lo, hi
;; ONE WAY to a finished program, for quench, qx and what they build from Lua: from function MAIN on all that is asked for is made, by MAKE, and lies in
;; file NAME. The texts end at GAP. A program with RULES for its objects is closed: they lie from AFTER on, and those from START on may change. Without
;; them it is open: it can still mix, so it takes along the rows that new facts can improve, and the list of its blocks.
(closed (finished name rooms main make gap after start rules)
  (store8 IMAGE-FLOOR 0 after)
  (let (end (take 0))
    (demand main make gap after start rules)
    (if rules (image name rooms main gap after start end)
      (let (after (pages (take 0)) opens (opens?))
        (store8 (fn 0) 8 after) (store8 (fn 1) 0 gap)
        (let (from (take 0) wf (if opens (load8 WRITE-SUMMARY-FN 0) 0))
          (rec half (other 0) (if (and opens (<= other OF-OTHER)) (do (ship-those ASKS other from) (ship-those INWARD other from) (ship-those (- 0 1) other from) (half (+ other OF-OTHER)))))
          (rec go (n FIRST-OWN) (if (< n (made)) (let (f (fn n) r (if opens (reached-block n) 0)) (do (if (and opens (= (load4 f 44) 2)) 0 (and r (asks-form? f)) (ship f) (let (cw (if (and wf r) (call wf f) 0)) (do (gone-rows f) (if (= (& cw 5) 1) (store8 f 8 (| cw (<< 1 63))))))) (go (+ n 1)))))))
        (if opens
          (do (rec go (l (load8 LAST-GIVEN 0)) (if l (do (gives-between (fn (load8 l 8)) (load8 l 16) (load8 l 24)) (go (load8 l 0)))))
              (let (off (load8 (fn 0) 32))
                (if off (rec go (p (+ (table) off))
                          (let (g (load8 p 0)) (if g (do (keep-rec g) (keep-rec (+ g 1)) (keep-rec (+ g 2)) (go (+ p 8))))))))
              (blocks-kept)))
        (image name rooms main gap after (take 0) (take 0))))))
(rare (own-clear n) (let (p (own n)) (do (clear-bytes p n) p)))

;; Startup consumed the prefix of the first record page. Keep the page containing the first row.
(rare (free-records records from)
  (let (start (& records (- 0 PAGE)) end (& from (- 0 PAGE)))
    (if (< start end) (sys 11 start (- end start)))))
