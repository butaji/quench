;; Fill the raw words at image build time. Each QC data term carries 16 bits.
(use "core/terms.qc")
(apart (rt-fill-list to data)
  (let (terms (+ data 8) n (>> (term-number (load8 data 0)) 3))
    (rec go (i 0)
      (if (< i n)
        (do (store2 (+ to (* i 2)) 0 (term-number (load8 (+ terms (* 8 i)) 0)))
            (go (+ i 1)))))))

;; Rebuild the experimental immutable list once during initialization.
(closed (x-list-from-words table n)
  (rec go (i n back RT-NIL)
    (if i (go (- i 1) (rt-pair (load4 (+ table (* 4 (- i 1))) 0) back)) back)))
