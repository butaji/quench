(def DIRECTORY-FLAG 0x4000)
(def STAT-MODE 16)
(def HOST-MAC 0)
;; Linux aarch64: syscall number in x8, arguments in x0..x5.
;; QC's system arguments arrive in x7,x6,x2,x10,x8,x9. Emit last instruction first.
(def (linux-svc n) (do (arm 0xd4000001) (load-word 8 n)))
(closed (system-instruction i)
  (let (r (argument-of i 0) n (if (fixed r) (constant-of r) (wrong "expected a constant system call number")))
    (if (= n 0x80000000) (flush-code)
      (or (= n 2) (= n 1002) (= n 89))
        (do (linux-svc (if (= n 89) 78 56)) (copy-place 3 2) (copy-place 2 6) (copy-place 1 7) (load-word 0 -100))
      (= n 82)
        (do (linux-svc 38) (copy-place 3 6) (load-word 2 -100) (copy-place 1 7) (load-word 0 -100))
      (= n 87)
        (do (linux-svc 35) (load-word 2 0) (copy-place 1 7) (load-word 0 -100))
      (= n 9)
        (do (copy-place 4 14) (linux-svc 222)
            (copy-place 5 9) (copy-place 4 8) (copy-place 3 10)
            (copy-place 1 6) (copy-place 0 7) (copy-place 14 4))
      (= n 61)
        (do (copy-place 4 14) (linux-svc 260)
            (copy-place 3 10) (copy-place 1 6) (copy-place 0 7) (copy-place 14 4))
      (do
        (copy-place 4 14) (linux-svc (case n 0 63 1 64 3 57 5 80 8 62 10 226 11 215 13 134 28 233 33 24 35 101 293 59 57 220 59 221 96 169 131 132 157 167 160 164 228 113 231 94 257 56 323 282 437 437 16 29 (wrong "unknown system call")))
        (copy-place 5 9) (copy-place 4 8) (copy-place 3 10) (copy-place 1 6) (copy-place 0 7) (copy-place 14 4)
        (if (= n 13) (signal-entry))))))
;; sigaction gives the kernel the entry beside the call, which finds the handler in x30: the kernel puts the word for the way back there. Signal, siginfo
;; and ucontext come in x0..x2, x29 is lost. The stacks are those of the active catch, as on Darwin.
(closed (signal-entry)
  (arm 0xd4000001) (load-word 8 94) (load-word 0 139) ; exit 139 without a catch
  (arm 0xd61f03c0) (arm 0xf940008f) (arm 0xb4000064) (arm 0xf9400aa4)
  (arm 0x9140431d) (arm 0x9100023f) (arm 0xf940d851) ; uc_mcontext.sp
  (arm 0xaa0103e6) (arm 0xaa0003e7)
  (arm 0x1400000d) (arm 0xf90000d0) (arm 0x10000070))
;; Nobody hears a signal here: it ends the program.
(def (on-signal signal handler back) 0) (def (interrupted-at info) 0) (def (wakes-soon) 0) (def (signal-over) 0)
