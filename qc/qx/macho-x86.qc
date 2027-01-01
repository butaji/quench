;; Mach-O 64-bit executable for x86-64 macOS with a fixed QC arena.
;; Reuses image.qc's exact x86-64 layout so all compiled addresses match Linux x86-64.
(use "qx/shared.qc")
(def HOLED 1)
(def (mach-segment p name addr size off bytes prot)
  (store4 p 0 0x19) (store4 p 4 72) (copy (+ p 8) (+ name 8) (load8 name 0))
  (store8 p 24 addr) (store8 p 32 size) (store8 p 40 off) (store8 p 48 bytes)
  (store4 p 56 prot) (store4 p 60 prot))
(def (mach-path p cmd size offset path)
  (store4 p 0 cmd) (store4 p 4 size) (store4 p 8 offset)
  (copy (+ p offset) (+ path 8) (load8 path 0)))
;; Minimal segment-table helpers matching image.qc's table-segments API.
(room HEAD PAGE)
(def (lies-in-file lies bytes to size rights) 0)
(def (every-word p q f) (rec go (i 0) (or (= i PAGE) (and (call f (+ p i) (+ q i)) (go (+ i 8))))))
(def (may-share p q) (or (= (load8 p 0) 0) (= (load8 q 0) 0) (= (load8 p 0) (load8 q 0))))
(def (zero-word p q) (= (load8 p 0) 0))
(def (put-in p q) (do (if (load8 p 0) (store8 q 0 (load8 p 0))) 1))
(room PAGE-PLACE 4096)
(def (table-segments records size lies shared)
  (rec go (i 0 n 0)
    (if (= i size) n
      (let (p (+ records i) at (rec fit (k 0) (if (or (= k n) (and (load8 RULES 0) (every-word p (+ shared k) may-share))) k (fit (+ k PAGE)))) end (+ i PAGE))
        (if (and (< end size) (every-word p p zero-word)) (go end n)
          (do (if (= at n) (clear-bytes (+ shared at) PAGE)) (every-word p (+ shared at) put-in)
              (store4 (+ PAGE-PLACE (>> i 10)) 0 at)
              (go end (max n (+ at PAGE)))))))))
(def (record-in shared n) (let (i (* FN n)) (+ shared (load4 (+ PAGE-PLACE (& (>> i 10) -4)) 0) (& i (- PAGE 1)))))
(use "qx/reach.qc")
(room FREE-LINES (<< 1 20))
(room FREE-FROM 8)
(room FREE-START 8)
(def (free-line at) (+ FREE-LINES (>> (- at (behind-table)) 4)))
(def (room-in-file bytes bad)
  (let (n (>> (+ bytes 15) 4) free (load8 FREE-FROM 0) end (free-line free))
    (rec go (p (load8 FREE-START 0) k 0)
      (if (= k n) (do (clear-bytes (- p n) n) (+ (behind-table) (<< (- p n FREE-LINES) 4)))
        (>= p end) (let (at (whole-loops bad free)) (do (rec skip (q p) (if (< q (free-line at)) (do (store1 q 0 1) (skip (+ q 1))))) (store8 FREE-FROM 0 (+ at (<< n 4))) at))
        (go (+ p 1) (if (and (load1 p 0) (or k (not (splits? bad (<< (- p FREE-LINES) 4))))) (+ k 1) 0))))))
;; What comes now fills no hole that is left in front.
(def (start-placed) 0) (def (first-placed end) 0)
(def (holes-left) (store8 FREE-START 0 (free-line (load8 FREE-FROM 0))))
(def (other-segment) (let (at (+ (pages (load8 FREE-FROM 0)) PAGE)) (do (store8 FREE-FROM 0 at) (holes-left) at)))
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
(closed (image name rooms main gap after start end)
  (let (at (table) open (= (load8 RULES 0) 0) memory (behind-table) size (pages (* FN (if open (records-kept) (made)))) records (if open at (own-clear size)) shared (own size)
        first (pages (- gap memory)) rest (- (pages end) after))
    (if (not open) (do (image-header records) (rec go (n FIRST-OWN) (if (< n (made)) (do (if (entry-needed n) (let (f (+ records (* FN n))) (do (store8 f 24 n) (store2 f FN-ARITY (fn-params (fn n))) (store4 f 40 (fn-notes (fn n)))))) (go (+ n 1)))))))
    (let (table-bytes (table-segments records size PAGE shared) from (if open (+ after rest) memory)
          head-bytes (+ 64 (* 56 8)))
      (store8 FREE-FROM 0 (if open from (+ memory PAGE table-bytes))) (store8 FREE-START 0 FREE-LINES)
      (if (not open)
        (do (rec go (i (>> (+ head-bytes 15) 4)) (if (< (<< i 4) (+ PAGE table-bytes)) (do (let (f (+ shared (- (& (<< i 4) (- 0 FN)) PAGE))) (store1 (+ FREE-LINES i) 0 (or (< (<< i 4) PAGE) (= (| (load8 f 0) (load8 f 24)) 0)))) (go (+ i 1)))))
            (store8 shared 48 (place-items start end object-bytes)) (store8 shared 56 (moved-to start)) (place-items memory gap text-bytes) (place-items after start object-bytes)))
      (let (data (- (load8 FREE-FROM 0) from) code (+ (load8 FREE-FROM 0) (if open 0 PAGE)) entry 1024
            entry-dummy (do (store8 FREE-FROM 0 code) (holes-left) (room-in-file 48 0) (place-code)))
        (rec go (n FIRST-OWN) (if (< n (made)) (do (if (used? n) (store8 (record-in shared n) 24 (lies-at n))) (go (+ n 1)))))
        (if (opens?) (holes-filled shared))
        (let (code-size (- (load8 FREE-FROM 0) code) free (pages (load8 FREE-FROM 0))
              payload-off PAGE
              tab-off (if open payload-off (+ payload-off PAGE))
              first-off (+ payload-off table-bytes (if open 0 PAGE))
              rest-off (+ first-off (if open first 0))
              data-off (if open (+ rest-off rest) payload-off)
              code-off (+ data-off data)
              text-pages (pages (+ code-off code-size))
              file-size (+ text-pages PAGE 16)
              h (own-clear file-size) dyld (+ h 320) base (<< 1 32)
              d (- (+ h data-off) from) to-code (- (+ h code-off) code))
          (put-code to-code)
          (store8 shared 8 free)
          (store8 shared 40 rooms)
          ;; Mach-O 64-bit header: CPU_TYPE_X86_64 (0x01000007), MH_EXECUTE (2).
          (store4 h 0 0xfeedfacf) (store4 h 4 0x01000007) (store4 h 8 3) (store4 h 12 2)
          (store4 h 16 7) (store4 h 20 368) (store4 h 24 0x200085)
          (mach-segment (+ h 32) "__PAGEZERO" 0 base 0 0 0)
          (mach-segment (+ h 104) "__TEXT" base text-pages 0 text-pages 5)
          (mach-segment (+ h 176) "__DATA" (+ base text-pages) PAGE text-pages PAGE 3)
          (mach-segment (+ h 248) "__LINKEDIT" (+ base text-pages PAGE) PAGE (+ text-pages PAGE) 16 1)
          (mach-path dyld 14 32 12 "/usr/lib/dyld")
          (store4 dyld 32 0x80000028) (store4 dyld 36 24) (store8 dyld 40 entry)
          (store4 dyld 56 50) (store4 dyld 60 24) (store4 dyld 64 1)
          (store4 dyld 68 0xb0000) (store4 dyld 72 0xf0000)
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
              (if open
                (do (emit-rep-copy at tab-off table-bytes (- ss entry))
                    (emit-rep-copy memory first-off first (- ss entry))
                    (emit-rep-copy after rest-off rest (- ss entry)))
                (do (emit-rep-copy at tab-off table-bytes (- ss entry))
                    (emit-rep-copy from payload-off data (- ss entry))))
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
