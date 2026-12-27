;; show FILE FUNCTION: the rows of a function, by name. With no function: how many there are.
(use "core/show.qc")
(def (length p) (rec go (n 0) (if (load1 (+ p n) 0) (go (+ n 1)) n)))
(def (text p) (let (n (length p) t (own (+ (& (+ n 7) -8) 8))) (store8 t 0 n) (copy (+ t 8) p n) t))
(def (main sp)
  (read (text (load8 sp 16)) (<< 1 40))
  (if (> (load8 sp 0) 2) (let (p (load8 sp 24)) (show (value (word p (length p))))) (say-number (functions)))
  (tell "\n")
  0)
