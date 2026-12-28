;; Darwin arm64 executable pages are 16 KiB.  The system call layer in
;; darwin.qc maps QC's Linux-numbered syscall 10 to BSD mprotect.
(def EXEC-PAGE 16384)
(def (publish from size)
  (let (page EXEC-PAGE start (& from (- 0 page)) end (& (+ from size (- page 1)) (- 0 page)))
    (if (= size 0) 0
      (let (protected (sys 10 start (- end start) 5))
        (if (< protected 0) protected (sys 0x80000000 from size))))))

(def (stack-guarded handler bytes) 0)

;; execve replaces quench with codesign.  Arguments are C strings and path is
;; already a raw C string supplied by the image writer.
(def (signed path)
  (let (args (fresh 56) code (+ "/usr/bin/codesign\0" 8))
    (store8 args 0 code)
    (store8 args 8 (+ "-fs\0" 8))
    (store8 args 16 (+ "-\0" 8))
    (store8 args 24 (+ "-i\0" 8))
    (store8 args 32 (+ "quench\0" 8))
    (store8 args 40 path)
    (store8 args 48 0)
    (sys 59 code args (+ args 48))))

(def (code-align)
  (let (size (pages (load8 CODE-SIZE 0)))
    (store8 CODE-SIZE 0 size)
    (+ (code-base) size)))
