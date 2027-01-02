;; Darwin arm64 executable pages are 16 KiB.  The system call layer in
;; darwin.qc maps QC's Linux-numbered syscall 10 to BSD mprotect.
;; Protected coroutine and main-stack guard pages raise SIGBUS. SA_SIGINFO | SA_NODEFER permits repeated overflows.
(def SIGNAL-ADDRESS 24)     ; where what the handler gets says the address
(def (stack-guarded handler bytes)
  (let (a (fresh 24) v (& (vals) (- 0 PAGE)))
    (sys 10 (- v bytes) PAGE 0) (sys 10 (+ v bytes) PAGE 0)
    (store8 a 0 handler) (store8 a 16 (<< 0x50 32))
    (if (or (< (sys 13 10 a 0) 0) (< (sys 13 11 a 0) 0)) (sys 231 125))))

;; execve replaces quench with codesign.  Arguments are C strings and path is
;; already a raw C string supplied by the image writer.
(closed (signed path)
  (let (args (fresh 56) code (+ "/usr/bin/codesign\0" 8))
    (store8 args 0 code)
    (store8 args 8 (+ "-fs\0" 8))
    (store8 args 16 (+ "-\0" 8))
    (store8 args 24 (+ "-i\0" 8))
    (store8 args 32 (+ "quench\0" 8))
    (store8 args 40 path)
    (store8 args 48 0)
    (sys 59 code args (+ args 48))))
(def OPEN-AS 1002) (def OPEN-NEW 0x600) (def OPEN-MORE 0x208)   ; as in linux-exec.qc
(def (os-cwd-fill buf)
  (let (path (fresh 2))
    (store1 path 0 46) (store1 path 1 0)
    (let (fd (sys OPEN-AS path 0x1100000 0))
      (if (< fd 0) 0
        (let (good (= (sys 72 fd 50 buf) 0)) (sys 3 fd) good)))))
(def (pipe-made at)
  (let (r (sys 53 1 1 0 at)) (do (if (>= r 0) (do (sys 72 (load4 at 0) 2 1) (sys 72 (load4 at 4) 2 1))) r)))   ; a pair of sockets, closed for others: F_SETFD FD_CLOEXEC
(def (terminal? fd) (= (sys 16 fd 0x40487413 (fresh 128)) 0))
