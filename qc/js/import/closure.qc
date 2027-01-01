;; Imported closures always use the JS capture layout in either language.
(def (rt-up-word i) (capture-offset (+ i 1)))
(apart (rt-closure entry arity ups)
  (let (p (rt-new K-FN (rt-up-word ups)) s (rt-object p))
    (store4 s 8 entry) (store4 s 12 arity) p))
(apart (rt-entry p n)
  (let (s (rt-as p K-FN)) (rt-check (= (load4 s 12) n)) (number-of s)))
(apart (rt-capture p i) (load8 (+ (int (rt-as p K-FN)) (rt-up-word i)) 0))
(apart (rt-save p i v) (store8 (+ (int (rt-as p K-FN)) (rt-up-word i)) 0 v))
