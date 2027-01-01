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
;; Linux loads what lies around a page that is read as well, but only of the same segment. So the records that a run without mix reads are one of their own:
;; those of values and steps, which have the first numbers, in front of the data. All others lie behind it. Gives how many bytes of the file they take.
(def (read-records size)
  (rec go (n (- (>> size 6) 65)) (if (or (<= n FIRST-OWN) (& (fn-notes (fn n)) FAMILY)) (min size (pages (* FN (+ n 1)))) (go (- n 1)))))
(def (table-in-file near size data)
  (do (lies-in-file PAGE PAGE (table) PAGE 6) (lies-in-file (* 2 PAGE) (- near OWN-RECORDS) (+ (table) OWN-RECORDS) (- near OWN-RECORDS) 6)
      (lies-in-file (- (+ near (* 2 PAGE) data) OWN-RECORDS) (- size near) (+ (table) near) (- size near) 6) (lies-in-file 0 0 (+ (table) size) (- TABLE size) 6)))
;; Where the program begins: a few bytes beside what every run comes to first.
(room START-AT 8)
(def (start-placed) (if (not (load8 START-AT 0)) (store8 START-AT 0 (room-in-file 48 0))))
;; Linux reads a file in windows of 64 KB. What a run of the first language comes to ends where a window ends, so it opens no more of them than it fills:
;; all that stands there already goes on by as many pages as are missing, FIRST-BY bytes.
(room FIRST-BY 8)
(def (first-placed end)
  (let (by (& (- 0 (load8 FREE-FROM 0)) 0xf000))
    (do (rec go (i 0) (if (< i end) (let (b (seen-block i)) (do (if (> (load8 b 8) 7) (store8 b 8 (+ (load8 b 8) by))) (go (+ i 1))))))
        (store8 FIRST-BY 0 by) (store8 START-AT 0 (+ (load8 START-AT 0) by)) (store8 FREE-FROM 0 (+ (load8 FREE-FROM 0) by)) (holes-left))))
;; Writes the program to file NAME, a text that ends in 0. ROOMS is the size of its rooms, MAIN the function that it starts with: it gets the
;; address where Linux put the count of arguments, and what it gives is the exit status. Its memory is that up to GAP, the texts, and that from AFTER
;; to END: the rows and blocks of an open program, the objects of a closed one, and those from START on are the ones that it changes.
(def (image name rooms main gap after start end)
  (let (at (table) open (= (load8 RULES 0) 0) memory (behind-table) size (pages (* FN (if open (records-kept) (made)))) records (if open at (own-clear size)) shared (own size)
        first (pages (- gap memory)) rest (- (pages end) after) near (if open (read-records size) 0))
    (if (not open) (records-named records))
    (store2 HEAD 56 0)
    (if open (lies-in-file 0 PAGE (- at PAGE) PAGE 6))
    (let (table-bytes (if open (do (table-in-file near size first) (open-table records size shared)) (table-segments records size PAGE shared)) from (if open (+ after rest) memory) lies (if open (+ PAGE table-bytes first rest) 0)
          head-bytes (+ 64 (* 56 (+ (load2 HEAD 56) 5))))   ; the names of all segments
      (store8 FREE-FROM 0 (if open from (+ memory PAGE table-bytes))) (store8 FREE-START 0 FREE-LINES)
      (if (not open)
        ;; The second record says where the code lies that the system may have back (rt/heap.qc): nothing else goes there.
        (do (store8 (+ shared FN) 0 1) (lines-freed shared head-bytes table-bytes) (all-placed shared memory gap after start end)))
      ;; CODE STANDS APART: it can't be written, and what can be written never runs. The page where a finished program's data ends holds its first code
      ;; too, but in memory it is there twice, at two addresses.
      (let (data (- (load8 FREE-FROM 0) from) code (+ (load8 FREE-FROM 0) (if open 0 PAGE)) entry (do (store8 FREE-FROM 0 code) (holes-left) (place-code) (load8 START-AT 0)) code (+ code (load8 FIRST-BY 0)))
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
        (if open (do (lies-in-file (- (+ near (* 2 PAGE)) OWN-RECORDS) first memory first 6) (lies-in-file (+ PAGE table-bytes first) rest after rest 6)))
        (if data (lies-in-file lies data from data 6))
        ;; Only an open program has apart code, a page behind the rest.
        (let (apart (load8 FAR-CODE 0) far (if apart (- (& apart (- 0 PAGE)) code) size) whole (if apart (- far PAGE) size))
          (do
            (if open (do (store8 (+ shared FN) 48 (+ code far)) (store8 (+ shared FN) 56 (- size far)) (lies-in-file lies whole code whole 5) (lies-in-file (+ lies whole) (- size far) (+ code far) (- size far) 5))
              (do (store8 (+ shared FN) 48 (pages code)) (store8 (+ shared FN) 56 (& (- (+ code whole) (pages code)) (- 0 PAGE))) (lies-in-file (+ lies data) whole code whole 5)))
            (lies-in-file 0 0 free (- (+ at ROOMS-AT) free) 6)
            (lies-in-file 0 0 (+ at ROOMS-AT) (max rooms PAGE) 6)
            (lies-in-file 0 0 (+ at VALUES-AT) ROOMS-AT 6)
            (store8 FD 0 (sys 2 (+ name 8) 577 0x1ed))
            (if open
              (let (front (- (+ near PAGE) OWN-RECORDS)) (out HEAD PAGE) (out shared front) (out memory first) (out (+ shared front) (- table-bytes front)) (out after rest)
                  (out text whole) (out (+ text far) (- size far)))
              (do (put-items gap after end d)
                  (copy8 text HEAD (>> head-bytes 3)) (rec go (i 0) (if (< i table-bytes) (do (every-word (+ shared i) (+ text PAGE i) put-in) (go (+ i PAGE)))))
                  (out text (+ data size)))))))))))
