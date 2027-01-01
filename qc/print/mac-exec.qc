;; Darwin arm64 executable pages are 16 KiB.  The system call layer in
;; darwin.qc maps QC's Linux-numbered syscall 10 to BSD mprotect.
;; Protected coroutine and main-stack guard pages raise SIGBUS. SA_SIGINFO | SA_NODEFER permits repeated overflows.
(def (stack-guarded handler bytes)
  (let (a (fresh 24) v (& (vals) (- 0 PAGE)))
    (sys 10 (- v bytes) PAGE 0) (sys 10 (+ v bytes) PAGE 0)
    (store8 a 0 handler) (store8 a 16 (<< 0x50 32))
    (if (< (sys 13 10 a 0) 0) (sys 231 125))))

(def (signed path) (codesigned path "quench\0"))
(def OPEN-AS 1002) (def OPEN-NEW 0x600) (def OPEN-MORE 0x208)   ; as in linux-exec.qc
