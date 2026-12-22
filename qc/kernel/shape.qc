(new-shape
 (fn (p k slot fl n)
   (let ((s (%alloc 6)))
     (let ((a (%store s 0 p)) (b (%store s 1 k)) (c (%store s 2 slot)) (d (%store s 3 fl)) (e (%store s 4 n)) (f (%store s 5 (quote ())))) s))))
(ROOT (new-shape (quote ()) (quote ()) -1 0 0))
(DICT (new-shape (quote ()) (quote ()) -1 0 0))
(shape-count (fn (s) (%load s 4)))
(shape-slot
 (fn (s k) (if (%null? (%load s 0)) -1 (if (%eq? (%load s 1) k) (%load s 2) (shape-slot (%load s 0) k)))))
(shapes-at (fn () (%add (%state) (%shl S-SHAPES 3))))
(shape-add
 (fn (s k fl)
   (let ((t (shape-trans (%load s 5) k fl 0)))
     (if (%eq? (%kind t) (quote ptr)) t
         (if (if (%lt t SHAPE-FANOUT) (%lt (%word (shapes-at)) SHAPE-LIMIT) #f)
             (let ((c (new-shape s k (%load s 4) fl (%add 1 (%load s 4)))))
               (let ((m (%store s 5 (%cons c (%load s 5)))) (n (%poke (shapes-at) (%add 1 (%word (shapes-at)))))) c))
             (quote ()))))))
(shape-trans
 (fn (ts k fl n)
   (if (%null? ts) n
       (if (if (%eq? (%load (%car ts) 1) k) (%eq (%load (%car ts) 3) fl) #f) (%car ts)
           (shape-trans (%cdr ts) k fl (%add n 1))))))
(shape-flags (fn (s i) (if (%eq (%load s 2) i) (%load s 3) (shape-flags (%load s 0) i))))
(shape-reflag (fn (s k fl) (let ((path (shape-keys-onto s (quote ())))) (shape-replay (%car path) (%cdr path) s k fl))))
(shape-replay
 (fn (t ks s k fl)
   (if (if (%null? ks) #t (%null? t)) t
       (let ((x (%car ks)))
         (shape-replay (shape-add t x (if (%eq? x k) fl (shape-flags s (shape-slot s x)))) (%cdr ks) s k fl)))))
(shape-keys (fn (s) (%cdr (shape-keys-onto s (quote ())))))
(shape-keys-onto (fn (s keys) (if (%null? (%load s 0)) (%cons s keys) (shape-keys-onto (%load s 0) (%cons (%load s 1) keys)))))
