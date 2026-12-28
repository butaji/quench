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
(def CODESIGN (+ "/usr/bin/codesign\0" 8))
(def SIGN-S (+ "-fs\0" 8))
(def SIGN-DASH (+ "-\0" 8))
(def SIGN-I (+ "-i\0" 8))
(def SIGN-ID (+ "quench\0" 8))
(room SIGN-ARGV 56)
(room SIGN-ENV 8)
(def (signed path)
  (do
    (store8 SIGN-ARGV 0 CODESIGN)
    (store8 SIGN-ARGV 8 SIGN-S)
    (store8 SIGN-ARGV 16 SIGN-DASH)
    (store8 SIGN-ARGV 24 SIGN-I)
    (store8 SIGN-ARGV 32 SIGN-ID)
    (store8 SIGN-ARGV 40 path)
    (store8 SIGN-ARGV 48 0)
    (sys 59 CODESIGN SIGN-ARGV SIGN-ENV)))

(def (code-align)
  (let (size (pages (load8 CODE-SIZE 0)))
    (store8 CODE-SIZE 0 size)
    (+ (table) 0x30000000 size)))
