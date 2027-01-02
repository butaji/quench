(use "core/write.qc")
(room FD 8)
(def (open-output path) (store8 FD 0 (sys 2 path 577 420)) (load8 FD 0))
(room OPEN-ROWS-FN 8)
(def (opens?) (let (n (load8 OPEN-ROWS-FN 0)) (and n (reached-block n))))
;; A function can need an entry at startup (bit 0), a record for later specialization (bit 1), or both. CALLED-ONLY: who mixes calls it, and no program takes it along.
(room RECORD-USE 65536)
(def CALLED-ONLY 4)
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
(def (gone-rows f) (do (store8 f 0 0) (store8 f 8 0) (store8 f 16 0) (store4 f 32 (& (load4 f 32) (| PURE-ALLOC STARTS-FREE ELDEST)))))
;; finish packs rows, constants and facts together. Move the whole span once.
(def (moved-by f delta)
  (store8 f 0 (+ (fn-rows f) delta)) (store8 f 8 (+ (fn-constants f) delta)) (store8 f 16 (+ (fn-facts f) delta)))
;; What goes into an open program of a function that it can open: what qx mixed from the rows, and the facts of the parameters.
(def (ship f)
  (if (not (load1 (+ HAS-STEPS (number-of-fn f)) 0)) (wrong "a function can be opened that qx has not mixed\n"))
  (let (told (load8 (fn-rows f) -8) ranges (* 16 (fn-params f)) facts (+ ranges (moved-in (param-range f 0) (+ ranges (* FACT (max 1 (fn-params f)))))))
    (store8 f 8 (moved-in (- (fn-rows f) 8 told) told)) (store8 f 16 facts)))
;; What mix opens for a user program lies together: each function that asks for facts, then all that it calls, then what is ours alone. The rest is opened
;; only for a finished program. ONCE does something with a function, and says 0 if it did so before.
(def (each-with n once)
  (let (f (fn n))
    (if (and (= (load4 f 44) 2) (record-needed n) (call once n))
      (rec go (i 0) (if (< i (fn-count f)) (let (g (callee (row-at (fn-rows f) i))) (do (if (and g (or (not (rare g)) (opens-seldom? g))) (each-with g once)) (go (+ i 1)))))))))
(def (each-flagged flag other once)
  (rec go (n FIRST-OWN) (if (< n (made)) (do (if (and (& (load4 (fn n) 32) flag) (= (& (load4 (fn n) 32) OF-OTHER) other)) (each-with n once)) (go (+ n 1))))))
(rare (each-open once)
  (rec half (other 0) (if (<= other OF-OTHER) (do (each-flagged ASKS other once) (each-flagged INWARD other once) (each-flagged (- 0 1) other once) (half (+ other OF-OTHER))))))
(room SHIPPED-FROM 8)   ; what lies from here on has been moved
(closed (ship-once n)
  (let (f (fn n)) (if (>= (fn-facts f) (load8 SHIPPED-FROM 0)) 0 (do (ship f) 1))))
;; Where records lie in the file as in memory (HOLED), a small block stands in those that nobody asks for. HOLE is where the last one ended.
(def MOST-IN-HOLES 200)
(room HOLE 8)
(def (used? n) (or (= n (made)) (load1 (+ RECORD-USE n) 0)))
;; A user program gets the numbers from here on: behind are only functions that it can't come across (core/read.qc, number-functions), so nothing else may stand there.
(def (own-end) (if (load8 STEPS-NEXT 0) (load8 STEPS-NEXT 0) (made)))
;; How many records the file has. Nobody asks for one behind those that are values or that a program can take along.
(def (records-kept) (rec go (n (made)) (if (or (= n (+ FIRST-OWN 1)) (used? (- n 1))) n (go (- n 1)))))
;; Who is of a form or a family reads the notes of those beside it: a block that stands there must not say that it is one.
(def (says-none? data at bytes)
  (rec go (k (& (- 40 at) (- FN 1)))
    (or (>= k bytes) (and (not (& (load4 (+ data k) 0) (| FORM FAMILY))) (go (+ k FN))))))
(def (hole-for data bytes)
  (if (or (not HOLED) (> bytes MOST-IN-HOLES)) 0
    (rec go (at (pointer (load8 HOLE 0)))
      (let (n (rec on (n (number-of-fn at)) (if (or (used? n) (= n (own-end)) (>= (fn n) (+ at bytes))) n (on (+ n 1)))))
        (if (<= (+ at bytes) (fn n)) (if (says-none? data at bytes) (do (store8 HOLE 0 (+ at bytes)) at) (go (+ at 8)))
          (>= n (own-end)) 0
          (go (fn (rec on (n n) (if (and (used? n) (!= n (own-end))) (on (+ n 1)) n)))))))))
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
    ;; In front of the blocks stand the functions that ask for a form, 4 bytes each: + 65536 if what they give depends on it.
    (rec mark (n FIRST-OWN p start)
      (if (< n (made))
        (let (f (fn n))
          (mark (+ n 1) (if (and (record-needed n) (or (asks-form? f) (& (load4 f 32) HOLDS-FORM))) (do (store4 p 0 (| n (<< (rec go (l (load8 LAST-GIVEN 0)) (and l (or (= (load8 l 8) n) (go (load8 l 0))))) 16))) (+ p 4)) p)))
        (do (store4 p 0 0) (take (- (+ p 4) start)))))
    (store8 HOLE 0 (fn FIRST-OWN))
    (rec go (i 0)
      (if (< i (load8 SEEN-COUNT 0))
        (let (n (seen-number i))
          (if (record-needed n)
            (let (b (reached-block n) data (+ b 16) bytes (- (block-behind b) data) hole (hole-for data bytes) to (if hole hole (moved-in data bytes)))
              (store4 (fn n) 44 (+ (- to start) 1))))
          (go (+ i 1)))))))
;; Even headers are negative twice the number skipped or two aligned offsets, of words
;; and facts (below ROOMS-AT). That of the code follows behind four bytes of nothing.
;; Closed records reuse the zero row count for an odd tag, a 28-bit code offset
;; plus one, a flag for its effect and one omitting the default result bounds.
(def HAS-WRITE (<< 1 29))
(def UNBOUNDED (<< 1 30))
(def OPEN-CHUNK-SHIFT 4)
(room OPEN-INFO 40)    ; 0: records, 8: from, 16: code, 24: dir, 32: chunks
(def OPEN-CHUNKS (>> (- 65536 FIRST-OWN) OPEN-CHUNK-SHIFT))
(def CHUNK-MAP (>> (+ OPEN-CHUNKS 7) 3))
(room CHUNKS-OPEN CHUNK-MAP)
(rare (open-chunk c)
  (let (byte (>> c 3) bit (<< 1 (& c 7)))
    (store1 CHUNKS-OPEN byte (| (load1 CHUNKS-OPEN byte) bit)))
  (let (records (load8 OPEN-INFO 0) from (load8 OPEN-INFO 8) code (load8 OPEN-INFO 16) dir (load8 OPEN-INFO 24)
        end (+ records (load4 dir (<< (+ c 1) 2))))
    (rec go (src (+ records (load4 dir (<< c 2))) f (fn (+ FIRST-OWN (<< c OPEN-CHUNK-SHIFT))))
      (if (< src end)
        (let (w (load8 src 0))
          (if (& w 1)
            (let (wide (& w UNBOUNDED) has-w (& w HAS-WRITE) at (>> (& w (- HAS-WRITE 1)) 1) base-sz (if wide 16 32))
              (if at (store8 f 24 (+ code at)))
              (store8 f 32 (& w 0xffffffff00000000))
              (copy8 (+ f 40) (+ src 8) (if wide 1 3))
              (if has-w (store8 f 8 (load8 (+ src base-sz) 0)))
              (if wide (gives-between f LOWEST HIGHEST))
              (go (+ src (+ base-sz (if has-w 8 0))) (+ f FN)))
            (< w 0) (go (+ src 8) (+ f (* (- 0 w) (/ FN 2))))
            (do (store8 f 0 WITH-QX) (store8 f 8 (+ from (load4 src 0))) (store8 f 16 (+ from (load4 src 4)))
                (if (load4 src 12) (store8 f 24 (+ code (load4 src 12))))
                (copy8 (+ f 32) (+ src 16) 4)
                (go (+ src 48) (+ f FN)))))))))
(def (ensure-fn-num n)
  (let (chunks (load8 OPEN-INFO 32) rel (- n FIRST-OWN))
    (if (and chunks (u< rel (<< chunks OPEN-CHUNK-SHIFT)))
      (let (c (>> rel OPEN-CHUNK-SHIFT))
        (if (= (& (load1 CHUNKS-OPEN (>> c 3)) (<< 1 (& c 7))) 0)
          (open-chunk c))))))
(def (ensure-fn-ptr f) (ensure-fn-num (/ (- f (fn 0)) FN)))
;; On ARM64 bind the records directory to what the file keeps of the functions on first use; chunks unpack lazily.
;; `steps-within` is named here because qx reads only what is named, and mixes it with each function of the interpreter.
(rare (open-rows)
  (let (r (fn 1) records (load8 r 24))
    (if records
      (let (from (+ records (load4 r 16)) code (- records (load4 r 20) 1) base (load8 r 32) bytes (- (load8 r 8) base))
        (store8 OPEN-INFO 0 records) (store8 OPEN-INFO 8 from) (store8 OPEN-INFO 16 code)
        (store8 OPEN-INFO 24 (+ records (load4 from -4))) (store8 OPEN-INFO 32 (load4 from -8))
        (clear-bytes CHUNKS-OPEN CHUNK-MAP)
        (store8 MAPPED-ROWS 0 from) (store8 MAPPED-ROWS 8 bytes)
        (store8 r 8 (+ from bytes)) (store8 r 24 0))
      (fn steps-within))))
(rare (open-all-rows)
  (open-rows)
  (let (chunks (load8 OPEN-INFO 32))
    (if chunks
      (do (rec go (c 0)
            (if (< c chunks)
              (do (if (= (& (load1 CHUNKS-OPEN (>> c 3)) (<< 1 (& c 7))) 0) (open-chunk c))
                  (go (+ c 1)))))
          (free-records (load8 OPEN-INFO 0) (load8 OPEN-INFO 8))
          (store8 OPEN-INFO 32 0)))))
(def (moved-in from bytes) (let (to (take bytes)) (copy8 to from (>> (+ bytes 7) 3)) to))
;; Only an open image needs record 1. The catch chain at byte 16 belongs to this process.
(def (image-header to)
  (copy8 to (table) (if (load8 RULES 0) 8 11)) (store8 to 16 0) (if (not (load8 RULES 0)) (store8 to 0 (own-end)))
  (if (load8 RULES 0) (store8 to 32 0)))
;; Page by page: the system keeps what came in one piece in one piece, and then a run loads all of it for one page that it needs.
(rare (out at n) (rec go (at at n n) (if (> n 0) (let (done (sys 1 (load8 FD 0) at (min n PAGE))) (if (<= done 0) (sys 231 1) (go (+ at done) (- n done)))))))

(room LAST-GIVEN 8)    ; list of: next, function, lo, hi, notes
;; Functions that call each other were mixed without knowing what the other one changes, as that it may change anything. Now that all is mixed: none of them changes
;; anything but what its rows say, as long as the same is said of those that it calls. What is left when nothing more changes holds for all of them at once.
(room TOLD-AT (* 8 65536))     ; where it stands for the mix in the program itself
(rare (effects-settled)
  (rec go (n FIRST-OWN) (if (< n (made)) (do (if (and (fn-rows (fn n)) (= (load8 (effect-at n) 0) 0)) (do (store8 (effect-at n) 0 NO-EFFECT) (store1 (+ UNSETTLED n) 0 1))) (go (+ n 1)))))
  (rec again ()
    (if (rec go (n FIRST-OWN more 0)
          (if (= n (made)) more
            (let (w (if (load1 (+ UNSETTLED n) 0) (effect-in (fn n)) 0) new (and (load1 (+ UNSETTLED n) 0) (!= w (load8 (effect-at n) 0))))
              (do (if new (do (store8 (effect-at n) 0 w) (if (= w 0) (store1 (+ UNSETTLED n) 0 0)))) (go (+ n 1) (or new more))))))
      (again)))
  (rec go (n FIRST-OWN) (if (< n (made)) (do (let (at (load8 (nth TOLD-AT n) 0)) (if at (store8 at 8 (load8 (effect-at n) 0)))) (go (+ n 1))))))
(room UNSETTLED 65536)
;; ONE WAY to a finished program, for quench, qx and what they build from Lua: from function MAIN on all that is asked for is made, by MAKE, and lies in
;; file NAME. The texts end at GAP. A program with RULES for its objects is closed: they lie from AFTER on, and those from START on may change. Without
;; them it is open: it can still mix, so it takes along what qx mixed from the rows that new facts can improve, and the list of its blocks.
(closed (finished name rooms main make gap after start rules)
  (store8 IMAGE-FLOOR 0 after)
  (let (end (take 0))
    (demand main make gap after start rules)
    (if (and (not rules) (opens?)) (effects-settled))
    (if rules (image name rooms main gap after start end)
      (let (after (whole-around (take 0)) opens (opens?))
        (store8 (fn 0) 8 after) (store8 (fn 1) 0 (if (load8 CUTS 0) (load8 CUTS 8) gap))
        (fill-cold-rooms)
        (let (from (take 0))
          (if opens (do (programs-reach) (store8 SHIPPED-FROM 0 (int from)) (each-open ship-once)))
          (rec go (n FIRST-OWN) (if (< n (made)) (let (f (fn n) r (if opens (reached-block n) 0)) (do (if (and opens (record-needed n) (= (load4 f 44) 2)) 0 (and r (record-needed n) (asks-form? f)) (ship f) (do (gone-rows f) (if r (store8 f 8 (load8 (effect-at n) 0))))) (go (+ n 1)))))))
        (if opens
          (do (rec go (l (load8 LAST-GIVEN 0)) (if l (do (gives-between (fn (load8 l 8)) (load8 l 16) (load8 l 24)) (gives-what (fn (load8 l 8)) (load8 l 32)) (go (load8 l 0)))))
              (blocks-kept)
              (rec go (n FIRST-OWN) (if (< n (made)) (do (if (fn-rows (fn n)) (store8 (fn n) 0 WITH-QX)) (go (+ n 1)))))))
        (rec go (n FIRST-OWN) (if (< n (made)) (if (> (fn-rows (fn n)) WITH-QX) (wrong "rows of the interpreter are left in an open program\n") (go (+ n 1)))))
        (image name rooms main gap after (take 0) (take 0))))))
(rare (own-clear n) (let (p (own n)) (do (clear-bytes p n) p)))

;; Startup consumed the prefix of the first record page. Keep the page containing the first row.
(rare (free-records records from)
  (let (start (& records (- 0 PAGE)) end (& from (- 0 PAGE)))
    (if (< start end) (sys 11 start (- end start)))))
