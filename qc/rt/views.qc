;; TEXTS THAT GROW. A program of JavaScript builds a text by joining a piece to what it has, over and over. So what is joined to a text that came from several
;; joins itself goes into a block with room behind it, and the join gives a VIEW: how long it is, its first 8 bytes, from which byte of the block on
;; it stands (times 2, and 1 if it is wide), and the block. The next piece is written behind the last one, and nothing is copied. The block is a text like any other
;; that nobody else knows, as long as it GROWS. Who wants the bytes asks for its `flat` form: mostly the block itself, which is closed by that.
(def VIEW 4)
(def V-AT 24) (def V-BLOCK 32)
(def SHORT-JOIN 64)
(def GROWS 0xffff)      ; stands where a name has its home, and so does how often a text was joined:
(def JOINED-ONCE 0xfffb) (def JOINED-OFTEN 0xfffe)   ; `a + b + c` is over soon and gets no room for more
(def (view? (s val)) (if JS (!= (load1 s 1) PLAIN) 0))
(def (view-at (s val)) (load8 s V-AT))
(def (text-view (block val) at n) val
  (let (r (allocate K-STR VIEW 40 40)) (do (store8 r 8 n) (store8 r BYTES (load8 (+ (int block) (>> at 1)) BYTES)) (store8 r V-BLOCK block) (store8 r V-AT at) (known-as K-STR r))))
(def (flat (s val)) val (if (view? s) (view-made s) s))
;; Below 0 the place says that the block is the text itself.
(closed (view-made (s val)) val
  (let (at (view-at s) b (loadv s V-BLOCK))
    (if (< at 0) (known-as K-STR b)
      (let (r (if (and (< at 2) (= (str-len b) (str-len s))) b (units-part b (>> at (+ 1 (& at 1))) (units s))))
        (do (if (= (home-of r) GROWS) (store2 r 6 0)) (kept-from r) (store8 s V-BLOCK r) (store8 s V-AT (- (& at 1) 2)) (known-as K-STR r))))))
(closed (long-join (a val) (b val)) val
  (let (b (flat b) n (units a) m (units b))
    (if (= n 0) b (= m 0) a (or (not (view? a)) (not (joined-behind? a b))) (join-anew (flat a) b n m)
      (let (t (loadv a V-BLOCK)) (do (piece-in t n b m) (text-view t (view-at a) (str-len t)))))))
;; A is all that its block holds, which has room for B too.
(def (joined-behind? (a val) (b val))
  (let (at (view-at a) t (loadv a V-BLOCK) n (str-len a))
    (and (u< at 2) (= (str-len t) n) (= (home-of t) GROWS) (or (& at 1) (not (wide? b))) (<= (+ BYTES 8 n (<< (units b) (& at 1))) (size-of t)))))
(def (piece-in (t val) n (b val) m)
  (if (wide? t) (do (units-in t n b 0 m) (wide-ends t (+ n m))) (do (bytes-in t n b 0 m) (store4 t 8 (+ n m)))))
(closed (join-anew (a val) (b val) n m) val
  (if (<= (+ (str-len a) (str-len b)) SHORT-JOIN) (wide-join a b)
    (!= (home-of a) JOINED-OFTEN) (let (r (if (either-wide? a b) (wide-join a b) (str-join-part a b 0 m))) (do (store2 r 6 (if (>= (home-of a) JOINED-ONCE) (+ (home-of a) 1) JOINED-ONCE)) r))
    (let (wide (either-wide? a b) size (+ (<< (* 2 (+ n m)) wide) 16) t (str-room size))
      (do (store2 a 6 0) (clear-wide (+ (int t) BYTES) (- (size-of t) BYTES))
          (if wide (do (units-in t 0 a 0 n) (wide-ends t n)) (do (bytes-in t 0 a 0 n) (store4 t 8 n)))
          (piece-in t n b m) (store2 t 6 GROWS) (text-view t wide (str-len t))))))
;; A long piece cut from a text is a view of it as well. Pieces, letters and patterns are taken from a view as it is.
(def SHORT-PART 256)
(def (view-from (s val)) (let (at (view-at s)) (if (< at 0) 0 (>> at (+ 1 (& at 1))))))
(closed (view-part (s val) from n) val (units-part (loadv s V-BLOCK) (+ (view-from s) from) n))
(def (text-cut (s val) from n) val
  (if (or (< n SHORT-PART) (wide-text? s)) (units-part s from n) (= n (str-len s)) s
    (view? s) (text-view (loadv s V-BLOCK) (<< (+ (view-from s) from) 1) n) (text-view s (<< from 1) n)))
(def (unit-in (s val) i) (if (view? s) (unit-at (loadv s V-BLOCK) (+ (view-from s) i)) (unit-at s i)))
(def (text-place (s val)) (if (view? s) (+ (int (loadv s V-BLOCK)) BYTES (view-from s)) (+ (int s) BYTES)))      ; of a narrow one
