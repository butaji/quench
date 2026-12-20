; => 42
(let ((abort (fn (v) (shift k v)))) (reset (%add 1 (%mul 2 (abort 42)))))
