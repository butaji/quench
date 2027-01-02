;; STRINGS: header with home in its top 16 bits, length 4, hash 4 (0: not known yet), then the bytes, filled up with zeros to whole words, at least one, so that words can be compared.
;; Home is 1 + the place where a name of the program most likely stands in a layout, 0: none.
(use "rt/heap.qc")
(def BYTES 16)
(def (str? (v val)) (= (kind-of v) K-STR))
(def (str-len (s val)) (load4 s 8))
(def (home-of (s val)) (load2 s 6))
;; Its bytes come next, so only its last word is cleared.
(def (str-size n) (+ BYTES (max (align8 n) 8)))
(def (str-init (s val) n)
  (store8 (+ (int s) (str-size n) -8) 0 0) (store8 s 8 n))
(def (str-room n) val (string-room n 1))
(def (raw-string n own) val (let (bytes (str-size n)) (if own (allocate K-STR PLAIN bytes bytes) (room-for K-STR PLAIN bytes 0))))
(def (string-room n own) val (let (s (raw-string n own)) (str-init s n) (known-as K-STR s)))
;; One permanent string per byte, made at its first use: what is there from the start mix knows, and opens the operations of numbers on it.
(def R-LETTERS 24)
(def R-LUA 32)
(def (letter-slot c) (+ (int (loadv ROOTS R-LETTERS)) (<< c 3) 16))
(rare (letter-made p c) val (let (s (room-for K-STR PLAIN 24 0)) (store8 s 8 1) (store8 s BYTES c) (store8 p 0 s) (known-as K-STR s)))
(def (letter c) val (let (p (letter-slot c) s (loadv p 0)) (if s (known-as K-STR s) (letter-made p c))))
(rare (empty-str-made p) val (let (s (room-for K-STR PLAIN 24 0)) (store8 s 8 0) (store8 p 0 s) (known-as K-STR s)))
(def (empty-str) val (let (p (letter-slot 256) s (loadv p 0)) (if s (known-as K-STR s) (empty-str-made p))))
(def (letters-start) (store8 ROOTS R-LETTERS (room-for K-ARRAY 2 (+ 16 (* 8 257)) 0)))
;; bytes outside the heap
(def (str-of p n) val (string-from p n 1))
(def (string-from p n own) val (if (= n 1) (letter (load1 p 0)) (let (s (string-room n own)) (do (copy (+ (int s) BYTES) p n) s))))
(rare (str-text t) val (str-of (+ t 8) (load8 t 0)))
;; Texts are copied by words. Of 8 bytes and more the last word overlaps the one before it; fewer are one word, with zeros behind them.
;; The two end words cover 8 through 16 bytes. For longer strings,
;; the last word already covers the final aligned word when n is exact.
(rare (copy-over-long to from n) (copy8 to from (>> (- n 1) 3)))
(def (copy-over to from n)
  (if (<= n 16) (store8 to 0 (load8 from 0))
    (<= n 32) (do (store8 to 0 (load8 from 0)) (store8 to 8 (load8 from 8)) (store8 (+ to n) -16 (load8 (+ from n) -16)))
    (copy-over-long to from n))
  (store8 (+ to n) -8 (load8 (+ from n) -8)))
(def (few-bytes (s val) from n)
  (let (at (min from (- (align8 (str-len s)) 8))) (& (>> (load8 (+ (int s) at) BYTES) (<< (- from at) 3)) (- (<< 1 (<< n 3)) 1))))
;; N bytes of text S from FROM on go into text R behind AT others. What lies behind them in R isn't written yet, and is zero behind the last ones.
(closed (bytes-in (r val) at (s val) from n)
  (let (to (+ (int r) BYTES at))
    (if (>= n 8) (copy-over to (+ (int s) BYTES from) n)
      (<= n 0) 0
      (<= (+ BYTES at 8) (size-of r)) (store8 to 0 (few-bytes s from n))
      (copy to (+ (int s) BYTES from) n))))
(pure (str-part (s val) from n) val (if (= n 0) (empty-str) (= n 1) (letter (str-byte s from)) (let (r (str-room n)) (do (if (< n 8) (store8 r BYTES (few-bytes s from n)) (copy-over (+ (int r) BYTES) (+ (int s) BYTES from) n)) r))))
(closed (str-join-part (a val) (s val) from m) val
  (let (n (str-len a))
    (if (= m 0) (known-as K-STR a) (= n 0) (if (= m (str-len s)) (known-as K-STR s) (str-part s from m))
      (let (r (str-room (+ n m)))
        (do (if (<= n 8) (store8 (+ (int r) BYTES) 0 (load8 (+ (int a) BYTES) 0))
              (<= n 16) (do (store8 (+ (int r) BYTES) 0 (load8 (+ (int a) BYTES) 0))
                            (store8 (+ (int r) BYTES) 8 (load8 (+ (int a) BYTES) 8)))
              (copy8 (+ (int r) BYTES) (+ (int a) BYTES) (>> (+ n 7) 3)))
            (if (< m 8)
              (let (w (if (= m (str-len s)) (load8 s BYTES) (few-bytes s from m)))
                (if (<= (+ n 8) (align8 (+ n m)))
                  (store8 (+ (int r) BYTES n) 0 w)
                  (let (p (+ (int r) BYTES (& n -8)))
                    (store8 p 0 (| (load8 p 0) (<< w (<< (& n 7) 3)))))))
              (copy-over (+ (int r) BYTES n) (+ (int s) BYTES from) m)) r)))))
;; Looks for the same join made before, as long as that pays (rt/heap.qc).
(rare (join-again (a val) (b val)) val
  (let (p (+ TEXTS-JOINED (* 24 (>> (* (+ (int a) (<< (int b) 1)) GOLDEN-MULTIPLIER) (- 64 JOIN-BITS)))) left (load8 JOINS-LEFT 0))
    (if (and (= (load8 p 0) (int a)) (= (load8 p 8) (int b))) (do (store8 JOINS-LEFT 0 JOINS-TRIED) (known-as K-STR (loadv p 16)))
      (let (r (str-join-part a b 0 (str-len b))) (do (store8 JOINS-LEFT 0 (- left 1)) (store8 p 0 (int a)) (store8 p 8 (int b)) (store8 p 16 (int r)) r)))))
(closed (str-join-raw (a val) (b val)) val (if (load8 JOINS-LEFT 0) (join-again a b) (str-join-part a b 0 (str-len b))))
(use "rt/units.qc")
(use "rt/views.qc")
(def (str-join (a val) (b val)) val
  (if (and JS (either-wide? a b)) (wide-join a b) (= (facts-say F-PART b (val 3)) 1)
    (str-join-part a (told F-PART b (val 0)) (facts-say F-PART b (val 1)) (facts-say F-PART b (val 2)))
    (str-join-raw a b)))
;; What a program adds up; only that gives a view, and our own code joins texts that are flat.
(def (str-added (a val) (b val)) val (if (and JS (> (+ (str-len a) (str-len b)) SHORT-JOIN)) (long-join a b) (str-join a b)))
(def (str-byte (s val) i) (load1 (+ (int s) i) BYTES))
(def (scrambled h) (let (x (* (^ h (>> h 32)) GOLDEN-MULTIPLIER)) (^ x (>> x 29))))
(def (hash-word h word) (scrambled (^ h word)))
;; A text without a hash has bit 0 in the word of each layout (rt/table.qc), so that one is nobody else's: no name is looked for in vain because of it.
(def (nonzero-hash h) (| (& h 0xffffffff) 0x80000000 (= (& h 63) 0)))
(def (stored-hash (s val)) (load4 s 12))
(def (str-hash (s val))
  (let (h (stored-hash s))
    (if h h (view? s) (let (h (view-hash s)) (do (store4 s 12 h) h))
      (let (n (str-len s)
            h (if (<= n 8) (nonzero-hash (hash-word n (load8 s BYTES)))
                (let (end (+ (int s) (str-size n)))
                  (rec go (p (+ (int s) BYTES) h n) (if (< p end) (go (+ p 8) (hash-word h (load8 p 0))) (nonzero-hash h))))))
        (do (store4 s 12 h) h)))))
;; An object without values as one that never moves, so that a program can name it as a constant: it lies in the program's memory.
(closed (lasting (v val)) val
  (if (lasts? v) v (and (str? v) (view? v)) (lasting (flat v))
    (let (n (size-of v) p (take n)) (do (if (str? v) (str-hash v) 0) (copy p (int v) n) (val p)))))
;; Most texts that aren't the same part in their first word.
(def (str-same (a val) (b val)) (if (= a b) 1 (!= (load8 a BYTES) (load8 b BYTES)) 0 (str-same-behind a b)))
(rare (view-hash (s val)) (str-hash (flat s)))
(closed (str-same-behind (a val) (b val))
  (let (n (str-len a))
    (if (!= n (str-len b)) 0 (<= n 8) 1 (and JS (or (view? a) (view? b))) (str-same-behind (flat a) (flat b))
      (<= n 16) (= (load8 a (+ BYTES 8)) (load8 b (+ BYTES 8)))
      (let (ha (stored-hash a) hb (stored-hash b))
        (if (and ha hb (!= ha hb)) 0
          (= (parted (+ (int a) BYTES 8) (+ (int b) BYTES 8) (- (align8 n) 8) 0) 0))))))
;; Only ordering needs the first unequal byte. Equality can stop at a differing group.
(def (parted p q bytes order)
  (rec go (p p q q end (+ p bytes))
    (if (and (<= (+ p 32) end) (= (| (| (^ (load8 p 0) (load8 q 0)) (^ (load8 p 8) (load8 q 8))) (| (^ (load8 p 16) (load8 q 16)) (^ (load8 p 24) (load8 q 24)))) 0)) (go (+ p 32) (+ q 32) end)
      (and (not order) (<= (+ p 32) end)) 1
      (rec one (p p q q) (if (>= p end) 0 (= (load8 p 0) (load8 q 0)) (one (+ p 8) (+ q 8)) order (lower-first (load8 p 0) (load8 q 0)) 1)))))
;; Of two words that differ: 1 if the first has the lower byte where they part, else 2.
(closed (lower-first x y)
  (let (s (& (ctz (^ x y)) -8)) (- 2 (< (& (>> x s) 255) (& (>> y s) 255)))))
;; What lies behind the end of a text is 0, so a text comes before all that go on from it.
(rare (str-less (a val) (b val)) (if (and JS (or (view? a) (view? b))) (str-less (flat a) (flat b)) (and JS (either-wide? a b)) (wide-less a b) (bytes-less a b)))
(rare (bytes-less (a val) (b val)) (let (ba (load1 a BYTES) bb (load1 b BYTES)) (if (!= ba bb) (< ba bb) (str-less-on a b))))
(rare (str-less-on (a val) (b val))
  (let (way (parted (+ (int a) BYTES) (+ (int b) BYTES) (- (min (size-of a) (size-of b)) BYTES) 1)) (if way (= way 1) (< (str-len a) (str-len b)))))
