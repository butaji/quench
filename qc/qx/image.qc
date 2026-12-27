;; THE FILE of a finished program: a header, then its memory exactly as it lies at its addresses. So loading is mapping, and nothing is set up at
;; the start: a page comes from the file when it is first used.
(use "qx/shared.qc")

(def PAGE 4096)
(def ENTRY 0x200)
(def (pages n) (& (+ n (- PAGE 1)) (- 0 PAGE)))
;; A segment: what lies in the file from byte `from` on, `bytes` long, is seen at address `to`; behind it come zeros up to `size`.
(def (segment p from to bytes size rights)
  (store4 p 0 1) (store4 p 4 rights) (store8 p 8 from) (store8 p 16 to) (store8 p 24 to) (store8 p 32 bytes) (store8 p 40 size) (store8 p 48 PAGE))
;; WHAT THE PROGRAM REACHES, from its first function on: only those blocks go into the file, one behind the other.
(room PLACES (* 8 65536))  ; where the code of each function that is reached will lie
(room CODE-TO 8)
(def (lies-at n) (load8 (+ PLACES (* 8 n)) 0))
(def (block-behind b) (+ b BLOCK (* 8 (load4 b 20))))
(def (block-of code) (rec go (b BLOCKS) (if (= b (block-end)) (wrong "code without a block\n") (= (load8 b 0) code) b (go (block-behind b)))))
(def (visit n)
  (if (and (fn-code (fn n)) (not (lies-at n)))
    (let (b (block-of (fn-code (fn n)))
          new (= (load8 b 8) 0))
      (if new (do (store8 b 8 (load8 CODE-TO 0)) (store8 CODE-TO 0 (+ (load8 CODE-TO 0) (load4 b 16)))))
      (store8 (+ PLACES (* 8 n)) 0 (load8 b 8))
      (if new (each-need b visit-need 0))
      (if (& (fn-notes (fn n)) FAMILY) (do (visit-kin (+ n 1)) (visit-kin (- n 1)))))))
(def (visit-kin n) (if (and (< n (made)) (& (fn-notes (fn n)) FAMILY)) (visit n)))
(def (each-need b f x)
  (rec go (p (+ b BLOCK)) (if (< p (block-behind b)) (do (call f (& (load4 p 0) 3) (>> (load4 p 0) 2) (load4 p 4) x) (go (+ p 8))))))
(def (visit-need kind at to x) (if (!= kind TO-ADDRESS) (visit to)))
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
          (if (!= kind TO-VALUE) (reach (+ at (>> (load4 p 0) 2)) (+ d (if (= kind TO-ADDRESS) (+ (table) to) (lies-at to)))))
          (go (+ p 8)))))))

;; Writes the program to file NAME, a text that ends in 0. ROOMS is the size of its rooms, MAIN the function that it starts with: it gets the
;; address where Linux put the count of arguments, and what it gives is the exit status. Its memory is that up to GAP and that from AFTER to END.
(def (image name rooms main gap after end)
  (let (at (table) h (own PAGE) start (+ h ENTRY) size (pages (* FN (made))) records (own size) memory (+ at TABLE)
        first (pages (- gap memory)) rest (- (pages end) after) code (+ after rest))
    (store8 CODE-TO 0 code)
    (visit main)
    (rec go (p (load8 (fn 0) 48)) (if p (if (load8 p 0) (do (visit (load8 p 0)) (go (+ p 16))))))
    (ship-blocks)
    (let (bytes (- (load8 CODE-TO 0) code) text (own bytes))
      (rec go (b BLOCKS) (if (< b (block-end)) (do (if (load8 b 8) (moved-block b (- text code))) (go (block-behind b)))))
      (copy8 records at (/ size 8))
      (rec go (n FIRST-OWN) (if (< n (made)) (do (store8 (+ records (* FN n)) 24 (lies-at n)) (go (+ n 1)))))
      (rec clear (i 0) (if (< i PAGE) (do (store8 (+ h i) 0 0) (clear (+ i 8)))))
      (store8 h 0 0x00010102464c457f)
      (store2 h 16 2) (store2 h 18 62) (store4 h 20 1) (store8 h 24 (+ (- at PAGE) ENTRY)) (store8 h 32 64)
      (store2 h 52 64) (store2 h 54 56) (store2 h 56 6)
      (segment (+ h 64) 0 (- at PAGE) PAGE PAGE 5)
      (segment (+ h 120) PAGE at size TABLE 7)
      (segment (+ h 176) (+ PAGE size) memory first first 7)
      (segment (+ h 232) (+ PAGE size first) after (+ rest bytes) (- (+ at VALUES-AT) after) 7)
      (segment (+ h 288) 0 (+ at VALUES-AT) 0 (- ROOMS-AT VALUES-AT) 6)
      (segment (+ h 344) 0 (+ at ROOMS-AT) 0 (max rooms PAGE) 6)
      (store2 start 0 0xbf49) (store8 start 2 (+ at VALUES-AT))                  ; mov r15, stack of values
      (store4 start 10 0xe8e78948)                                                ; mov rdi, rsp; call main
      (store4 start 14 (- (lies-at main) (+ (- at PAGE) ENTRY 18)))
      (store8 start 18 0x0f000000e7b8c789) (store1 start 26 5)                                      ; mov edi, eax; mov eax, 231; syscall
      (store8 records 8 (pages (load8 CODE-TO 0)))
      (store8 records 40 rooms)
      (store8 FD 0 (sys 2 (+ name 8) 577 0x1ed))
      (out h PAGE) (out records size) (out memory first) (out after rest) (out text bytes))))
