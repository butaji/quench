;; Source paths shared by QX and Quench.
(def (c-source-length p)
  (rec go (n 0) (if (load1 (+ p n) 0) (go (+ n 1)) n)))
(def (js-source? p n)
  (and (>= n 3) (= (load1 (+ p n -1) 0) 's') (= (load1 (+ p n -2) 0) 'j')
       (or (= (load1 (+ p n -3) 0) '.')
           (and (>= n 4) (= (load1 (+ p n -4) 0) '.')
                (or (= (load1 (+ p n -3) 0) 'm') (= (load1 (+ p n -3) 0) 'c'))))))
