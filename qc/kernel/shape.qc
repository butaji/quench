(shape-node
 (fn (k slot fl pair n)
   (let ((s (%alloc 10)))
     (let ((a (%store s 0 n)) (b (%store s 1 k)) (c (%store s 2 slot)) (d (%store s 3 fl)) (e (%store s 4 s)) (f (%store s 5 (quote ()))) (g (%store s 6 (quote ()))) (h (%store s 7 (quote ()))) (i (%store s 8 pair)) (j (%store s 9 (%hash k)))) s))))
(shape-top (fn (n from) (shape-node 0 -1 from (quote ()) n)))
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
(shape-changes (quote ((shape-add s))))
(shape-add
 (fn (s k fl pair)
   (let ((t (shape-trans (%load s 5) k fl pair)))
     (if (%null? t)
         (if (if (%lt (shape-kids (%load s 5) 0) SHAPE-FANOUT) (%lt (%word (shapes-at)) SHAPE-LIMIT) #f)
             (let ((c (shape-node k (slot-next s) fl pair (%add 1 (%load s 0)))))
               (let ((p (%store c 4 s)) (m (%store s 5 (%cons c (%load s 5)))) (n (%poke (shapes-at) (%add 1 (%word (shapes-at)))))) c))
             (quote ()))
         t))))
(shape-kids (fn (ts n) (if (%null? ts) n (shape-kids (%cdr ts) (%add n 1)))))
(shape-trans
 (fn (ts k fl pair)
   (if (%null? ts) (quote ())
       (let ((t (%car ts)))
         (if (if (if (%eq? (%load t 1) k) (%eq (%load t 3) fl) #f) (%eq? (%load t 8) pair) #f) t
             (shape-trans (%cdr ts) k fl pair))))))
(shape-for (fn (s i) (if (%eq (%load s 2) i) s (shape-for (%load s 4) i))))
(shape-root (fn (s) (if (%lt (%load s 2) 0) s (shape-root (%load s 4)))))
(shape-replaced (fn (s k fl pair) (shape-replay (shape-root s) (shape-line s (quote ())) k fl pair)))
(shape-replay
 (fn (t ss k fl pair)
   (if (if (%null? ss) #t (%null? t)) t
       (let ((x (%car ss)))
         (shape-replay (if (%eq? (%load x 1) k) (shape-add t k fl pair) (shape-add t (%load x 1) (%load x 3) (%load x 8))) (%cdr ss) k fl pair)))))
(shape-line (fn (s acc) (if (%lt (%load s 2) 0) acc (shape-line (%load s 4) (%cons s acc)))))
