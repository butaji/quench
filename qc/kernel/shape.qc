(shape-node
 (fn (k h0 slot fl pair n)
   (let ((s (%alloc 14)))
     (let ((a (%store s 0 n)) (b (%store s 1 k)) (c (%store s 2 slot)) (d (%store s 3 fl)) (e (%store s 4 s)) (f (%store s 5 (quote ()))) (g (%store s 6 (quote ()))) (h (%store s 7 (quote ()))) (i (%store s 8 pair)) (j (%store s 9 h0)) (l (%store s 10 (quote ()))) (m (%store s 11 (quote ()))) (o (%store s 12 0)) (q (%store s 13 (quote ())))) s))))
(shape-top (fn (n from) (shape-node 0 (%hash 0) -1 from (quote ()) n)))
(ROOT (shape-top 0 0))
(INNER (shape-top 0 T-WORDS))
(slot-next (fn (s) (if (%lt (%load s 2) 0) (%load s 3) (%add 1 (%load s 2)))))
(slot-first (fn (s) (%sub (slot-next s) (%load s 0))))
(shape-count (fn (s) (%load s 0)))
(shape-slot (fn (s k) (slot-hashed s k (%hash k))))
(slot-hashed
 (fn (s k h)
   (let ((i (%load s 2)))
     (if (%lt i 0) i
         (if (if (%eq (%load s 9) h) (%eq? (%load s 1) k) #f) i (slot-hashed (%load s 4) k h))))))
(shapes-at (fn () (%add (%state) (%shl S-SHAPES 3))))
(shape-changes (quote ((shape-add s) (shape-add-hashed s) (shape-hang t))))
(shape-add (fn (s k fl pair) (shape-add-hashed s k (%hash k) fl pair)))
(shape-add-hashed
 (fn (s k h fl pair)
   (let ((t (shape-trans (%load s 5) k h fl pair)))
     (if (%null? t)
         (if (if (%lt (%load s 12) SHAPE-FANOUT) (%lt (%word (shapes-at)) SHAPE-LIMIT) #f)
             (let ((c (shape-node k h (slot-next s) fl pair (%add 1 (%load s 0)))))
               (let ((p (%store c 4 s)) (m (let ((q (%load s 5))) (if (%null? q) (%store s 5 c) (shape-hang q c)))) (z (%store s 12 (%add 1 (%load s 12)))) (n (%poke (shapes-at) (%add 1 (%word (shapes-at)))))) c))
             (quote ()))
         t))))
(shape-hang
 (fn (t c)
   (if (%lt (%load c 9) (%load t 9))
       (let ((l (%load t 10))) (if (%null? l) (%store t 10 c) (shape-hang l c)))
       (let ((m (%load t 11))) (if (%null? m) (%store t 11 c) (shape-hang m c))))))
(shape-trans
 (fn (t k h fl pair)
   (if (%null? t) (quote ())
       (if (if (if (if (%eq (%load t 9) h) (%eq (%load t 3) fl) #f) (%eq? (%load t 1) k) #f) (%eq? (%load t 8) pair) #f) t
           (shape-trans (if (%lt h (%load t 9)) (%load t 10) (%load t 11)) k h fl pair)))))
(shape-for (fn (s i) (if (%eq (%load s 2) i) s (shape-for (%load s 4) i))))
(shape-root (fn (s) (if (%lt (%load s 2) 0) s (shape-root (%load s 4)))))
(shape-replaced (fn (s k fl pair) (shape-replay (shape-root s) (shape-line s (quote ())) k fl pair)))
(shape-replay
 (fn (t ss k fl pair)
   (if (if (%null? ss) #t (%null? t)) t
       (let ((x (%car ss)))
         (shape-replay (if (%eq? (%load x 1) k) (shape-add-hashed t k (%load x 9) fl pair) (shape-add-hashed t (%load x 1) (%load x 9) (%load x 3) (%load x 8))) (%cdr ss) k fl pair)))))
(shape-line (fn (s acc) (if (%lt (%load s 2) 0) acc (shape-line (%load s 4) (%cons s acc)))))
