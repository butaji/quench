;; STRINGS: header, length 4, home 4, hash (0: not known yet), then the bytes, filled up with zeros to whole words, so that words can be compared.
;; Home is 1 + the place where a name of the program most likely stands in a layout, 0: none.
(use "rt/heap.qc")
(def BYTES 24)
(def (str? (v val)) (= (kind-of v) K-STR))
(def (str-len (s val)) (load4 s 8))
(def (home-of (s val)) (load4 s 12))
(def (str-room n) val (let (s (object K-STR PLAIN (& (+ BYTES 7 n) -8))) (do (store8 s 8 n) s)))
(def (copy-bytes from to n)
  (rec go (i 0) (if (<= (+ i 8) n) (do (store8 (+ to i) 0 (load8 (+ from i) 0)) (go (+ i 8)))
    (rec one (i i) (if (< i n) (do (store1 (+ to i) 0 (load1 (+ from i) 0)) (one (+ i 1))) 0)))))
;; A TEXT OF ONE BYTE is there from the start, once for each byte, and nobody makes another. So two of them are equal only if they are the same.
(def R-LETTERS 152)
(def (letter c) val (loadv (+ (int (loadv ROOTS R-LETTERS)) (<< c 3)) 16))
(def (letters-start)
  (let (all (take (+ 16 (* 8 256))))
    (do (store8 all 0 (header K-ARRAY 2 (+ 16 (* 8 256))))
        (rec go (c 0) (if (< c 256) (let (s (take 32)) (do (store8 s 0 (header K-STR PLAIN 32)) (store8 s 8 1) (store8 s BYTES c) (str-hash (val s)) (store8 (+ all (<< c 3)) 16 s) (go (+ c 1))))))
        (store8 ROOTS R-LETTERS all))))
;; bytes outside the heap
(def (str-of p n) val (if (= n 1) (letter (load1 p 0)) (let (s (str-room n)) (do (copy-bytes p (+ (int s) BYTES) n) s))))
(def (str-text t) val (str-of (+ t 8) (load8 t 0)))
(def (str-part (s val) from n) val (if (= n 1) (letter (str-byte s from)) (let (r (str-room n)) (do (copy-bytes (+ (int s) BYTES from) (+ (int r) BYTES) n) r))))
(def (str-join (a val) (b val)) val
  (let (n (str-len a) m (str-len b))
    (if (= n 0) b (= m 0) a
      (let (r (str-room (+ n m)))
        (do (copy-bytes (+ (int a) BYTES) (+ (int r) BYTES) n) (copy-bytes (+ (int b) BYTES) (+ (int r) BYTES n) m) r)))))
(def (str-byte (s val) i) (load1 (+ (int s) i) BYTES))
(def (scrambled h) (let (x (* (^ h (>> h 32)) 0x9e3779b97f4a7c15)) (^ x (>> x 29))))
(def (hash-word h word) (scrambled (^ h word)))
(def (stored-hash (s val)) (load8 s 16))
(def (str-hash (s val))
  (let (h (stored-hash s))
    (if h h
      (let (end (+ (int s) (size-of s))
            h (rec go (p (+ (int s) BYTES) h (str-len s)) (if (< p end) (go (+ p 8) (hash-word h (load8 p 0))) (if h h 1))))
        (do (store8 s 16 h) h)))))
;; An object without values as one that never moves, so that a program can name it as a constant: it lies in the program's memory.
(def (lasts? (v val)) (or (= v 0) (!= (tag-of v) 0) (not (or (u< (- (int v) (load8 HEAP 16)) (load8 HEAP 24)) (and (>= (int v) (load8 HEAP 72)) (< (int v) (load8 HEAP 80)))))))
(def (lasting (v val)) val
  (if (lasts? v) v
    (let (n (size-of v) p (take n)) (do (if (str? v) (str-hash v) 0) (copy-bytes (int v) p n) (val p)))))
(def (str-same (a val) (b val))
  (if (= a b) 1
    (!= (load8 a 0) (load8 b 0)) 0
    (!= (str-len a) (str-len b)) 0
    (= (str-len a) 1) 0
    (let (p (+ (int a) BYTES) q (+ (int b) BYTES) end (+ (int a) (size-of a)))
      (rec go (p p q q)
        (if (<= (+ p 32) end)
          (if (= (| (| (^ (load8 p 0) (load8 q 0)) (^ (load8 p 8) (load8 q 8)))
                     (| (^ (load8 p 16) (load8 q 16)) (^ (load8 p 24) (load8 q 24)))) 0)
            (go (+ p 32) (+ q 32)) 0)
          (rec tail (p p q q)
            (if (>= p end) 1 (= (load8 p 0) (load8 q 0)) (tail (+ p 8) (+ q 8)) 0)))))))
(def (str-less (a val) (b val))
  (let (n (str-len a) m (str-len b))
    (rec go (i 0)
      (if (= i m) 0
        (= i n) 1
        (let (x (str-byte a i) y (str-byte b i)) (if (= x y) (go (+ i 1)) (< x y)))))))
