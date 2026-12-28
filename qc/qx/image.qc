;; THE FILE of a finished program: a header, then its memory exactly as it lies at its addresses. So loading is mapping, and nothing is set up at
;; the start: a page comes from the file when it is first used.
(use "qx/shared.qc")

(def PAGE 4096)
(def ENTRY 0x800)
(def (pages n) (& (+ n (- PAGE 1)) (- 0 PAGE)))
(room HEAD PAGE)
(room FILE-SIZE 8)
;; `bytes` of the file from place `lies` on will be seen at address `to`, and zeros behind them up to `size`. What goes on where the segment
;; before ends belongs to it.
(def (lies-in-file lies bytes to size rights)
  (let (n (load2 HEAD 56) last (+ HEAD 8 (* 56 n)))
    (if (and n (= (+ (load8 last 8) (load8 last 32)) lies) (= (+ (load8 last 16) (load8 last 32)) to) (= (load4 last 4) rights))
        (do (store8 last 32 (+ (load8 last 32) bytes)) (store8 last 40 (+ (load8 last 40) size)))
      (let (p (+ last 56))
        (store2 HEAD 56 (+ n 1))
        (store4 p 0 1) (store4 p 4 rights) (store8 p 8 lies) (store8 p 16 to) (store8 p 24 to) (store8 p 32 bytes) (store8 p 40 size) (store8 p 48 PAGE)))))
(def (append from bytes) (do (out from bytes) (store8 FILE-SIZE 0 (+ (load8 FILE-SIZE 0) bytes))))
(def (segment from bytes to size rights) (do (lies-in-file (load8 FILE-SIZE 0) bytes to size rights) (append from bytes)))
;; The table without its empty pages. Two pages whose functions lie at different places share one page of the file: nobody asks for the others.
(def (every-word p q f) (rec go (i 0) (or (= i PAGE) (and (call f (+ p i) (+ q i)) (go (+ i 8))))))
(def (may-share p q) (or (= (load8 p 0) 0) (= (load8 q 0) 0) (= (load8 p 0) (load8 q 0))))
(def (zero-word p q) (= (load8 p 0) 0))
(def (put-in p q) (do (if (load8 p 0) (store8 q 0 (load8 p 0))) 1))
(def (table-segments records size)
  (let (shared (own size)
        n (rec go (i 0 n 0)
            (if (= i size) n
              (let (p (+ records i) at (rec fit (k 0) (if (or (= k n) (every-word p (+ shared k) may-share)) k (fit (+ k PAGE)))) end (+ i PAGE))
                (if (and (< end size) (every-word p p zero-word)) (go end n)
                  (do (every-word p (+ shared at) put-in)
                      (lies-in-file (+ (load8 FILE-SIZE 0) at) PAGE (+ (table) i) (if (= end size) (- TABLE i) PAGE) 7)
                      (go end (max n (+ at PAGE)))))))))
    (append shared n)))
;; WHAT THE PROGRAM REACHES, from its first function on: only those blocks go into the file, one behind the other.
(room PLACES (* 8 65536))  ; where the code of each function that is reached will lie
(room CODE-TO 8)
(def (lies-at n) (load8 (+ PLACES (* 8 n)) 0))
(def (block-behind b) (+ b BLOCK (* 8 (load4 b 20))))
(def (block-of code) (rec go (b BLOCKS) (if (= b (block-end)) (wrong "code without a block\n") (= (load8 b 0) code) b (go (block-behind b)))))
;; A block begins where the processor fetches a whole line, so the speed of its loops doesn't hang on what lies in front of it.
(def (visit n)
  (if (and (fn-code (fn n)) (not (lies-at n)))
    (let (b (block-of (fn-code (fn n)))
          new (= (load8 b 8) 0))
      (if new (let (at (& (+ (load8 CODE-TO 0) 63) -64)) (store8 b 8 at) (store8 CODE-TO 0 (+ at (load4 b 16)))))
      (store8 (+ PLACES (* 8 n)) 0 (load8 b 8))
      (if new (each-need b visit-need 0)))))
(def (visit-kin n) (if (and (< n (made)) (& (fn-notes (fn n)) FAMILY)) (visit-value n)))
(def (each-need b f x)
  (rec go (p (+ b BLOCK)) (if (< p (block-behind b)) (do (call f (& (load4 p 0) 3) (>> (load4 p 0) 2) (load4 p 4) x) (go (+ p 8))))))
;; A number from which others of its family may be worked out needs them all.
(def (visit-value n)
  (if (not (load1 (+ VALUED n) 0))
    (do (store1 (+ VALUED n) 0 1) (visit n) (if (& (fn-notes (fn n)) FAMILY) (do (visit-kin (+ n 1)) (visit-kin (- n 1)))))))
(def (visit-need kind at to x) (case kind TO-VALUE (visit-value to) TO-FUNCTION (visit to)))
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
    (copy at (load8 b 0) (load4 b 16))
    (rec go (p (+ b BLOCK))
      (if (< p (block-behind b))
        (let (kind (& (load4 p 0) 3) to (load4 p 4))
          (if (or (= kind TO-ADDRESS) (= kind TO-FUNCTION)) (reach (+ at (>> (load4 p 0) 2)) (+ d (if (= kind TO-ADDRESS) (+ (table) to) (lies-at to)))))
          (go (+ p 8)))))))

;; Writes the program to file NAME, a text that ends in 0. ROOMS is the size of its rooms, MAIN the function that it starts with: it gets the
;; address where Linux put the count of arguments, and what it gives is the exit status. Its memory is that up to GAP and that from AFTER to END.
(def (image name rooms main gap after end)
  (let (at (table) start (+ HEAD ENTRY) size (pages (* FN (made))) records (own size) memory (+ at TABLE)
        first (pages (- gap memory)) rest (- (pages end) after) code (+ after rest))
    (store8 CODE-TO 0 code)
    (visit main)
    (rec go (n FIRST-OWN) (if (< n (made)) (do (if (load1 (+ VALUED n) 0) (visit n)) (go (+ n 1)))))
    (ship-blocks)
    (let (bytes (- (load8 CODE-TO 0) code) text (own bytes))
      (rec go (b BLOCKS) (if (< b (block-end)) (do (if (load8 b 8) (moved-block b (- text code))) (go (block-behind b)))))
      (copy8 records at (/ size 8))
      (rec go (n FIRST-OWN) (if (< n (made)) 
          (let (f (+ records (* FN n)))
            (if (or (load1 (+ VALUED n) 0) (load8 (fn 1) 8)) (store8 f 24 (lies-at n)) (clear-bytes f FN))
            (go (+ n 1)))))
      (store8 records 8 (pages (load8 CODE-TO 0)))
      (store8 records 40 rooms)
      (store8 HEAD 0 0x00010102464c457f)
      (store2 HEAD 16 2) (store2 HEAD 18 62) (store4 HEAD 20 1) (store8 HEAD 24 (+ (- at PAGE) ENTRY)) (store8 HEAD 32 64)
      (store2 HEAD 52 64) (store2 HEAD 54 56)
      (store2 start 0 0xbf49) (store8 start 2 (+ at VALUES-AT))                  ; mov r15, stack of values
      (store2 start 10 0xbe49) (store8 start 12 (load8 (fn 0) 24))                ; mov r14, the constant that is kept
      (store4 start 20 0xe8e78948)                                                ; mov rdi, rsp; call main
      (store4 start 24 (- (lies-at main) (+ (- at PAGE) ENTRY 28)))
      (store8 start 28 0x0f000000e7b8c789) (store1 start 36 5)                                      ; mov edi, eax; mov eax, 231; syscall
      (store8 FD 0 (sys 2 (+ name 8) 577 0x1ed))
      (segment HEAD PAGE (- at PAGE) PAGE 5)
      (table-segments records size)
      (segment memory first memory first 7)
      (segment after rest after rest 7)
      (segment text bytes code (- (+ at ROOMS-AT) code) 7)
      (segment 0 0 (+ at ROOMS-AT) (max rooms PAGE) 6)
      (segment 0 0 (+ at VALUES-AT) ROOMS-AT 6)
      (sys 8 (load8 FD 0) 0 0)                                                    ; the head again, now that it names every segment
      (out HEAD PAGE))))
