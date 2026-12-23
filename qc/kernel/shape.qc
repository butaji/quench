(shape-node
 (fn (k slot fl n)
   (let ((s (%alloc 12)))
     (let ((a (%store s 0 n)) (b (%store s 1 k)) (c (%store s 2 slot)) (d (%store s 3 fl)) (e (%store s 4 s)) (f (%store s 5 (quote ()))) (g (%store s 6 (quote ()))) (h (%store s 7 (quote ()))) (j (%store s 8 (%hash k))) (l (%store s 9 (quote ()))) (r (%store s 10 (quote ()))) (t (%store s SH-NAMES (quote ())))) s))))
(shape-top (fn (n from) (shape-node 0 -1 from n)))
(ROOT (shape-top 0 0))
(INNER (shape-top 0 T-WORDS))
(slot-next (fn (s) (if (%lt (%load s 2) 0) (%load s 3) (%add 1 (%load s 2)))))
(slot-first (fn (s) (%sub (slot-next s) (%load s 0))))
(shape-count (fn (s) (%load s 0)))
(shape-for (fn (s i) (if (%eq (%load s 2) i) s (shape-for (%load s 4) i))))
(shape-slot (fn (s k) (%load (shape-with s k (%hash k)) 2)))
(shape-with (fn (s k h) (if (%lt (%load s 0) NAMES-FROM) (shape-near s k h) (shape-far s k h))))
(shape-near
 (fn (s k h)
   (if (%lt (%load s 2) 0) s
       (if (if (%eq (%addr (%load s 8)) (%addr h)) (%eq? (%load s 1) k) #f) s (shape-near (%load s 4) k h)))))
(shape-far
 (fn (s k h)
   (if (if (%eq (%load s 8) h) (%eq? (%load s 1) k) #f) s
       (if (%eq (%and (%load s 0) NAMES-STEP) 0) (name-find (shape-names s) k h h) (shape-far (%load s 4) k h)))))
(name-find
 (fn (t k h i)
   (let ((x (%load t (%and i (%sub (%len t) 1)))))
     (if (if (%lt (%load x 2) 0) #t (if (%eq (%load x 8) h) (%eq? (%load x 1) k) #f)) x (name-find t k h (%add i 1))))))
(shape-names
 (fn (s)
   (let ((t (%load s SH-NAMES)))
     (if (%null? t) (let ((n (names-put (names-block (names-size (%load s 0) 1) (shape-root s)) s))) (let ((x (%store s SH-NAMES n))) n)) t))))
(names-size (fn (n m) (if (%lt m (%mul 2 n)) (names-size n (%mul 2 m)) m)))
(names-block
 (fn (n root)
   (let ((t (%alloc n)))
     (let ((f (let ((go (fn (i) (if (%lt i n) (let ((x (%store t i root))) (go (%add i 1))) 0)))) (go 0)))) t))))
(names-put
 (fn (t s) (if (%lt (%load s 2) 0) t (let ((x (%store t (name-room t (%load s 8)) s))) (names-put t (%load s 4))))))
(name-room (fn (t i) (let ((at (%and i (%sub (%len t) 1)))) (if (%lt (%load (%load t at) 2) 0) at (name-room t (%add i 1))))))
(shapes-at (fn () (%add (%state) (%shl S-SHAPES 3))))
(shape-changes (quote ((names-put t) (shape-names s) (shape-far s) (shape-with s) (shape-add s k) (kid-add s) (kid-put t))))
(shape-add
 (fn (s k fl)
   (let ((t (kid-find (%load s 5) k (%hash k) fl)))
     (if (%null? t)
         (if (%lt (%word (shapes-at)) SHAPE-LIMIT)
             (let ((c (shape-node k (slot-next s) fl (%add 1 (%load s 0)))))
               (let ((p (%store c 4 s)) (m (kid-add s c)) (n (%poke (shapes-at) (%add 1 (%word (shapes-at)))))) c))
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
(shape-root (fn (s) (if (%lt (%load s 2) 0) s (shape-root (%load s 4)))))
(shape-replaced (fn (s k fl) (shape-replay (shape-root s) (shape-line s (quote ())) k fl)))
(shape-replay
 (fn (t ss k fl)
   (if (if (%null? ss) #t (%null? t)) t
       (let ((x (%car ss)))
         (shape-replay (if (%eq? (%load x 1) k) (shape-add t k fl) (shape-add t (%load x 1) (%load x 3))) (%cdr ss) k fl)))))
(shape-line (fn (s acc) (if (%lt (%load s 2) 0) acc (shape-line (%load s 4) (%cons s acc)))))
