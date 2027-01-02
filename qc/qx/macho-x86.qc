;; Mach-O 64-bit executable for x86-64 macOS with a fixed QC arena.
(use "qx/lines.qc")
(def MACH-CPU 0x301000007)
(use "qx/mach.qc")
;; Nothing is mapped from the file: the start copies each page of the table to its own place. How many copies, and of each: from where, how much, where to.
(room COPIES (+ 8 (* 24 (/ TABLE PAGE))))
(def CAN-KEEP 0)   ; qx/keep.qc
(def (program-kept path) 0) (def (outside-too from to rights) 0)
(def (lies-in-file lies bytes to size rights)
  (let (n (load8 COPIES 0) p (+ COPIES 8 (* 24 n))) (store8 COPIES 0 (+ n 1)) (store8 p 0 lies) (store8 p 8 bytes) (store8 p 16 to)))
(def (start-placed) 0)
;; Tiny sequential byte emitter for the x86-64 Mach-O entry stub.
(room STUB-AT 8)
(def (sb x) (let (p (load8 STUB-AT 0)) (store1 p 0 x) (store8 STUB-AT 0 (+ p 1))))
(def (sb4 x) (let (p (load8 STUB-AT 0)) (store4 p 0 x) (store8 STUB-AT 0 (+ p 4))))
(def (sb8 x) (let (p (load8 STUB-AT 0)) (store8 p 0 x) (store8 STUB-AT 0 (+ p 8))))
(def (emit-rep-copy dst-addr src-off len stub-start)
  ;; mov rdi, dst; lea rsi, [rip + disp]; mov rcx, len; rep movsb
  (if (> len 0)
    (do (sb 0x48) (sb 0xbf) (sb8 dst-addr)
        (sb 0x48) (sb 0x8d) (sb 0x35) (sb4 (- src-off (+ (- (load8 STUB-AT 0) stub-start) 4)))
        (sb 0x48) (sb 0xb9) (sb8 len)
        (sb 0xf3) (sb 0xa4))))
(def (table-copied off start)
  (rec go (p (+ COPIES 8) n (load8 COPIES 0)) (if n (do (emit-rep-copy (load8 p 16) (+ off (load8 p 0)) (load8 p 8) start) (go (+ p 24) (- n 1))))))
(closed (image name rooms main gap after start end)
  (let (at (table) open (= (load8 RULES 0) 0) memory (behind-table) size (pages (* FN (if open (records-kept) (made)))) records (if open at (own-clear size)) shared (own size)
        first (pages (- gap memory)) rest (- (pages end) after))
    (if (not open) (records-named records))
    (let (table-bytes (table-segments records size PAGE shared) from (if open (+ after rest) memory)
          head-bytes (+ 64 (* 56 8)))
      (start-lines from (if open from (+ memory PAGE table-bytes)))
      (if (not open)
        (do (lines-freed shared head-bytes table-bytes) (all-placed shared memory gap after start end)))
      (let (data (- (load8 FREE-FROM 0) from) code (+ (load8 FREE-FROM 0) (if open 0 PAGE)) entry 1024
            entry-dummy (do (store8 FREE-FROM 0 code) (holes-left) (room-in-file 48 0) (place-code)))
        (codes-told shared)
        (let (code-size (- (load8 FREE-FROM 0) code) free (pages (load8 FREE-FROM 0))
              payload-off PAGE
              tab-off (if open payload-off (+ payload-off PAGE))
              first-off (+ payload-off table-bytes (if open 0 PAGE))
              rest-off (+ first-off (if open first 0))
              data-off (if open (+ rest-off rest) payload-off)
              code-off (+ data-off data)
              text-pages (pages (+ code-off code-size))
              file-size (+ text-pages PAGE 16)
              h (own-clear file-size)
              d (- (+ h data-off) from) to-code (- (+ h code-off) code))
          (put-code to-code)
          (store8 shared 8 free)
          (store8 shared 40 rooms)
          (file-begun h entry text-pages (+ text-pages PAGE))
          ;; Entry stub: map QC arena at (table), copy table/data/code, mprotect code RX, call main, exit.
          (store8 STUB-AT 0 (+ h entry))
          (let (ss (+ h entry))
            ;; Save argc/argv into [rsi-8] -> r12 (matches Linux rsp layout).
            (sb 0x48) (sb 0x83) (sb 0xee) (sb 8)               ; sub rsi, 8
            (sb 0x48) (sb 0x89) (sb 0x3e)                      ; mov [rsi], rdi
            (sb 0x49) (sb 0x89) (sb 0xf4)                      ; mov r12, rsi
            ;; mmap((table), 1<<32, PROT_READ|PROT_WRITE, MAP_PRIVATE|MAP_ANON, -1, 0)
            (sb 0x48) (sb 0xbf) (sb8 at)                       ; mov rdi, at
            (sb 0x48) (sb 0xbe) (sb8 (<< 1 32))                ; mov rsi, 4 GiB
            (sb 0xba) (sb4 3)                                  ; mov edx, 3
            (sb 0x41) (sb 0xba) (sb4 0x1002)                   ; mov r10d, 0x1002
            (sb 0x49) (sb 0xc7) (sb 0xc0) (sb4 -1)             ; mov r8, -1
            (sb 0x45) (sb 0x31) (sb 0xc9)                      ; xor r9d, r9d
            (sb 0xb8) (sb4 0x20000c5)                          ; mov eax, 0x20000c5 (mmap)
            (sb 0x0f) (sb 0x05)                                ; syscall
            (sb 0x0f) (sb 0x82) (sb4 0)                              ; jc fail (near rel32)
            (let (jc-at (- (load8 STUB-AT 0) 4))
              ;; Copy table pages, texts/objects, and code into the mapped arena.
              (sb 0xfc)                                        ; cld
              (table-copied (- tab-off PAGE) (- ss entry))
              (if open
                (do (emit-rep-copy memory first-off first (- ss entry))
                    (emit-rep-copy after rest-off rest (- ss entry)))
                (emit-rep-copy from payload-off data (- ss entry)))
              (emit-rep-copy code code-off code-size (- ss entry))
              ;; mprotect(code, pages(code-size), PROT_READ|PROT_EXEC=5)
              (sb 0x48) (sb 0xbf) (sb8 (& code (- 0 PAGE)))     ; mov rdi, code page
              (sb 0x48) (sb 0xbe) (sb8 (pages (+ code-size (& code (- PAGE 1))))) ; mov rsi, len
              (sb 0xba) (sb4 5)                                ; mov edx, 5
              (sb 0xb8) (sb4 0x200004a)                        ; mov eax, 0x200004a (mprotect)
              (sb 0x0f) (sb 0x05)                              ; syscall
              ;; Set QC registers and call main.
              (sb 0x49) (sb 0xbf) (sb8 (+ at VALUES-AT))       ; mov r15, values stack
              (sb 0x49) (sb 0xbe) (sb8 (kept-constant))        ; mov r14, kept constant
              (sb 0x4d) (sb 0x89) (sb 0xf5) (sb 0x49) (sb 0xd1) (sb 0xfd) ; mov r13, r14; sar r13, 1
              (sb 0xc4) (sb 0x41) (sb 0xf9) (sb 0x6e) (sb 0xfe) ; vmovq xmm15, r14
              (sb 0xc4) (sb 0x41) (sb 0x7b) (sb 0x12) (sb 0xff) ; vmovddup xmm15, xmm15
              (sb 0x4c) (sb 0x89) (sb 0xe7)                    ; mov rdi, r12
              (sb 0x48) (sb 0xb8) (sb8 (lies-at main))         ; mov rax, main
              (sb 0xff) (sb 0xd0)                              ; call rax
              ;; exit(eax)
              (sb 0x89) (sb 0xc7)                              ; mov edi, eax
              (sb 0xb8) (sb4 0x2000001)                        ; mov eax, 0x2000001 (exit)
              (sb 0x0f) (sb 0x05)                              ; syscall
              ;; fail: exit(125)
              (let (fail-off (- (load8 STUB-AT 0) ss))
                (store4 jc-at 0 (- fail-off (+ (- jc-at ss) 4)))
                (sb 0xbf) (sb4 125)                            ; mov edi, 125
                (sb 0xb8) (sb4 0x2000001)                      ; mov eax, 0x2000001 (exit)
                (sb 0x0f) (sb 0x05))))                         ; syscall
          ;; Copy payload into h.
          (if open
            (do (copy8 (+ h tab-off) shared (>> table-bytes 3))
                (copy8 (+ h first-off) memory (>> first 3))
                (copy8 (+ h rest-off) after (>> rest 3)))
            (do (put-items gap after end d)
                (rec go (i 0) (if (< i table-bytes) (do (every-word (+ shared i) (+ h tab-off i) put-in) (go (+ i PAGE)))))))
          (store8 FD 0 (sys 2 (+ name 8) 577 0x1ed))
          (out h file-size))))))
