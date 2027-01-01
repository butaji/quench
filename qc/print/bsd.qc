;; Darwin: the number of a BSD call for the one that Linux has on x86-64, which QC uses.
(def HOST-MAC 1)
(def (bsd-call n) (case n 0 3 1 4 2 5 3 6 5 339 7 230 8 199 10 74 11 73 13 46 16 54 28 75 33 90 53 135 72 92 59 59 61 7 231 1 257 463 1002 5 87 10 82 128 96 116 (wrong "unknown system call")))
