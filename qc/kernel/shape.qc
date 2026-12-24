(shape-node
 (fn (k slot fl n)
   (let ((s (%alloc 13)))
     (let ((a (%store s 0 n)) (b (%store s 1 k)) (c (%store s 2 slot)) (d (%store s 3 fl)) (e (%store s 4 s)) (f (%store s 5 (quote ()))) (g (%store s 6 (quote ()))) (h (%store s 7 (quote ()))) (j (%store s 8 (%hash k))) (l (%store s 9 (quote ()))) (r (%store s 10 (quote ()))) (w (%store s SH-TWINS (quote ()))) (x (%store s SH-INDEX (quote ())))) s))))
(shape-top (fn (n from) (shape-node 0 -1 from n)))
(ROOT (shape-top 0 0))
(INNER (shape-top 0 T-WORDS))
(slot-next (fn (s) (if (%lt (%load s 2) 0) (%and (%load s 3) SH-START) (%add 1 (%load s 2)))))
(slot-first (fn (s) (%sub (slot-next s) (%load s 0))))
(shape-count (fn (s) (%load s 0)))
(shape-slot (fn (s k) (%load (shape-with s k (%hash k)) 2)))
(shape-with (fn (s k h) (if (%lt (%load s 0) SH-WIDE) (shape-walk s k h) (shape-wide s k h))))
(shape-walk
 (fn (s k h)
   (if (%lt (%load s 2) 0) s
       (if (if (%eq (%load s 8) h) (%eq? (%load s 1) k) #f) s (shape-walk (%load s 4) k h)))))
(shape-wide
 (fn (s k h)
   (let ((b (%load s SH-INDEX)))
     (if (%null? b) (if (if (%eq (%load s 8) h) (%eq? (%load s 1) k) #f) s (shape-wide (%load s 4) k h))
         (let ((m (%sub (%len b) 1))) (index-find b k h (%and h m) m))))))
(index-find
 (fn (b k h i m)
   (let ((x (%load b i)))
     (if (%null? x) ROOT
         (if (if (%eq (%load x 8) h) (%eq? (%load x 1) k) #f) x (index-find b k h (%and (%add i 1) m) m))))))
(shape-index-of (fn (s) (index-fill (index-block (index-size SH-WIDE (%mul 2 (%load s 0)))) s)))
(index-size (fn (c n) (if (%lt c n) (index-size (%add c c) n) c)))
(index-block (fn (n) (let ((b (%alloc n))) (let ((go (fn (i) (if (%lt i n) (let ((a (%store b i (quote ())))) (go (%add i 1))) b)))) (go 0)))))
(index-fill
 (fn (b s)
   (if (%lt (%load s 2) 0) b
       (let ((m (%sub (%len b) 1))) (let ((a (%store b (index-free b (%and (%load s 8) m) m) s))) (index-fill b (%load s 4)))))))
(index-free (fn (b i m) (if (%null? (%load b i)) i (index-free b (%and (%add i 1) m) m))))
(shape-indexed (fn (s) (if (if (%lt (%load s 0) SH-WIDE) #f (%eq (%and (%load s 0) 15) 0)) (%store s SH-INDEX (shape-index-of s)) (quote ()))))
(shapes-at (fn () (%add (%state) (%shl S-SHAPES 3))))
(shape-changes (quote ((shape-add s k) (kid-add s) (kid-put t) (index-fill b) (shape-indexed s))))
(shape-add
 (fn (s k fl)
   (let ((t (kid-find (%load s 5) k (%hash k) fl)))
     (if (%null? t)
         (if (%lt (%word (shapes-at)) SHAPE-LIMIT)
             (let ((c (shape-node k (slot-next s) fl (%add 1 (%load s 0)))))
               (let ((p (%store c 4 s)) (q (shape-indexed c)) (m (kid-add s c)) (n (%poke (shapes-at) (%add 1 (%word (shapes-at)))))) c))
             (quote ()))
         t))))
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
(shape-replaced (fn (s k fl) (if (%lt (%load s 0) SH-WIDE) (shape-replay (shape-root s) (shape-line s (quote ())) k fl) (quote ()))))
(shape-replay
 (fn (t ss k fl)
   (if (if (%null? ss) #t (%null? t)) t
       (let ((x (%car ss)))
         (shape-replay (if (%eq? (%load x 1) k) (shape-add t k fl) (shape-add t (%load x 1) (%load x 3))) (%cdr ss) k fl)))))
(shape-line (fn (s acc) (if (%lt (%load s 2) 0) acc (shape-line (%load s 4) (%cons s acc)))))
