(data (Graph state)
  (Graph (index (Tab sym int)) (low (Tab sym int)) (done (Tab sym int)) (stack (seq sym)) (next int)
    (out (seq (seq sym)))))
(define (rings-by size xs refs) (-> (int (seq sym) (-> (sym) (seq sym))) (seq (seq sym)))
  (let ((g (Graph (tab-new size) (tab-new size) (tab-new size) (quote ()) 0 (quote ()))))
    (let ((mark
            (fn (i x n)
              (let ((t (if (%eq i 0) (%load g 0) (if (%eq i 1) (%load g 1) (%load g 2)))))
                (begin (%store t (hash-slot t x) (tab-with t x n)) 0))))
          (lower (fn (v n) (if (%lt n (hm-or (%load g 1) v 0)) (mark 1 v n) 0)))
          (popped
            (fn (v acc)
              (let ((s (%load g 3)))
                (if (%null? s)
                  acc
                  (let ((w (%car s)))
                    (begin
                      (%store g 3 (%cdr s))
                      (mark 2 w 1)
                      (if (%eq? w v) (%cons w acc) (popped v (%cons w acc)))))))))
          (visit
            (fn (v)
              (let ((n (%load g 4)))
                (begin
                  (mark 0 v n)
                  (mark 1 v n)
                  (%store g 4 (%add n 1))
                  (%store g 3 (%cons v (%load g 3)))
                  (each
                    (fn (w)
                      (if (pair? (tab-get (%load g 0) w))
                        (if (%eq (hm-or (%load g 2) w 0) 1) 0 (lower v (hm-or (%load g 0) w 0)))
                        (begin (visit w) (lower v (hm-or (%load g 1) w 0)))))
                    (refs v))
                  (if (%eq (hm-or (%load g 1) v 0) n)
                    (begin (%store g 5 (%cons (popped v (quote ())) (%load g 5))) 0)
                    0))))))
      (begin (each (fn (x) (if (pair? (tab-get (%load g 0) x)) 0 (visit x))) xs) (rev (%load g 5))))))
