(use "core/rows.qc")
;; Starts the program that its arguments name with a promise of Linux (6.3 and later): no memory of it may be written and run, and none that could
;; be written may run later. A program that needs either ends with an error.
(def (main sp)
  (let (n (load8 sp 0))
    (sys 157 65 1 0 0 0)
    (sys 59 (load8 sp 16) (+ sp 16) (+ sp (* 8 (+ n 2))))
    127))
