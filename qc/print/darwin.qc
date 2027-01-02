(use "print/bsd.qc")
;; Darwin's BSD calls take x0..x5 and the number in x16. The QC system
;; arguments arrive in x7,x6,x2,x10,x8,x9. Emit last instruction first.
(def (bsd n) (do (arm 0xda803400) (arm 0xd4001001) (load-word 16 n))) ;; cneg on carry
(closed (system-instruction i)
  (let (r (argument-of i 0) n (if (fixed r) (constant-of r) (wrong "expected a constant system call number")))
    (if (= n 228) (process-clock)
      (= n 0x80000000) (flush-code)
      (= n 57) (do (arm 0x9a8013e0) (arm 0xf100003f) (bsd 2)) ; fork: csel x0, xzr, x0, ne (child has x1=1)
      (= n 35) (do (copy-place 4 14) (bsd 334) (load-word 3 1) (load-word 2 1) (load-word 1 -1) (load-word 0 -1) (arm 0xf94004e5) (arm 0xf94000e4) (copy-place 14 4)) ; __semwait_signal(-1, -1, 1, 1, ts->tv_sec, ts->tv_nsec)
      (do
        (if (= n 9)
          (do
            (copy-place 4 14)
            (bsd 197)
            (copy-place 5 9) (copy-place 4 8) (copy-place 14 4)
            (arm 0x9a8a1063) (arm 0xf27b015f) (load-word 3 0x1002))
        (or (= n 54) (= n 363))
          (do
            (copy-place 4 14)
            (bsd (bsd-call n))
            (copy-place 5 9) (copy-place 4 8) (copy-place 14 4) (copy-place 3 10))
        (bsd (bsd-call n)))
        (if (= n 13) (signal-entry))
        (if (= n 2) (do (arm 0x9a8b0021) (arm 0xf100003f) (load-word 11 0x601)))
        (if (= n 61) (copy-place 3 10))
        (copy-place 1 6) (copy-place 0 7)))))
;; getrusage(RUSAGE_SELF) gives user and system time in seconds and microseconds.
(closed (process-clock)
  (do
    (load-word 0 0) (lea 31 31 160)
    (arm 0xf90004cb) (arm 0xf90000ca)
    (ins 0x9b007c00 11 11 12) (load-word 12 1000)
    (ins 0x9b00ac00 11 13 12) (ins 0x8b000000 10 10 13)
    (ins 0x9ac00c00 13 11 12) (load-word 12 1000000)
    (ins 0x8b000000 11 11 13) (ins 0x8b000000 10 10 12)
    (arm 0xb9401bed) (arm 0xf9400bec) (arm 0xb9400beb) (arm 0xf94003ea)
    (bsd 117) (lea 1 31 0) (load-word 0 0) (lea 31 31 -160)))

;; sigaction installs the entry beside the call. Darwin supplies the handler in x0,
;; signal in x2, siginfo in x3 and ucontext in x4. Restore SP and the stacks of
;; the active catch before entering QC. The handler throws or exits.
(closed (signal-entry)
  (arm 0xd4001001) (arm 0xd2800030) (arm 0xd2801160) ; exit 139 without a catch
  (arm 0xd61f0000) (arm 0xf940008f) (arm 0xb4000064) (arm 0xf9400aa4)
  (arm 0x91002066) (arm 0xaa0203e7) ; si_addr is at 24 instead of 16
  (arm 0x9100023f) (arm 0xf9408631) (arm 0xf9401891) ; uc_mcontext->ss.sp
  (arm 0x1400000d) (arm 0xf90004d0) (arm 0x10000070))
;; Nobody hears a signal here: it ends the program.
(def (on-signal signal handler back) 0) (def (interrupted-at info) 0) (def (wakes-soon) 0) (def (signal-over) 0)
