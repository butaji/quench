(new-shape
 (fn (p k slot fl pair n)
   (let ((s (%alloc 9)))
     (let ((a (%store s 0 n)) (b (%store s 1 k)) (c (%store s 2 slot)) (d (%store s 3 fl)) (e (%store s 4 p)) (f (%store s 5 (quote ()))) (g (%store s 6 (quote ()))) (h (%store s 7 (quote ()))) (i (%store s 8 pair))) s))))
(ROOT (new-shape (quote ()) (quote ()) -1 0 (quote ()) 0))
(shape-count (fn (s) (%load s 0)))
(shape-slot
 (fn (s k) (if (%null? (%load s 4)) -1 (if (%eq? (%load s 1) k) (%load s 2) (shape-slot (%load s 4) k)))))
(shapes-at (fn () (%add (%state) (%shl S-SHAPES 3))))
(shape-add
 (fn (s k fl pair)
   (let ((t (shape-trans (%load s 5) k fl pair 0)))
     (if (%eq? (%kind t) (quote ptr)) t
         (if (if (%lt t SHAPE-FANOUT) (%lt (%word (shapes-at)) SHAPE-LIMIT) #f)
             (let ((c (new-shape s k (%load s 0) fl pair (%add 1 (%load s 0)))))
               (let ((m (%store s 5 (%cons c (%load s 5)))) (n (%poke (shapes-at) (%add 1 (%word (shapes-at)))))) c))
             (quote ()))))))
(shape-trans
 (fn (ts k fl pair n)
   (if (%null? ts) n
       (if (if (if (%eq? (%load (%car ts) 1) k) (%eq (%load (%car ts) 3) fl) #f) (%eq? (%load (%car ts) 8) pair) #f) (%car ts)
           (shape-trans (%cdr ts) k fl pair (%add n 1))))))
(shape-for (fn (s i) (if (%eq (%load s 2) i) s (shape-for (%load s 4) i))))
(shape-root (fn (s) (if (%null? (%load s 4)) s (shape-root (%load s 4)))))
(shape-replaced (fn (s k fl pair) (shape-replay (shape-root s) (shape-line s (quote ())) k fl pair)))
(shape-replay
 (fn (t ss k fl pair)
   (if (if (%null? ss) #t (%null? t)) t
       (let ((x (%car ss)))
         (shape-replay (if (%eq? (%load x 1) k) (shape-add t k fl pair) (shape-add t (%load x 1) (%load x 3) (%load x 8))) (%cdr ss) k fl pair)))))
(shape-line (fn (s acc) (if (%null? (%load s 4)) acc (shape-line (%load s 4) (%cons s acc)))))
