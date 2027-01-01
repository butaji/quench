(apart (rt-timestamp kind)
  (let (t (fresh 16))
    (rt-check (= (sys 228 kind t) 0)) (+ (* (load8 t 0) 1000000000) (load8 t 8))))
;; Resolve a script name using the Linux path-only descriptor protocol
;; of real-file. No user-controlled system call numbers or open flags.
(apart (rt-real-file p)
  (let (nul (rt-sym "\0") path (rt-symcat p nul)
        fd (sys OPEN-AS (rt-data path) 2621440 0))
    (if (< fd 0) RT-NIL
      (let (inner (sys 257 fd (+ ".\0" 8) 2621440 0)
            link (rt-symcat (rt-sym "/proc/self/fd/") (rt-symcat (rt-sys-text fd) nul))
            room (fresh 1024)
            n (if (< inner 0) (sys 89 (rt-data link) room 1024) (do (sys 3 inner) -1)))
        (sys 3 fd)
        (if (and (> n 0) (< n 1024))
          (let (s (rt-from room n)) (if (= (load1 (rt-object s) 23) 1) s RT-NIL))
          RT-NIL)))))

;; Only terminal reads on standard streams, with the kernel's output size
;; checked against an allocated mutable buffer before either ioctl.
(apart (rt-on-linux no args)
  (if (!= no 16) (rt-unsupported "on-linux")
    (let (fd (rt-car args) op (rt-car (rt-cdr args))
          n (case op 21505 36 21523 8 0))
      (if (and n (u< fd 3))
        (sys 16 fd op (rt-writable (rt-car (rt-cdr (rt-cdr args))) 0 n))
        (rt-unsupported "ioctl")))))

(def RT-CWD -100)
(def RT-ROOT-FLAGS (| 2621440 DIRECTORY-FLAG))
(def STAT-LENGTH 48)
(apart (rt-open-at base path readable)
  (let (how (fresh 24) file (rt-symcat path (rt-sym "\0")))
    ;; O_PATH probes cannot read file contents, devices or pipes.
    (store8 how 0 (if readable 2048 2097152)) (store8 how 8 0) (store8 how 16 12)
    (let (fd (sys 437 base (rt-data file) how 24))
      (if (>= base 0) (sys 3 base))
      fd)))

(def (rt-timer-wait ms) (let (t (fresh 16)) (store8 t 0 (/ ms 1000)) (store8 t 8 (* (% ms 1000) 1000000)) (sys 35 t 0)))
