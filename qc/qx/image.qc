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
;; The records of an open program keep their pages, behind the page of the first two. Our own numbers begin at OWN-RECORDS. Nobody reads a record that is not
;; used: it is zero, and the file leaves out the longest piece of pages with nothing in them, from SKIP-FROM to SKIP-TO of the table.
(def OWN-RECORDS (& (* FN FIRST-OWN) (- 0 PAGE)))
(room SKIP-FROM 8) (room SKIP-TO 8)
(rare (leaves-gap size)
  (let (blocks (if (opens?) (- (load8 HOLE 0) (table)) 0))
    (store8 SKIP-FROM 0 size) (store8 SKIP-TO 0 size)
    (rec go (i (pages (max blocks (+ OWN-RECORDS PAGE))) from -1)
      (let (empty (and (< i size) (rec none (n (/ i FN)) (or (= n (/ (+ i PAGE) FN)) (and (not (used? n)) (none (+ n 1))))))
            from (if (and empty (< from 0)) i from))
        (if (and (not empty) (>= from 0) (or (= (load8 SKIP-FROM 0) size) (> (- i from) (- (load8 SKIP-TO 0) (load8 SKIP-FROM 0))))) (do (store8 SKIP-FROM 0 from) (store8 SKIP-TO 0 i)))
        (if (< i size) (go (+ i PAGE) (if empty from -1)))))))
(def (filed-at i) (- (+ i PAGE) OWN-RECORDS (if (>= i (load8 SKIP-TO 0)) (- (load8 SKIP-TO 0) (load8 SKIP-FROM 0)) 0)))
(def (open-table records size shared)
  (do (copy8 shared records (/ PAGE 8))
      (rec go (i OWN-RECORDS)
        (if (< i size)
          (do (if (or (< i (load8 SKIP-FROM 0)) (>= i (load8 SKIP-TO 0)))
                (let (to (filed-at i)) (do (copy8 (+ shared to) (+ records i) (/ PAGE 8)) (store4 (+ PAGE-PLACE (>> i 10)) 0 to))))
              (go (+ i PAGE)))))
      (rec go (n FIRST-OWN) (if (< n (made)) (do (if (not (used? n)) (let (i (* n FN)) (if (or (< i (load8 SKIP-FROM 0)) (>= i (load8 SKIP-TO 0))) (clear-bytes (record-in shared n) FN)))) (go (+ n 1)))))
      (filed-at size)))
(def (table-in-file size)
  (let (from (load8 SKIP-FROM 0) to (load8 SKIP-TO 0) first (- from OWN-RECORDS) gone (- to from))
    (lies-in-file PAGE PAGE (table) SMALL-END 6) (lies-in-file (* 2 PAGE) first (+ (table) OWN-RECORDS) (+ first gone) 6)
    (if (< to size) (lies-in-file (+ (* 2 PAGE) first) (- size to) (+ (table) to) (- size to) 6))
    (lies-in-file 0 0 (+ (table) size) (- TABLE size) 6)))
;; Where the program begins: a few bytes beside what every run comes to first.
(room START-AT 8)
(def (start-placed) (if (not (load8 START-AT 0)) (store8 START-AT 0 (room-in-file 64 0))))
;; Writes the program to file NAME, a text that ends in 0. ROOMS is the size of its rooms, MAIN the function that it starts with: it gets the
;; address where Linux put the count of arguments, and what it gives is the exit status. Its memory is that up to GAP, the texts, and that from AFTER
;; to END: the rows and blocks of an open program, which it can't change, the objects of a closed one, and those from START on are the ones that it changes.
(def (image name rooms main gap after start end)
  (let (at (table) open (= (load8 RULES 0) 0) memory (behind-table) size (pages (* FN (if open (records-kept) (made)))) records (if open at (own-clear size)) shared (own size)
        first (pages (- gap memory)) rest (- (pages end) after))
    (if (not open) (records-named records))
    (store2 HEAD 56 0)
    (if open (lies-in-file 0 PAGE (- at PAGE) PAGE 6))
    (let (table-bytes (if open (do (leaves-gap size) (table-in-file size) (open-table records size shared)) (table-segments records size PAGE shared)) from (if open (+ after rest) memory) lies (if open (+ PAGE table-bytes first rest) 0)
          head-bytes (+ 64 (* 56 (+ (load2 HEAD 56) 5))))   ; the names of all segments
      (start-lines from (if open from (+ memory PAGE table-bytes)))
      (if (not open)
        (do (lines-freed shared head-bytes table-bytes) (all-placed shared memory gap after start end)))
      ;; CODE STANDS APART: it can't be written, and what can be written never runs. The page where a finished program's data ends holds its first code
      ;; too, but in memory it is there twice, at two addresses. That of an open one begins where its first page brings as much behind it as the system gives.
      (let (data (- (load8 FREE-FROM 0) from) code (if open (& (+ (load8 FREE-FROM 0) AROUND -1) (- 0 AROUND)) (+ (load8 FREE-FROM 0) PAGE)) entry (do (store8 FREE-FROM 0 code) (holes-left) (place-code) (load8 START-AT 0)))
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
        (store4 stub 30 0x49f5894d) (store2 stub 34 0xfdd1)                        ; mov r13, r14; sar r13, 1: and its half
        (store4 stub 36 0xe8e78948)                                                ; mov rdi, rsp; call main
        (store4 stub 40 (- (lies-at main) (+ entry 44)))
        (store8 stub 44 0x0f000000e7b8c789) (store1 stub 52 5)                     ; mov edi, eax; mov eax, 231; syscall
        (if open (do (lies-in-file (+ PAGE table-bytes) first memory first 6) (lies-in-file (+ PAGE table-bytes first) rest after rest 4)))
        (if data (lies-in-file lies data from data 6))
        ;; Only an open program has apart code, a page behind the rest.
        (let (apart (load8 FAR-CODE 0) far (if apart (- (& apart (- 0 PAGE)) code) size) whole (if apart (- far PAGE) size))
          (do
            (if open (do (store8 (+ shared FN) 16 (load8 STEPS-CODE 0)) (store8 (+ shared FN) 40 after) (store8 (+ shared FN) 48 (+ code far)) (store4 (+ shared FN) 56 (- size far)) (store4 (+ shared FN) 60 far) (lies-in-file lies whole code whole 5) (lies-in-file (+ lies whole) (- size far) (+ code far) (- size far) 5))
              (do (store8 (+ shared FN) 48 (pages code)) (store8 (+ shared FN) 56 (& (- (+ code whole) (pages code)) (- 0 PAGE))) (lies-in-file (+ lies data) whole code whole 5)))
            (lies-in-file 0 0 free (- (+ at ROOMS-AT) free) 6)
            (lies-in-file 0 0 (+ at ROOMS-AT) (max rooms PAGE) 6)
            (lies-in-file 0 0 (+ at VALUES-AT) ROOMS-AT 6)
            ;; LLVM sources live outside the program arena, in a read-only segment.
            (if (and open (load8 IR-OUT 0))
              (let (p (+ at (<< 1 32)))
                (store8 (+ shared FN) 32 p)
                (lies-in-file (+ lies whole (- size far)) (ir-size) p (ir-size) 4)))
            (store8 FD 0 (sys 2 (+ name 8) 577 0x1ed))
            (if open
              (do (out HEAD PAGE) (out shared table-bytes) (out memory first) (out after rest) (out text whole) (out (+ text far) (- size far)) (if (load8 IR-OUT 0) (out (load8 IR-OUT 0) (ir-size))))
              (do (put-items gap after end d)
                  (copy8 text HEAD (>> head-bytes 3)) (rec go (i 0) (if (< i table-bytes) (do (every-word (+ shared i) (+ text PAGE i) put-in) (go (+ i PAGE)))))
                  (out text (+ data size)))))))))))
