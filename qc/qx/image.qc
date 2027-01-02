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
  (do (copy8 shared records (/ PAGE 8)) (store8 shared 0 (own-end))
      (rec go (i OWN-RECORDS)
        (if (< i size)
          (do (if (or (< i (load8 SKIP-FROM 0)) (>= i (load8 SKIP-TO 0)))
                (let (to (filed-at i)) (do (copy8 (+ shared to) (+ records i) (/ PAGE 8)) (store4 (+ PAGE-PLACE (>> i 10)) 0 to))))
              (go (+ i PAGE)))))
      (rec go (n FIRST-OWN) (if (< n (min (made) (/ size FN))) (do (if (not (used? n)) (let (i (* n FN)) (if (or (< i (load8 SKIP-FROM 0)) (>= i (load8 SKIP-TO 0))) (clear-bytes (record-in shared n) FN)))) (go (+ n 1)))))
      (filed-at size)))
(def (table-in-file size)
  (let (from (load8 SKIP-FROM 0) to (load8 SKIP-TO 0) first (- from OWN-RECORDS) gone (- to from))
    (lies-in-file PAGE PAGE (table) SMALL-END 6) (lies-in-file (* 2 PAGE) first (+ (table) OWN-RECORDS) (+ first gone) 6)
    (if (< to size) (lies-in-file (+ (* 2 PAGE) first) (- size to) (+ (table) to) (- size to) 6))
    (lies-in-file 0 0 (+ (table) size) (- TABLE size) 6)))
;; Linux brings along up to 15 pages of a segment with each that is read, but none of another one. So where the objects of a language begin (CUTS, core/read.qc) an empty
;; page of the file stands between: two pieces that go on in the file too would be one segment again. F gets each piece: its place in the file, bytes, address, size, rights.
(def (each-cut f lies memory first)
  (rec go (i 1 from memory lies lies)
    (let (last (> i (load8 CUTS 0)) to (if last (+ memory first) (load8 (nth CUTS i) 0)))
      (do (call f lies (- to from) from (- to from) 6)
          (if (not last) (go (+ i 1) to (+ lies (- to from) PAGE)))))))
(def (cut-bytes first) (+ first (* PAGE (load8 CUTS 0))))
(def (cut-written lies bytes at size rights)
  (do (out (pointer at) bytes) (if (not (= (+ at bytes) (load8 CUTS-END 0))) (out (own-clear PAGE) PAGE)) 0))
(room CUTS-END 8)
;; Where the program begins: a few bytes beside what every run comes to first.
(room START-AT 8)
(def (start-placed) (if (not (load8 START-AT 0)) (store8 START-AT 0 (room-in-file 64 0))))
;; WHAT LIES OUTSIDE the program's own memory and goes into the file too: from 0, to 8, rights 16. The pages between are left out where many hold nothing.
(room ALSO-IN-FILE (* 24 64)) (room OUTSIDE-COUNT 8)
(def (outside-too from to rights) (let (p (+ ALSO-IN-FILE (* 24 (load8 OUTSIDE-COUNT 0)))) (do (store8 p 0 from) (store8 p 8 (pages to)) (store8 p 16 rights) (store8 OUTSIDE-COUNT 0 (+ (load8 OUTSIDE-COUNT 0) 1)))))
(def NOTHING-FOR (* 64 PAGE))
;; Linux knows which pages were ever touched: of each 8 bytes, one of the highest two is set.
(room PAGED-IN PAGE) (room PAGED-IN-AT 8) (room PAGED-IN-FD 8)
(def (paged-in? p)
  (let (k (/ p PAGE) from (& k -512))
    (if (not (load8 PAGED-IN-FD 0)) (store8 PAGED-IN-FD 0 (sys 2 (+ "/proc/self/pagemap\0" 8) 0 0)))
    (if (!= from (load8 PAGED-IN-AT 0)) (do (store8 PAGED-IN-AT 0 from) (if (!= (sys 17 (load8 PAGED-IN-FD 0) PAGED-IN 4096 (* 8 from)) 4096) (store8 PAGED-IN-AT 0 0))))
    (or (not (load8 PAGED-IN-AT 0)) (>> (load8 (nth PAGED-IN (& k 511)) 0) 62))))
(def (next-held p to) (if (or (>= p to) (and (paged-in? p) (not (every-word (pointer p) (pointer p) zero-word)))) (min p to) (next-held (+ p PAGE) to)))
;; F gets each piece: its place in the file, bytes there, address, size, rights. Gives the place behind the last.
(def (each-outside f lies)
  (rec go (i 0 lies lies)
    (if (= i (load8 OUTSIDE-COUNT 0)) lies
      (let (p (+ ALSO-IN-FILE (* 24 i)) to (load8 p 8))
        (rec piece (at (load8 p 0) lies lies)
          (if (>= at to) (go (+ i 1) lies)
            (let (full (rec on (full at) (let (q (next-held full to)) (if (and (< q to) (< (- q full) NOTHING-FOR)) (on (min to (+ q PAGE))) full))) next (next-held full to) bytes (pages (- full at)))
              (do (call f lies bytes at (- next at) (load8 p 16)) (piece next (+ lies bytes))))))))))
(def (outside-written lies bytes at size rights) (out (pointer at) bytes))
(def (outside-counted lies bytes at size rights) (store8 OUTSIDE-PIECES 0 (+ (load8 OUTSIDE-PIECES 0) 1)))
(room OUTSIDE-PIECES 8)
;; Writes the program to file NAME, a text that ends in 0. ROOMS is the size of its rooms, MAIN the function that it starts with: it gets the
;; address where Linux put the count of arguments, and what it gives is the exit status. Its memory is that up to GAP, the texts, and that from AFTER
;; to END: the rows and blocks of an open program, which it can't change, the objects of a closed one, and those from START on are the ones that it changes.
(def (image name rooms main gap after start end)
  (let (at (table) open (= (load8 RULES 0) 0) memory (behind-table) size (pages (* FN (if open (records-kept) (made)))) records (if open at (own-clear size)) shared (own size)
        first (pages (- gap memory)) rest (- (pages end) after))
    (if (not open) (records-named records))
    (store2 HEAD 56 0)
    (if open (lies-in-file 0 PAGE (- at PAGE) PAGE 6))
    (let (table-bytes (if open (do (leaves-gap size) (table-in-file size) (open-table records size shared)) (table-segments records size PAGE shared)) from (if open (+ after rest) memory) lies (if open (+ PAGE table-bytes (cut-bytes first) rest) 0)
          head-bytes (+ 64 (* 56 (+ (load2 HEAD 56) 5 (do (each-outside outside-counted 0) (load8 OUTSIDE-PIECES 0))))))   ; the names of all segments
      (start-lines from (if open from (+ memory PAGE table-bytes)))
      (if (not open)
        (do (lines-freed shared head-bytes table-bytes) (all-placed shared memory gap after start end)))
      ;; CODE STANDS APART: it can't be written, and what can be written never runs. The page where a finished program's data ends holds its first code
      ;; too, but in memory it is there twice, at two addresses. That of an open one begins where its first page brings as much behind it as the system gives.
      (let (data (- (load8 FREE-FROM 0) from) code (if open (whole-around (load8 FREE-FROM 0)) (+ (load8 FREE-FROM 0) PAGE)) entry (do (store8 FREE-FROM 0 code) (holes-left) (place-code) (load8 START-AT 0)))
      (codes-told shared)
      (let (size (if open (pages (- (load8 FREE-FROM 0) code)) (- (load8 FREE-FROM 0) code)) free (pages (load8 FREE-FROM 0)) text (own-clear (pages (+ data size))) d (- text from) to-code (- (+ text data) code) stub (+ entry to-code))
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
        (if open (do (each-cut lies-in-file (+ PAGE table-bytes) memory first) (lies-in-file (+ PAGE table-bytes (cut-bytes first)) rest after rest 4)))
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
            (each-outside lies-in-file (pages (+ data size)))
            (store8 FD 0 (sys 2 (+ name 8) 577 0x1ed))
            (if open
              (do (out HEAD PAGE) (out shared table-bytes) (store8 CUTS-END 0 (+ memory first)) (each-cut cut-written 0 memory first) (out after rest) (out text whole) (out (+ text far) (- size far)) (if (load8 IR-OUT 0) (out (load8 IR-OUT 0) (ir-size))))
              (do (put-items gap after end d)
                  (copy8 text HEAD (>> head-bytes 3)) (rec go (i 0) (if (< i table-bytes) (do (every-word (+ shared i) (+ text PAGE i) put-in) (go (+ i PAGE)))))
                  (out text (if (load8 OUTSIDE-COUNT 0) (pages (+ data size)) (+ data size))) (each-outside outside-written 0))))))))))
