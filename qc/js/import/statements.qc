;; Return the boundary after adjacent, byte-identical copies of a
;; parser-validated span. The comparison never reads beyond the source.
(apart (rt-after-copies text from end at)
  (let (base (rt-data text) n (- end from) stop (- (rt-byte-len text) n))
    (if (<= n 0) at
      (rec go (p at)
        (if (and (<= p stop) (re-same? base from base p n))
          (go (+ p n)) p)))))
