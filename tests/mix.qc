;; mix FILE FUNCTION: what mix makes of a function. With no function: rows before and after of the whole program.
(use "core/show.qc")
(own "mix/mix.qc")
(def (total) (rec go (n FIRST-OWN s 0) (if (< n (made)) (go (+ n 1) (+ s (fn-count (fn n)))) s)))
(def (main sp)
  (let (m (read (text (load8 sp 16))))
    (if (> (load8 sp 0) 2) (let (p (text (load8 sp 24)) n (meaning (word (+ p 8) (load8 p 0)))) (mixed n) (show n))
      (do (say-number (total)) (tell " -> ") (rec go (n FIRST-OWN) (if (< n (made)) (do (mixed n) (go (+ n 1))))) (say-number (total)) (tell "\n")))
    0))
