;; THE FILE of a finished program: a header, then its memory exactly as it lies at its addresses. So loading is mapping, and nothing is set up at
;; the start: a page comes from the file when it is first used.
(use "qx/shared.qc")

(def PAGE 4096)
(def ENTRY 0x200)
(def (pages n) (& (+ n (- PAGE 1)) (- 0 PAGE)))
;; A segment: what lies in the file from byte `from` on, `bytes` long, is seen at address `to`; behind it come zeros up to `size`.
(def (segment p from to bytes size rights)
  (store4 p 0 1) (store4 p 4 rights) (store8 p 8 from) (store8 p 16 to) (store8 p 24 to) (store8 p 32 bytes) (store8 p 40 size) (store8 p 48 PAGE))
;; Writes the program to file NAME, a text that ends in 0. ROOMS is the size of its rooms, MAIN the function that it starts with: it gets the
;; address where Linux put the count of arguments, and what it gives is the exit status.
(def (image name rooms main)
  (let (at (load8 PROGRAM 0) h (own PAGE) start (+ h ENTRY) table (pages (* FN (made))) memory (+ at TABLE) bytes (- (load8 (fn 0) 8) memory))
    (rec clear (i 0) (if (< i PAGE) (do (store8 (+ h i) 0 0) (clear (+ i 8)))))
    (store8 h 0 0x00010102464c457f)
    (store2 h 16 2) (store2 h 18 62) (store4 h 20 1) (store8 h 24 (+ (- at PAGE) ENTRY)) (store8 h 32 64)
    (store2 h 52 64) (store2 h 54 56) (store2 h 56 5)
    (segment (+ h 64) 0 (- at PAGE) PAGE PAGE 5)
    (segment (+ h 120) PAGE at table TABLE 7)
    (segment (+ h 176) (+ PAGE table) memory bytes (- VALUES-AT TABLE) 7)
    (segment (+ h 232) 0 (+ at VALUES-AT) 0 (- ROOMS-AT VALUES-AT) 6)
    (segment (+ h 288) 0 (+ at ROOMS-AT) 0 (max rooms PAGE) 6)
    (store2 start 0 0xbf49) (store8 start 2 (+ at VALUES-AT))                  ; mov r15, stack of values
    (store4 start 10 0xe8e78948)                                                ; mov rdi, rsp; call main
    (store4 start 14 (- (fn-code (fn main)) (+ (- at PAGE) ENTRY 18)))
    (store8 start 18 0x0f000000e7b8c789) (store1 start 26 5)                                      ; mov edi, eax; mov eax, 231; syscall
    (store8 at 40 rooms)
    (store8 FD 0 (sys 2 (+ name 8) 577 0x1ed))
    (out h PAGE) (out at table) (out memory bytes)))
