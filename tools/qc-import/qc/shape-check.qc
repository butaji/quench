(use "runtime.qc")
(use "shapes.qc")
(def (shape-start? s first)
  (and (= (x-shape-root s) s) (= (x-shape-count s) 0)
       (= (x-slot-first s) first) (= (x-slot-next s) first)))
(def (shape-growth? root)
  (let (a (rt-sym "aa") b (rt-sym "bb")
        child (x-shape-add root a 0) next (x-shape-add child b 0)
        other (x-shape-replaced next a 1) i (x-slot-first root))
    (and (= (x-shape-add root (rt-copy a) 0) child) (= (x-shape-root next) root)
         (= (x-shape-count next) 2) (= (x-shape-slot next a) i) (= (x-shape-slot next b) (+ i 1))
         (!= next other) (= (x-shape-slot other a) i) (= (x-shape-slot other b) (+ i 1)))))
(def (main args)
  (x-init)
  (if (not (shape-start? (x-ROOT-INSIDE) (x-O-WORDS))) 1
      (not (shape-start? (x-INNER) (x-T-WORDS))) 2
      (not (shape-start? (x-ROOT) 0)) 3
      (not (shape-growth? (x-ROOT-INSIDE))) 4
      0))
