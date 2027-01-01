(def DIRECTORY-FLAG 0x10000)
(def STAT-MODE 24)
(def HOST-MAC 0)
;; Linux x86-64: QC's canonical syscall numbers and registers match the kernel ABI directly.
(def (system-instruction i) (do (b 15) (b 5) (put-text)))
;; From now on HANDLER is called for a signal, with that, what is known of it, and where it stood; it may come back. 0: what the system does is right.
(def (on-signal signal handler back)
  (let (a (fresh 32)) (do (store8 a 0 handler) (store8 a 8 0x5c000004) (store8 a 16 back) (store8 a 24 0) (sys 13 signal a 0 8))))      ; as in linux-exec.qc, and what was asked of the system goes on
(def (signal-over) (sys 15))      ; to where it stood
(def (interrupted-at info) (load8 (- info 136) 0))      ; what Linux knows of the signal lies right behind the 304 bytes that hold the registers
(def (wakes-soon) (let (t (fresh 32)) (do (clear-bytes t 32) (store8 t 24 1000) (sys 38 0 t 0))))      ; signal 14 in a millisecond
