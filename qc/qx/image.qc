;; THE FILE of a finished program: a header, then its memory exactly as it lies at its addresses. So loading is mapping, and nothing is set up at
;; the start: a page comes from the file when it is first used.
(use "qx/shared.qc")

(def PAGE 4096)
(def (pages n) (& (+ n (- PAGE 1)) (- 0 PAGE)))
(room HEAD PAGE)
;; `bytes` of the file from place `lies` on will be seen at address `to`, and zeros behind them up to `size`. What goes on where the segment
;; before ends belongs to it.
(def (lies-in-file lies bytes to size rights)
  (let (n (load2 HEAD 56) last (+ HEAD 8 (* 56 n)))
    (if (and n (= (+ (load8 last 8) (load8 last 32)) lies) (= (+ (load8 last 16) (load8 last 32)) to) (= (load4 last 4) rights))
        (do (store8 last 32 (+ (load8 last 32) bytes)) (store8 last 40 (+ (load8 last 40) size)))
      (let (p (+ last 56))
        (store2 HEAD 56 (+ n 1))
        (store4 p 0 1) (store4 p 4 rights) (store8 p 8 lies) (store8 p 16 to) (store8 p 24 to) (store8 p 32 bytes) (store8 p 40 size) (store8 p 48 PAGE)))))
;; The table without its empty pages. Two pages whose functions lie at different places share one page of the file: nobody asks for the others.
;; Not in an open program: its mix looks through all records.
(def (every-word p q f) (rec go (i 0) (or (= i PAGE) (and (call f (+ p i) (+ q i)) (go (+ i 8))))))
(def (may-share p q) (or (= (load8 p 0) 0) (= (load8 q 0) 0) (= (load8 p 0) (load8 q 0))))
(def (zero-word p q) (= (load8 p 0) 0))
(def (put-in p q) (do (if (load8 p 0) (store8 q 0 (load8 p 0))) 1))
(def (own-clear n) (let (p (own n)) (do (clear-bytes p n) p)))
(room PAGE-PLACE 4096)      ; for each page of the table: where in the file it lies, behind LIES
(def (table-segments records size lies shared)
  (rec go (i 0 n 0)
    (if (= i size) n
      (let (p (+ records i) at (rec fit (k 0) (if (or (= k n) (and (load8 RULES 0) (every-word p (+ shared k) may-share))) k (fit (+ k PAGE)))) end (+ i PAGE))
        (if (and (< end size) (every-word p p zero-word)) (go end n)
          (do (if (= at n) (clear-bytes (+ shared at) PAGE)) (every-word p (+ shared at) put-in)
              (store4 (+ PAGE-PLACE (>> i 10)) 0 at)
              (lies-in-file (+ lies at) PAGE (+ (table) i) (if (= end size) (- TABLE i) PAGE) 7)
              (go end (max n (+ at PAGE)))))))))
(def (record-in shared n) (let (i (* FN n)) (+ shared (load4 (+ PAGE-PLACE (& (>> i 10) -4)) 0) (& i (- PAGE 1)))))
;; WHAT THE PROGRAM REACHES, from its first function on: only that goes into the file, one behind the other. Functions, texts and objects are followed
;; by the same walk: a block says which of them it needs, and an object which others it leads to.
;; A program that can still mix is open: its rows may name any text, so all texts stay, where they are.
(room PLACES (* 8 65536))  ; where the code of each function that is reached will lie
;; The file's memory in lines of 16 bytes. The free ones of the head and of the table are filled first.
(room FREE-LINES (<< 1 20))
(room FREE-FROM 8)         ; all from here on is free
(def (free-line at) (+ FREE-LINES (>> (- at (behind-table)) 4)))
(def (room-in-file bytes bad)
  (let (n (>> (+ bytes 15) 4) free (load8 FREE-FROM 0) end (free-line free))
    (rec go (p FREE-LINES k 0)
      (if (= k n) (do (clear-bytes (- p n) n) (+ (behind-table) (<< (- p n FREE-LINES) 4)))
        (>= p end) (let (at (whole-loops bad free)) (do (rec skip (q p) (if (< q (free-line at)) (do (store1 q 0 1) (skip (+ q 1))))) (store8 FREE-FROM 0 (+ at (<< n 4))) at))
        (go (+ p 1) (if (and (load1 p 0) (or k (not (splits? bad (<< (- p FREE-LINES) 4))))) (+ k 1) 0))))))
(def (lies-at n) (load8 (+ PLACES (* 8 n)) 0))
(def (block-behind b) (+ b BLOCK (* 8 (load4 b 20))))
(def (block-of code) (rec go (b BLOCKS) (if (= b (block-end)) (wrong "code without a block\n") (= (load8 b 0) code) b (go (block-behind b)))))
;; Texts and objects. For each word of the memory behind the table 4 bytes: where the one that it lies in begins, + 1; and for the first word of each
;; where that will lie, 1 as long as it is only known to be reached. RULES: what the language says of its objects.
(room ITEMS (<< 1 24))
(room GOES (<< 1 24))
(room RULES 8)
(def SIZE-OF 0) (def FAR 1) (def LEADS-TO 2) (def ALL-SEEN 3) (def MOVED-TO 4)
(def (ask-rules what p to) (call (load8 RULES 0) what p to))
(def (behind-table) (+ (table) TABLE))
(def (word-map map a) (+ map (& (>> (- a (behind-table)) 1) -4)))
(def (item-at a) (let (n (if (u< (- a (behind-table)) (<< 1 25)) (load4 (word-map ITEMS a) 0) 0)) (if n (+ (behind-table) (* 8 (- n 1))) 0)))
(def (place-now p) (load4 (word-map GOES p) 0))
(def (items-in from to size)
  (rec go (p from)
    (if (< p to)
      (let (next (+ p (call size p)))
        (do (rec each (q p) (if (< q next) (do (store4 (word-map ITEMS q) 0 (+ (>> (- p (behind-table)) 3) 1)) (each (+ q 8))))) (go next))))))
(def (text-bytes p) (& (+ (load8 p 0) 16) -8))
(def (object-bytes p) (ask-rules SIZE-OF p 0))
(def (visit-item a) (let (p (item-at a)) (if (and p (= (place-now p) 0)) (do (store4 (word-map GOES p) 0 1) (ask-rules LEADS-TO p 0)))))
(def (moved-to a) (let (p (item-at a)) (if p (+ (behind-table) (place-now p) (- a p)) a)))
;; Those from FROM to TO that are reached get their places, one directly behind the other. Gives the end.
(def (each-item from to size f x) (rec go (p from x x) (if (< p to) (go (+ p (call size p)) (if (place-now p) (call f p (call size p) x) x)) x)))
(def (sum-item p n x) (+ x n))
(def (place-item p n x) (do (store4 (word-map GOES p) 0 (- x (behind-table))) (+ x n)))
(def (place-items from to size) (each-item from to size place-item (room-in-file (each-item from to size sum-item 0) 0)))
(def (put-text-item p n d) (do (copy8 (+ (moved-to p) d) p (>> n 3)) d))
(def (put-object p n d) (do (copy8 (+ (moved-to p) d) p (>> n 3)) (ask-rules MOVED-TO p (+ (moved-to p) d)) d))
(room SEEN-BLOCKS (* 4 65536))  ; in the order of their first call
(room SEEN-COUNT 8)
;; MAKE gives a function its code, when it is first asked for: so mix and the printer work only for what the program reaches.
(room MAKE 8)
(def (visit n)
  (if (not (lies-at n)) (do (call (load8 MAKE 0) n) (if (fn-code (fn n)) (visit-code n)))))
(def (visit-code n)
    (let (b (block-of (fn-code (fn n)))
          new (= (load8 b 8) 0))
      (if new (do (store8 b 8 1) (store4 (+ SEEN-BLOCKS (* 4 (load8 SEEN-COUNT 0))) 0 n) (store8 SEEN-COUNT 0 (+ (load8 SEEN-COUNT 0) 1))))
      (store8 (+ PLACES (* 8 n)) 0 b)
      (if new (each-need b visit-need))
      (if (and (not (load8 RULES 0)) (open-block (fn n))) (visit-rows (fn n) 0))))
;; What a program that can still mix makes of the rows calls what they call.
(def (visit-rows f i) (if (< i (fn-count f)) (let (g (callee (row-at (fn-rows f) i))) (do (if g (visit g)) (visit-rows f (+ i 1))))))
(def (place-code)
  (rec go (i 0)
    (if (< i (load8 SEEN-COUNT 0))
      (let (b (lies-at (load4 (+ SEEN-BLOCKS (* 4 i)) 0))) (do (store8 b 8 (room-in-file (block-bytes b) (>> (load4 b 16) 24))) (go (+ i 1))))))
  (rec go (n FIRST-OWN) (if (< n (made)) (do (if (lies-at n) (store8 (+ PLACES (* 8 n)) 0 (load8 (lies-at n) 8))) (go (+ n 1))))))
(def (visit-kin n) (if (and (< n (made)) (& (fn-notes (fn n)) FAMILY)) (visit-value n)))
(def (each-need b f)
  (rec go (p (+ b BLOCK)) (if (< p (block-behind b)) (do (call f (need-kind p) (load4 p 4)) (go (+ p 8))))))
;; A number from which others of its family may be worked out needs them all.
(def (visit-value n)
  (if (not (load1 (+ AS-VALUE n) 0))
    (do (store1 (+ AS-VALUE n) 0 1) (visit n) (if (& (fn-notes (fn n)) FAMILY) (do (visit-kin (+ n 1)) (visit-kin (- n 1)))))))
(def (visit-need kind to) (case kind TO-VALUE (visit-value to) TO-FUNCTION (visit to) (if (load8 RULES 0) (ask-rules FAR (+ (table) to) 0) 0)))
;; The list of blocks that goes with the program names their new places.
(def (ship-blocks)
  (let (to (load8 (fn 1) 8))
    (if to
      (do (copy8 to BLOCKS (>> (load8 BLOCKS-SIZE 0) 3))
          (rec go (b BLOCKS)
            (if (< b (block-end)) (do (store8 (+ to (- b BLOCKS)) 0 (load8 b 8)) (store8 (+ to (- b BLOCKS)) 8 0) (go (block-behind b)))))))))
;; The code at its new place, seen D bytes further on while it is written.
(def (moved-block b d)
  (let (at (+ (load8 b 8) d))
    (copy at (load8 b 0) (block-bytes b))
    (rec go (p (+ b BLOCK))
      (if (< p (block-behind b))
        (let (to (load4 p 4) from (+ at (need-at p)))
          (case (need-kind p) TO-ADDRESS (reach from (+ d (- (moved-to (+ (table) to)) (need-behind p)))) TO-FUNCTION (reach from (+ d (lies-at to)))
            TO-WHOLE (store8 from 0 (+ (load8 from 0) (- (moved-to (+ (table) to)) (+ (table) to)))) 0)
          (go (+ p 8)))))))

;; Makes all that function MAIN leads to. RULES: what the language says of its objects, which lie from AFTER on, and
;; START of those that change; 0 for an open program: its rows may name any text, and its
;; mix may be given each function that is a value somewhere and call the three of each form.
(def (demand main make gap after start rules)
  (store8 MAKE 0 make)
  (store8 RULES 0 rules)
  (if rules (do (items-in (behind-table) gap text-bytes) (items-in after (take 0) object-bytes)))
  (visit main)
  (if rules (ask-rules ALL-SEEN start 0) (rec go (n FIRST-OWN) (if (< n (made)) (do (if (or (part? n) (& (fn-notes (fn n)) VALUE)) (visit-value n)) (go (+ n 1)))))))

;; Writes the program to file NAME, a text that ends in 0. ROOMS is the size of its rooms, MAIN the function that it starts with: it gets the
;; address where Linux put the count of arguments, and what it gives is the exit status. Its memory is that up to GAP, the texts, and that from AFTER
;; to END: the rows and blocks of an open program, the objects of a closed one, and those from START on are the ones that it changes.
(def (image name rooms main gap after start end)
  (let (at (table) open (= (load8 RULES 0) 0) memory (behind-table) size (pages (* FN (made))) records (if open at (own-clear size)) shared (own size)
        first (pages (- gap memory)) rest (- (pages end) after) base (if open (- at PAGE) memory))
    (if (not open) (do (copy8 records at (/ (* 2 FN) 8)) (rec go (n FIRST-OWN) (if (< n (made)) (do (if (load1 (+ AS-VALUE n) 0) (let (f (+ records (* FN n))) (do (store8 f 24 n) (store4 f 40 (fn-notes (fn n)))))) (go (+ n 1)))))))
    (store2 HEAD 56 0)
    (if open (lies-in-file 0 PAGE base PAGE 5))
    (let (table-bytes (table-segments records size PAGE shared) code (+ after rest)
          start-at (+ 64 (* 56 (+ (load2 HEAD 56) (if open 5 3)))) entry (+ base start-at) stub (+ HEAD start-at) head-bytes (+ start-at 40))   ; behind the names of all segments
      (store8 FREE-FROM 0 (if open code (+ memory PAGE table-bytes)))
      (if (not open)
        (do (rec go (i (>> (+ head-bytes 15) 4)) (if (< (<< i 4) (+ PAGE table-bytes)) (do (let (f (+ shared (- (& (<< i 4) (- 0 FN)) PAGE))) (store1 (+ FREE-LINES i) 0 (or (< (<< i 4) PAGE) (= (| (load8 f 0) (load8 f 24)) 0)))) (go (+ i 1)))))
            (store8 shared 48 (place-items start end object-bytes)) (store8 shared 56 (moved-to start)) (place-items memory gap text-bytes) (place-items after start object-bytes)))
      (place-code)
      (ship-blocks)
      (rec go (n FIRST-OWN) (if (< n (made)) (do (if (or open (load1 (+ AS-VALUE n) 0)) (store8 (record-in shared n) 24 (lies-at n))) (go (+ n 1)))))
      (let (from (if open code memory) bytes (- (load8 FREE-FROM 0) from) text (own-clear bytes) d (- text from))
        (rec go (b BLOCKS) (if (< b (block-end)) (do (if (load8 b 8) (moved-block b d)) (go (block-behind b)))))
        (store8 shared 8 (pages (load8 FREE-FROM 0)))
        (store8 shared 40 rooms)
        (store8 HEAD 0 0x00010102464c457f)
        (store2 HEAD 16 2) (store2 HEAD 18 62) (store4 HEAD 20 1) (store8 HEAD 24 entry) (store8 HEAD 32 64)
        (store2 HEAD 52 64) (store2 HEAD 54 56)
        (store2 stub 0 0xbf49) (store8 stub 2 (+ at VALUES-AT))                  ; mov r15, stack of values
        (store2 stub 10 0xbe49) (store8 stub 12 (load8 (fn 0) 24))                ; mov r14, the constant that is kept
        (store4 stub 20 0xe8e78948)                                                ; mov rdi, rsp; call main
        (store4 stub 24 (- (lies-at main) (+ entry 28)))
        (store8 stub 28 0x0f000000e7b8c789) (store1 stub 36 5)                     ; mov edi, eax; mov eax, 231; syscall
        (if open (do (lies-in-file (+ PAGE table-bytes) first memory first 7) (lies-in-file (+ PAGE table-bytes first) rest after rest 7)))
        (lies-in-file (if open (+ PAGE table-bytes first rest) 0) bytes from (- (+ at ROOMS-AT) from) 7)
        (lies-in-file 0 0 (+ at ROOMS-AT) (max rooms PAGE) 6)
        (lies-in-file 0 0 (+ at VALUES-AT) ROOMS-AT 6)
        (store8 FD 0 (sys 2 (+ name 8) 577 0x1ed))
        (if open (do (out HEAD PAGE) (out shared table-bytes) (out memory first) (out after rest))
          (do (each-item memory gap text-bytes put-text-item d) (each-item after end object-bytes put-object d)
              (copy8 text HEAD (>> head-bytes 3)) (rec go (i 0) (if (< i table-bytes) (do (every-word (+ shared i) (+ text PAGE i) put-in) (go (+ i PAGE)))))))
        (out text bytes)))))
