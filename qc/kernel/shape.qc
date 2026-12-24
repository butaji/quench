(shape-node
 (fn (k slot fl n)
   (let ((s (%alloc 12)))
     (let ((a (%store s 0 n)) (b (%store s 1 k)) (c (%store s 2 slot)) (d (%store s 3 fl)) (e (%store s 4 s)) (f (%store s 5 (quote ()))) (g (%store s 6 (quote ()))) (h (%store s 7 (quote ()))) (j (%store s 8 (%hash k))) (l (%store s 9 (quote ()))) (r (%store s 10 (quote ()))) (w (%store s SH-TWINS (quote ())))) s))))
(shape-top (fn (n from) (shape-node 0 -1 from n)))
(ROOT (shape-top 0 0))
(NO-SHAPE (shape-top 0 0))
(INNER (shape-top 0 T-WORDS))
(slot-next (fn (s) (if (%lt (%load s 2) 0) (%and (%load s 3) SH-START) (%add 1 (%load s 2)))))
(slot-first (fn (s) (%sub (slot-next s) (%load s 0))))
(shape-count (fn (s) (%load s 0)))
(shape-slot (fn (s k) (%load (shape-with s k (%hash k)) 2)))
(shape-with
 (fn (s k h)
   (if (if (%eq (%load s 8) h) (%eq? (%load s 1) k) #f) s
       (let ((p (%load s 4)))
         (if (if (%eq (%load p 8) h) (%eq? (%load p 1) k) #f) p
             (if (%lt (%load p 2) 0) p (shape-with (%load p 4) k h)))))))
(shapes-at (fn () (%add (%state) (%shl S-SHAPES 3))))
(shape-changes (quote ((shape-add s k) (shape-grow s k) (shape-named k s) (kid-add s) (kid-put t))))
(shape-add
 (fn (s k fl)
   (let ((t (kid-find (%load s 5) k (%hash k) fl)))
     (if (%null? t)
         (if (%lt (%word (shapes-at)) SHAPE-LIMIT) (shape-grow s k fl) (quote ()))
         t))))
(shape-named (fn (k s) (let ((t (kid-find (%load s 5) k (%hash k) 0))) (if (%null? t) (shape-grow s k 0) t))))
(shape-grow
 (fn (s k fl)
   (let ((c (shape-node k (slot-next s) fl (%add 1 (%load s 0)))))
     (let ((p (%store c 4 s)) (m (kid-add s c)) (n (%poke (shapes-at) (%add 1 (%word (shapes-at)))))) c))))
(kid-find
 (fn (t k h fl)
   (if (%null? t) (quote ())
       (if (%eq (%load t 8) h)
           (if (if (%eq (%load t 3) fl) (%eq? (%load t 1) k) #f) t (kid-find (%load t 10) k h fl))
           (kid-find (if (%lt h (%load t 8)) (%load t 9) (%load t 10)) k h fl)))))
(kid-add (fn (s c) (let ((t (%load s 5))) (if (%null? t) (%store s 5 c) (kid-put t c)))))
(kid-put
 (fn (t c)
   (if (%lt (%load c 8) (%load t 8))
       (let ((l (%load t 9))) (if (%null? l) (%store t 9 c) (kid-put l c)))
       (let ((r (%load t 10))) (if (%null? r) (%store t 10 c) (kid-put r c))))))
(shape-for (fn (s i) (if (%eq (%load s 2) i) s (shape-for (%load s 4) i))))
(shape-root (fn (s) (if (%lt (%load s 2) 0) s (shape-root (%load s 4)))))
(shape-replaced (fn (s k fl) (shape-replay (shape-root s) (shape-line s (quote ())) k fl)))
(shape-replay
 (fn (t ss k fl)
   (if (if (%null? ss) #t (%null? t)) t
       (let ((x (%car ss)))
         (shape-replay (if (%eq? (%load x 1) k) (shape-add t k fl) (shape-add t (%load x 1) (%load x 3))) (%cdr ss) k fl)))))
(shape-line (fn (s acc) (if (%lt (%load s 2) 0) acc (shape-line (%load s 4) (%cons s acc)))))
