      (record-layout
        (fn (bx c)
          (let ((t (types-of bx)))
            (l5 (block-name c) (c-own c) (c-layout c)
              (l4 (c-tag c) (c-heads c) (head-size c) (if (head-size c) (hd (c-head c)) (quote ())))
              (map
                (fn (p)
                  (let ((f (hd p)) (i (tl p)))
                    (l3 (slot-of c i) (rest? f) (kinds-of t (field-type f) (quote ())))))
                (counted (append2 (drop (c-head c) 2) (c-fields c)) 0))))))
