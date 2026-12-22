; shape.qc: the object model of Lua tables and JS objects, in every program's prelude after heap.qc. A
; shape, an immutable block [parent key slot flags count transitions], is an object's layout: each named
; key's slot and flags (JS attributes; Lua uses 0). Every question about it is a pure function of shape
; and key, so mix, given the shape statically, folds a property access to one %load. shape-add is memoized
; in the transitions, so the same keys in the same order give the same shape: a static key. Past
; SHAPE-MAX keys, with a key that is not a string, or past the bounds below, an object's shape is DICT.
(new-shape
 (fn (p k slot fl n)
   (let ((s (%alloc 6)))
     (let ((a (%store s 0 p)) (b (%store s 1 k)) (c (%store s 2 slot)) (d (%store s 3 fl)) (e (%store s 4 n)) (f (%store s 5 (quote ())))) s))))
(ROOT (new-shape (quote ()) (quote ()) -1 0 0))
(DICT (new-shape (quote ()) (quote ()) -1 0 0))
(shape-count (fn (s) (%load s 4)))
; the slot of key k, or -1
(shape-slot
 (fn (s k) (if (%null? (%load s 0)) -1 (if (%eq? (%load s 1) k) (%load s 2) (shape-slot (%load s 0) k)))))
; the shape after adding key k with flags fl (k not in s), or () when s has SHAPE-FANOUT transitions or
; SHAPE-LIMIT shapes are made: every shape the runtime keeps is bounded by the layout, so none leak
(SHAPES (%alloc 1))
(shape-add
 (fn (s k fl)
   (let ((t (shape-trans (%load s 5) k fl 0)))
     (if (%eq? (%kind t) (quote ptr)) t
         (if (if (%lt t SHAPE-FANOUT) (%lt (%load SHAPES 0) SHAPE-LIMIT) #f)
             (let ((c (new-shape s k (%load s 4) fl (%add 1 (%load s 4)))))
               (let ((m (%store s 5 (%cons c (%load s 5)))) (n (%store SHAPES 0 (%add 1 (%load SHAPES 0))))) c))
             (quote ()))))))
; s's transition for k and fl, else the number of its transitions
(shape-trans
 (fn (ts k fl n)
   (if (%null? ts) n
       (if (if (%eq? (%load (%car ts) 1) k) (%eq (%load (%car ts) 3) fl) #f) (%car ts)
           (shape-trans (%cdr ts) k fl (%add n 1))))))
; the flags of the key in slot i
(shape-flags (fn (s i) (if (%eq (%load s 2) i) (%load s 3) (shape-flags (%load s 0) i))))
; the shape with key k's flags set to fl: the same keys replayed from ROOT, so it is the shared one (or ())
(shape-reflag (fn (s k fl) (shape-replay ROOT (shape-keys s) s k fl)))
(shape-replay
 (fn (t ks s k fl)
   (if (if (%null? ks) #t (%null? t)) t
       (let ((x (%car ks)))
         (shape-replay (shape-add t x (if (%eq? x k) fl (shape-flags s (shape-slot s x)))) (%cdr ks) s k fl)))))
; the keys in insertion order (slot order)
(shape-keys (fn (s) (shape-keys-onto s (quote ()))))
(shape-keys-onto (fn (s acc) (if (%null? (%load s 0)) acc (shape-keys-onto (%load s 0) (%cons (%load s 1) acc)))))
