;; Darwin: the number of a BSD call for the one that Linux has on x86-64, which QC uses.
(def HOST-MAC 1)
(def (bsd-call n) (case n 0 3 1 4 2 5 3 6 8 199 10 74 11 73 13 46 28 75 59 59 61 7 231 1 1002 5 87 10 82 128 96 116 (wrong "unknown system call")))
;; execve replaces this process with codesign, which signs the file at PATH, a C string, as NAME.
(closed (codesigned path name)
  (let (args (fresh 56) code (+ "/usr/bin/codesign\0" 8))
    (store8 args 0 code) (store8 args 8 (+ "-fs\0" 8)) (store8 args 16 (+ "-\0" 8)) (store8 args 24 (+ "-i\0" 8))
    (store8 args 32 (+ name 8)) (store8 args 40 path) (store8 args 48 0)
    (sys 59 code args (+ args 48))))
