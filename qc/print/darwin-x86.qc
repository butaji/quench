(use "print/bsd.qc")
;; Darwin x86-64: BSD syscall number (0x2000000 | n) in rax, args in rdi,rsi,rdx,r10,r8,r9.
;; On carry, negate positive errno to match Linux's negative error convention. Emit last instruction first.
(def (bsd-x86 n)
  (do (b 0x48) (b 0xf7) (b 0xd8) (put-text)                          ; neg rax
      (b 0x73) (b 0x03) (put-text)                                   ; jnc +3
      (b 0x0f) (b 0x05) (put-text)                                   ; syscall
      (b 0xb8) (b4 (| 0x2000000 n)) (put-text)))                     ; mov eax, 0x2000000|n
(closed (darwin-x86-clock)
  (do (ri 0 RSP 160)                                                 ; add rsp, 160
      (rm 1 0x89 0 6 8)                                              ; mov [rsi+8], rax (nsec)
      (rm 1 0x89 2 6 0)                                              ; mov [rsi], rdx (sec)
      (rr 0x03 0 9)                                                  ; add rax, r9
      (b 0x48) (b 0x69) (b 0xc0) (b4 1000) (put-text)                ; imul rax, rax, 1000
      (rm 0 0x8b 0 RSP 24)                                           ; mov eax, [rsp+24] (ru_stime.tv_usec)
      (rm 0 0x8b 9 RSP 8)                                            ; mov r9d, [rsp+8] (ru_utime.tv_usec)
      (rr 0x03 2 8)                                                  ; add rdx, r8
      (rm 1 0x8b 2 RSP 16)                                           ; mov rdx, [rsp+16] (ru_stime.tv_sec)
      (rm 1 0x8b 8 RSP 0)                                            ; mov r8, [rsp] (ru_utime.tv_sec)
      (rm 1 0x8b 6 RSP 152)                                          ; mov rsi, [rsp+152] (restore timespec*)
      (bsd-x86 117)                                                  ; getrusage
      (rr 0x8b 6 RSP)                                                ; mov rsi, rsp
      (load-word 7 0)                                                ; mov edi, 0 (RUSAGE_SELF)
      (rm 1 0x89 6 RSP 152)                                          ; mov [rsp+152], rsi (save timespec*)
      (ri 5 RSP 160)))                                               ; sub rsp, 160
(closed (system-instruction i)
  (let (r (argument-of i 0) n (if (fixed r) (constant-of r) (wrong "expected a constant system call number")))
    (if (= n 228) (darwin-x86-clock)
      (= n 0x80000000) 0
      (= n 57) (do (b 0x49) (b 0x0f) (b 0x45) (b 0xc3) (put-text)    ; cmovnz rax, r11 (child has rdx=1)
                   (b 0x85) (b 0xd2) (put-text)                      ; test edx, edx
                   (load-word 11 0)                                  ; xor r11d, r11d (after syscall!)
                   (bsd-x86 2))                                      ; fork
      (= n 35) (do (bsd-x86 334) (load-word 7 -1) (load-word 6 -1) (load-word 2 1) (load-word 10 1) (rm 1 0x8b 9 7 8) (rm 1 0x8b 8 7 0))
      (do
        (if (= n 9)
          (do (bsd-x86 197)
              (b 0x4d) (b 0x0f) (b 0x45) (b 0xd3) (put-text)         ; cmovnz r10, r11
              (b 0x41) (b 0xf6) (b 0xc2) (b 0x20) (put-text)         ; test r10b, 0x20 (MAP_ANON)
              (load-word 11 0x1002))
          (bsd-x86 (bsd-call n)))
        (if (= n 2)
          (do (b 0x49) (b 0x0f) (b 0x45) (b 0xf3) (put-text)         ; cmovnz rsi, r11
              (b 0x48) (b 0x85) (b 0xf6) (put-text)                  ; test rsi, rsi
              (load-word 11 0x601)))))))
;; Nobody hears a signal here: it ends the program.
(def (on-signal signal handler back) 0) (def (interrupted-at info) 0) (def (wakes-soon) 0) (def (signal-over) 0)
