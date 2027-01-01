;; THE FILE of a finished program: a header, then its memory exactly as it lies at its addresses. So loading is mapping, and nothing is set up at
;; the start: a page comes from the file when it is first used.
(use "qx/lines.qc")

(room HEAD (<< 1 15))
;; `bytes` of the file from place `lies` on will be seen at address `to`, and zeros behind them up to `size`. What goes on where the segment
;; before ends belongs to it.
(def (lies-in-file lies bytes to size rights)
  (let (n (load2 HEAD 56) last (+ HEAD 8 (* 56 n)))
    (if (and n (= (+ (load8 last 8) (load8 last 32)) lies) (= (+ (load8 last 16) (load8 last 32)) to) (= (load4 last 4) rights))
        (do (store8 last 32 (+ (load8 last 32) bytes)) (store8 last 40 (+ (load8 last 40) size)))
      (let (p (+ last 56))
        (store2 HEAD 56 (+ n 1))
        (store4 p 0 1) (store4 p 4 rights) (store8 p 8 lies) (store8 p 16 to) (store8 p 24 to) (store8 p 32 bytes) (store8 p 40 size) (store8 p 48 PAGE)))))
;; An open program's mix looks through all records: they keep their pages, behind the page of the first two. Our own numbers begin at OWN-RECORDS.
(def OWN-RECORDS (& (* FN FIRST-OWN) (- 0 PAGE)))
(def (open-table records size shared)
  (do (copy8 shared records (/ PAGE 8)) (copy8 (+ shared PAGE) (+ records OWN-RECORDS) (>> (- size OWN-RECORDS) 3))
      (rec go (i OWN-RECORDS) (if (< i size) (do (store4 (+ PAGE-PLACE (>> i 10)) 0 (- (+ i PAGE) OWN-RECORDS)) (go (+ i PAGE)))))
      (- (+ size PAGE) OWN-RECORDS)))
(def (table-in-file size)
  (do (lies-in-file PAGE PAGE (table) PAGE 6) (lies-in-file (* 2 PAGE) (- size OWN-RECORDS) (+ (table) OWN-RECORDS) (- size OWN-RECORDS) 6) (lies-in-file 0 0 (+ (table) size) (- TABLE size) 6)))
;; Where the program begins: a few bytes beside what every run comes to first.
(room START-AT 8)
(def (start-placed) (if (not (load8 START-AT 0)) (store8 START-AT 0 (room-in-file 48 0))))
;; A page that is read brings up to 64 KB around it, as far as one mapping goes, and a run of an open program needs little of each. So what every run reads is mapped
;; in PIECES, and two that lie side by side there change places in the file, else Linux makes one of them again. As many as one page of headers can name
;; (older Linux reads no more). What only a run that compiles reads, the rows from ROWS on and the code at FAR, it parts itself (rt/heap.qc).
(def MOST-PIECES (/ (- PAGE 64) 56))
(room PIECES (* 56 MOST-PIECES))
(room PIECES-LEFT 8)       ; how many more there can be
(def (piece q p from to lies)
  (let (at (+ (load8 p 16) from) bytes (- to from))
    (copy8 q p 7) (store8 q 8 lies) (store8 q 16 at) (store8 q 24 at) (store8 q 32 bytes) (store8 q 40 bytes) (+ q 56)))
(def (also to p n) (do (copy8 to p (>> n 3)) (+ to n)))
(def (piece-left) (let (n (- (load8 PIECES-LEFT 0) 1)) (and (>= n 0) (do (store8 PIECES-LEFT 0 n) 1))))
(def (piece-end at i end) (let (to (- (& (+ at i PIECE) (- 0 PIECE)) at)) (if (and (< to end) (piece-left)) to end)))
(def (in-pieces file bytes rows far)
  (let (whole (own bytes))
    (copy8 whole file (>> bytes 3)) (store8 PIECES-LEFT 0 (- MOST-PIECES (load2 HEAD 56)))
    (rec each (p (+ HEAD 64) left (load2 HEAD 56) q PIECES)
      (if left
        (let (lies (load8 p 8) at (load8 p 16) end (load8 p 32))
          (each (+ p 56) (- left 1)
            (if (or (<= end PIECE) (= at rows) (= at far)) (do (copy8 q p 7) (+ q 56))
              (rec go (i 0 q q)
                (if (>= i end) q
                  (let (mid (piece-end at i end) to (if (= mid end) end (piece-end at mid end)) first (+ lies i))
                    (copy8 (+ whole first) (+ file lies mid) (>> (- to mid) 3)) (copy8 (+ whole first (- to mid)) (+ file first) (>> (- mid i) 3))
                    (go to (if (= mid to) (piece q p i mid first) (piece (piece q p i mid (+ first (- to mid))) p mid to first)))))))))
        (let (n (- q PIECES)) (do (store2 whole 56 (/ n 56)) (copy8 (+ whole 64) PIECES (>> n 3)) (out whole bytes)))))))
;; Writes the program to file NAME, a text that ends in 0. ROOMS is the size of its rooms, MAIN the function that it starts with: it gets the
;; address where Linux put the count of arguments, and what it gives is the exit status. Its memory is that up to GAP, the texts, and that from AFTER
;; to END: the rows and blocks of an open program, the objects of a closed one, and those from START on are the ones that it changes.
(def (image name rooms main gap after start end)
  (let (at (table) open (= (load8 RULES 0) 0) memory (behind-table) size (pages (* FN (if open (records-kept) (made)))) records (if open at (own-clear size)) shared (own size)
        first (pages (- gap memory)) rest (- (pages end) after))
    (if (not open) (records-named records))
    (store2 HEAD 56 0)
    (if open (lies-in-file 0 PAGE (- at PAGE) PAGE 6))
    (let (table-bytes (if open (do (table-in-file size) (open-table records size shared)) (table-segments records size PAGE shared)) from (if open (+ after rest) memory) lies (if open (+ PAGE table-bytes first rest) 0)
          head-bytes (+ 64 (* 56 (+ (load2 HEAD 56) 5))))   ; the names of all segments
      (store8 FREE-FROM 0 (if open from (+ memory PAGE table-bytes))) (store8 FREE-START 0 FREE-LINES)
      (if (not open)
        ;; The second record says where the code lies that the system may have back (rt/heap.qc): nothing else goes there.
        (do (store8 (+ shared FN) 0 1) (lines-freed shared head-bytes table-bytes) (all-placed shared memory gap after start end)))
      ;; CODE STANDS APART: it can't be written, and what can be written never runs. The page where a finished program's data ends holds its first code
      ;; too, but in memory it is there twice, at two addresses.
      (let (data (- (load8 FREE-FROM 0) from) code (+ (load8 FREE-FROM 0) (if open 0 PAGE)) entry (do (store8 FREE-FROM 0 code) (holes-left) (place-code) (load8 START-AT 0)))
      (codes-told shared)
      (let (size (if open (pages (- (load8 FREE-FROM 0) code)) (- (load8 FREE-FROM 0) code)) free (pages (load8 FREE-FROM 0)) text (own-clear (+ data size)) d (- text from) to-code (- (+ text data) code) stub (+ entry to-code))
        (put-code to-code)
        (store8 shared 8 free)
        (store8 shared 40 rooms)
        (store8 HEAD 0 0x00010102464c457f)
        (store2 HEAD 16 2) (store2 HEAD 18 62) (store4 HEAD 20 1) (store8 HEAD 24 entry) (store8 HEAD 32 64)
        (store2 HEAD 52 64) (store2 HEAD 54 56)
        (store2 stub 0 0xbf49) (store8 stub 2 (+ at VALUES-AT))                  ; mov r15, stack of values
        (store2 stub 10 0xbe49) (store8 stub 12 (kept-constant))                ; mov r14, the constant that is kept
        (store4 stub 20 0x6ef941c4) (store1 stub 24 0xfe)                          ; vmovq xmm15, r14: it is kept there too,
        (store4 stub 25 0x127b41c4) (store1 stub 29 0xff)                          ; vmovddup xmm15, xmm15: for two floats at once
        (store4 stub 30 0xe8e78948)                                                ; mov rdi, rsp; call main
        (store4 stub 34 (- (lies-at main) (+ entry 38)))
        (store8 stub 38 0x0f000000e7b8c789) (store1 stub 46 5)                     ; mov edi, eax; mov eax, 231; syscall
        (if open (do (lies-in-file (+ PAGE table-bytes) first memory first 6) (lies-in-file (+ PAGE table-bytes first) rest after rest 6)))
        (if data (lies-in-file lies data from data 6))
        ;; Only an open program has apart code, a page behind the rest.
        (let (apart (load8 FAR-CODE 0) far (if apart (- (& apart (- 0 PAGE)) code) size) whole (if apart (- far PAGE) size))
          (do
            (if open (do (store8 (+ shared FN) 40 after) (store8 (+ shared FN) 48 (+ code far)) (store8 (+ shared FN) 56 (- size far)) (lies-in-file lies whole code whole 5) (lies-in-file (+ lies whole) (- size far) (+ code far) (- size far) 5))
              (do (store8 (+ shared FN) 48 (pages code)) (store8 (+ shared FN) 56 (& (- (+ code whole) (pages code)) (- 0 PAGE))) (lies-in-file (+ lies data) whole code whole 5)))
            (lies-in-file 0 0 free (- (+ at ROOMS-AT) free) 6)
            (lies-in-file 0 0 (+ at ROOMS-AT) (max rooms PAGE) 6)
            (lies-in-file 0 0 (+ at VALUES-AT) ROOMS-AT 6)
            (store8 FD 0 (sys 2 (+ name 8) 577 0x1ed))
            (if open
              (let (file (own (+ lies size)))
                (in-pieces file (- (also (also (also (also (also (also file HEAD PAGE) shared table-bytes) memory first) after rest) text whole) (+ text far) (- size far)) file) after (+ code far)))
              (do (put-items gap after end d)
                  (copy8 text HEAD (>> head-bytes 3)) (rec go (i 0) (if (< i table-bytes) (do (every-word (+ shared i) (+ text PAGE i) put-in) (go (+ i PAGE)))))
                  (out text (+ data size)))))))))))
