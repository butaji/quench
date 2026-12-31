;; THE FILE of a finished program: a header, then its memory exactly as it lies at its addresses. So loading is mapping, and nothing is set up at
;; the start: a page comes from the file when it is first used.
(use "qx/shared.qc")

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
;; ONLY WHAT IS TOUCHED. Linux brings in the 64 KB around a page that is touched, but nothing from beyond the edge of a mapping. So the parts of an open
;; program are mapped in pieces, and lie in the file from the last piece to the first: two that follow each other in both would become one mapping.
;; A program asks for a few functions of the runtime here and there, and for what works on programs in one go.
(def PIECE 8192)
(room CODE-FROM 8)
(def (piece at) (if (and (>= (int at) (load8 CODE-FROM 0)) (< (int at) (& (load8 FAR-CODE 24) (- 0 PIECE)))) PAGE PIECE))
(def (piece-of at) (& (int at) (- 0 (piece at))))
(def (piece-behind at) (+ (piece-of at) (piece at)))
(def (in-pieces lies bytes to rights)
  (rec go (done 0)
    (if (< done bytes)
      (let (end (min bytes (- (piece-behind (+ to done)) (int to))))
        (do (lies-in-file (+ lies (- bytes end)) (- end done) (+ to done) (- end done) rights) (go end))))))
(rare (out-pieces from bytes to)
  (rec go (end bytes)
    (if (> end 0) (let (at (max 0 (- (piece-of (+ to (- end 1))) (int to)))) (do (out (+ from at) (- end at)) (go at))))))
;; The table without its empty pages. Two pages whose functions lie at different places share one page of the file: nobody asks for the others.
(def (every-word p q f) (rec go (i 0) (or (= i PAGE) (and (call f (+ p i) (+ q i)) (go (+ i 8))))))
(def (may-share p q) (or (= (load8 p 0) 0) (= (load8 q 0) 0) (= (load8 p 0) (load8 q 0))))
(def (zero-word p q) (= (load8 p 0) 0))
(def (put-in p q) (do (if (load8 p 0) (store8 q 0 (load8 p 0))) 1))
(room PAGE-PLACE 4096)      ; for each page of the table: where in the file it lies, behind LIES
(def (table-segments records size lies shared)
  (rec go (i 0 n 0)
    (if (= i size) n
      (let (p (+ records i) at (rec fit (k 0) (if (or (= k n) (every-word p (+ shared k) may-share)) k (fit (+ k PAGE)))) end (+ i PAGE))
        (if (and (< end size) (every-word p p zero-word)) (go end n)
          (do (if (= at n) (clear-bytes (+ shared at) PAGE)) (every-word p (+ shared at) put-in)
              (store4 (+ PAGE-PLACE (>> i 10)) 0 at)
              (lies-in-file (+ lies at) PAGE (+ (table) i) (if (= end size) (- TABLE i) PAGE) 6)
              (go end (max n (+ at PAGE)))))))))
;; An open program's mix looks through all records: they keep their pages, behind the page of the first two. Our own numbers begin at OWN-RECORDS.
(def OWN-RECORDS (& (* FN FIRST-OWN) (- 0 PAGE)))
(def (open-table records size shared)
  (do (copy8 shared records (/ PAGE 8)) (copy8 (+ shared PAGE) (+ records OWN-RECORDS) (>> (- size OWN-RECORDS) 3))
      (rec go (i OWN-RECORDS) (if (< i size) (do (store4 (+ PAGE-PLACE (>> i 10)) 0 (- (+ i PAGE) OWN-RECORDS)) (go (+ i PAGE)))))
      (lies-in-file PAGE PAGE (table) PAGE 6) (in-pieces (* 2 PAGE) (- size OWN-RECORDS) (+ (table) OWN-RECORDS) 6) (lies-in-file 0 0 (+ (table) size) (- TABLE size) 6)
      (- (+ size PAGE) OWN-RECORDS)))
(def (record-in shared n) (let (i (* FN n)) (+ shared (load4 (+ PAGE-PLACE (& (>> i 10) -4)) 0) (& i (- PAGE 1)))))
(use "qx/reach.qc")
;; The file's memory in lines of 16 bytes. The free ones of the head and of the table are filled first.
(room FREE-LINES (<< 1 20))
(room FREE-FROM 8)         ; all from here on is free
(room FREE-START 8)        ; the first line that is looked at
(def (free-line at) (+ FREE-LINES (>> (- at (behind-table)) 4)))
(def (room-in-file bytes bad)
  (let (n (>> (+ bytes 15) 4) free (load8 FREE-FROM 0) end (free-line free))
    (rec go (p (load8 FREE-START 0) k 0)
      (if (= k n) (do (clear-bytes (- p n) n) (+ (behind-table) (<< (- p n FREE-LINES) 4)))
        (>= p end) (let (at (whole-loops bad free)) (do (rec skip (q p) (if (< q (free-line at)) (do (store1 q 0 1) (skip (+ q 1))))) (store8 FREE-FROM 0 (+ at (<< n 4))) at))
        (go (+ p 1) (if (and (load1 p 0) (or k (not (splits? bad (<< (- p FREE-LINES) 4))))) (+ k 1) 0))))))
(def (other-segment) (let (at (+ (pages (load8 FREE-FROM 0)) PAGE)) (do (store8 FREE-FROM 0 at) (store8 FREE-START 0 (free-line at)) at)))
;; Writes the program to file NAME, a text that ends in 0. ROOMS is the size of its rooms, MAIN the function that it starts with: it gets the
;; address where Linux put the count of arguments, and what it gives is the exit status. Its memory is that up to GAP, the texts, and that from AFTER
;; to END: the rows and blocks of an open program, the objects of a closed one, and those from START on are the ones that it changes.
(def (image name rooms main gap after start end)
  (let (at (table) open (= (load8 RULES 0) 0) memory (behind-table) size (pages (* FN (made))) records (if open at (own-clear size)) shared (own size)
        first (pages (- gap memory)) rest (- (pages end) after))
    (if (not open) (do (image-header records) (rec go (n FIRST-OWN) (if (< n (made)) (do (if (entry-needed n) (let (f (+ records (* FN n))) (do (store8 f 24 n) (store2 f FN-ARITY (fn-params (fn n))) (store4 f 40 (fn-notes (fn n)))))) (go (+ n 1)))))))
    (store2 HEAD 56 0)
    (if open (lies-in-file 0 PAGE (- at PAGE) PAGE 6))
    (let (table-bytes (if open (open-table records size shared) (table-segments records size PAGE shared)) from (if open (+ after rest) memory) lies (if open (+ PAGE table-bytes first rest) 0)
          head-bytes (+ 64 (* 56 (+ (load2 HEAD 56) 5))))   ; the names of all segments
      (store8 FREE-FROM 0 (if open from (+ memory PAGE table-bytes))) (store8 FREE-START 0 FREE-LINES)
      (if (not open)
        (do (rec go (i (>> (+ head-bytes 15) 4)) (if (< (<< i 4) (+ PAGE table-bytes)) (do (let (f (+ shared (- (& (<< i 4) (- 0 FN)) PAGE))) (store1 (+ FREE-LINES i) 0 (or (< (<< i 4) PAGE) (= (| (load8 f 0) (load8 f 24)) 0)))) (go (+ i 1)))))
            (store8 shared 48 (place-items start end object-bytes)) (store8 shared 56 (moved-to start)) (place-items memory gap text-bytes) (place-items after start object-bytes)))
      ;; CODE STANDS APART: it can't be written, and what can be written never runs. The page where a finished program's data ends holds its first code
      ;; too, but in memory it is there twice, at two addresses.
      (let (data (- (load8 FREE-FROM 0) from) code (+ (load8 FREE-FROM 0) (if open 0 PAGE)) entry (do (store8 FREE-FROM 0 code) (store8 FREE-START 0 (free-line code)) (room-in-file 48 0)))
      (store8 CODE-FROM 0 (int code)) (place-code)
      (rec go (n FIRST-OWN) (if (< n (made)) (do (if (or open (entry-needed n)) (store8 (record-in shared n) 24 (lies-at n))) (go (+ n 1)))))
      (let (size (if open (pages (- (load8 FREE-FROM 0) code)) (- (load8 FREE-FROM 0) code)) free (pages (load8 FREE-FROM 0)) text (own-clear (+ data size)) d (- text from) to-code (- (+ text data) code) stub (+ entry to-code))
        (put-code to-code)
        (store8 shared 8 free)
        (store8 shared 40 rooms)
        (store8 HEAD 0 0x00010102464c457f)
        (store2 HEAD 16 2) (store2 HEAD 18 62) (store4 HEAD 20 1) (store8 HEAD 24 entry) (store8 HEAD 32 64)
        (store2 HEAD 52 64) (store2 HEAD 54 56)
        (store2 stub 0 0xbf49) (store8 stub 2 (+ at VALUES-AT))                  ; mov r15, stack of values
        (store2 stub 10 0xbe49) (store8 stub 12 (kept-constant))                ; mov r14, the constant that is kept
        (store4 stub 20 0x6ef941c4) (store1 stub 24 0xfe)                          ; vmovq xmm15, r14: it is kept there too
        (store4 stub 25 0xe8e78948)                                                ; mov rdi, rsp; call main
        (store4 stub 29 (- (lies-at main) (+ entry 33)))
        (store8 stub 33 0x0f000000e7b8c789) (store1 stub 41 5)                     ; mov edi, eax; mov eax, 231; syscall
        (if open (do (in-pieces (+ PAGE table-bytes) first memory 6) (in-pieces (+ PAGE table-bytes first) rest after 6)))
        (if data (lies-in-file lies data from data 6))
        ;; Only an open program has apart code, a page behind the rest.
        (let (apart (load8 FAR-CODE 8) far (if apart (- (& apart (- 0 PAGE)) code) size) whole (if apart (- far PAGE) size))
          (do
            (if open (do (in-pieces lies whole code 5) (in-pieces (+ lies whole) (- size far) (+ code far) 5))
              (lies-in-file (+ lies data) whole code whole 5))
            (lies-in-file 0 0 free (- (+ at ROOMS-AT) free) 6)
            (lies-in-file 0 0 (+ at ROOMS-AT) (max rooms PAGE) 6)
            (lies-in-file 0 0 (+ at VALUES-AT) ROOMS-AT 6)
            (store8 FD 0 (sys 2 (+ name 8) 577 0x1ed))
            (if open
              (do (store8 HEAD 32 (+ lies whole (- size far)))      ; the table of the pieces is the end of the file
                  (out HEAD PAGE) (out shared PAGE) (out-pieces (+ shared PAGE) (- table-bytes PAGE) (+ at OWN-RECORDS)) (out-pieces memory first memory) (out-pieces after rest after)
                  (out-pieces text whole code) (out-pieces (+ text far) (- size far) (+ code far)) (out (+ HEAD 64) (* 56 (load2 HEAD 56))))
              (do (put-items gap after end d)
                  (copy8 text HEAD (>> head-bytes 3)) (rec go (i 0) (if (< i table-bytes) (do (every-word (+ shared i) (+ text PAGE i) put-in) (go (+ i PAGE)))))
                  (out text (+ data size)))))))))))
