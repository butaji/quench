;; show FILE FUNCTION: the rows of a function, by name. With no function: how many there are.
(use "core/show.qc")
(def (main sp)
  (read (text (load8 sp 16)))
  (if (> (load8 sp 0) 2) (let (p (load8 sp 24)) (let (p (text p)) (show (value (word (+ p 8) (load8 p 0)))))) (say-number (made)))
  (tell "\n")
  0)
