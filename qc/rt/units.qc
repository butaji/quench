;; WHAT A TEXT OF JAVASCRIPT CONSISTS OF: units of 16 bits. One whose units are all below 128 has a byte for each, and is what it is in Lua;
;; any other has two bytes for each and a byte 255 at its end, where UTF-8 never has one. So each text has one form only, and what compares, hashes and keeps bytes
;; serves both. Files and sources are UTF-8.
(def (wide? (s val)) (if JS (= (load1 (+ (int s) (str-len s)) (- BYTES 1)) 255) 0))
(def (units (s val)) (let (n (str-len s)) (if (wide-text? s) (>> n 1) n)))
(def (wide-text? (s val)) (if (view? s) (& (view-at s) 1) (wide? s)))
(def (wide-at (s val) i) (load2 (+ (int s) BYTES (<< i 1)) 0))
(def (unit-at (s val) i) (if (wide? s) (wide-at s i) (str-byte s i)))
(def (either-wide? (a val) (b val)) (or (wide? a) (wide? b)))
(def (wide-ends (r val) n) (do (store4 r 8 (+ (<< n 1) 1)) (store1 (+ (int r) (<< n 1)) BYTES 255)))
(def (wide-room n) val (let (s (str-room (+ (<< n 1) 1))) (do (wide-ends s n) s)))
(def (wide-put (r val) i u) (store2 (+ (int r) BYTES (<< i 1)) 0 u))
;; How many of N units at P are below 128 before one isn't.
(closed (low-units p n)
  (rec go (i 0 q p)
    (if (and (<= (+ i 16) n)
             (= (& (| (| (load8 q 0) (load8 q 8))
                      (| (load8 q 16) (load8 q 24)))
                   -35747867511423104) 0)) (go (+ i 16) (+ q 32))
      (and (<= (+ i 4) n) (= (& (load8 q 0) -35747867511423104) 0)) (go (+ i 4) (+ q 8))
      (and (< i n) (< (load2 q 0) 128)) (go (+ i 1) (+ q 2)) i)))
;; Those as bytes, and N bytes as units.
(def (pack4 w) (let (w (& (| w (>> w 8)) 0x0000ffff0000ffff)) (& (| w (>> w 16)) 0xffffffff)))
(closed (units-packed to p n)
  (if SCAN-WIDE
    (let (end (+ to n))
      (rec go (d to q p) (if (< d end) (do (store1 d 0 (load2 q 0)) (go (+ d 1) (+ q 2))))))
    (rec go (i 0 q p d to)
      (if (<= (+ i 8) n) (do (store8 d 0 (if PACKS (int (i16x8-pack (load8 q 0) (load8 q 8))) (| (pack4 (load8 q 0)) (<< (pack4 (load8 q 8)) 32)))) (go (+ i 8) (+ q 16) (+ d 8)))
        (<= (+ i 4) n) (do (store4 d 0 (pack4 (load8 q 0))) (go (+ i 4) (+ q 8) (+ d 4)))
        (< i n) (do (store1 d 0 (load2 q 0)) (go (+ i 1) (+ q 2) (+ d 1)))))))
(closed (bytes-spread to p n)
  (rec go (i 0)
    (if (<= (+ i 4) n) (let (w (load4 (+ p i) 0) w (& (| w (<< w 16)) 0x0000ffff0000ffff)) (do (store8 (+ to (<< i 1)) 0 (& (| w (<< w 8)) 0x00ff00ff00ff00ff)) (go (+ i 4))))
      (< i n) (do (store2 (+ to (<< i 1)) 0 (load1 (+ p i) 0)) (go (+ i 1))))))
;; N units of S from FROM on go into the wide text R behind AT others.
(closed (units-in (r val) at (s val) from n)
  (if (wide? s) (copy (+ (int r) BYTES (<< at 1)) (+ (int s) BYTES (<< from 1)) (<< n 1))
    (bytes-spread (+ (int r) BYTES (<< at 1)) (+ (int s) BYTES from) n)))
(closed (wide-part (s val) from n) val
  (if (= n 0) (empty-str)
    (= (low-units (+ (int s) BYTES (<< from 1)) n) n) (if (= n 1) (letter (wide-at s from)) (let (r (str-room n)) (do (units-packed (+ (int r) BYTES) (+ (int s) BYTES (<< from 1)) n) r)))
    (let (r (wide-room n)) (do (units-in r 0 s from n) r))))
(def (units-part (s val) from n) val (if (view? s) (view-part s from n) (wide? s) (wide-part s from n) (str-part s from n)))
(closed (wide-join (a val) (b val)) val
  (let (n (units a) m (units b)) (if (= n 0) b (= m 0) a (let (r (wide-room (+ n m))) (do (units-in r 0 a 0 n) (units-in r n b 0 m) r)))))
(def (unit-text u) val (if (u< u 128) (letter u) (let (r (wide-room 1)) (do (wide-put r 0 u) r))))
(closed (widened (s val)) val (if (wide? s) s (let (n (units s) r (wide-room n)) (do (units-in r 0 s 0 n) r))))
(closed (wide-less (a val) (b val))
  (let (n (units a) m (units b)) (rec go (i 0) (if (= i m) 0 (= i n) 1 (let (x (unit-at a i) y (unit-at b i)) (if (= x y) (go (+ i 1)) (< x y)))))))
;; Where P begins in S from I on, or -1: one of them is wide.
(closed (wide-find (s val) (p val) i)
  (let (n (units p) end (- (units s) n))
    (if (wide? s)
      (rec go (i i) (if (> i end) -1 (rec same (k 0) (or (= k n) (and (= (wide-at s (+ i k)) (unit-at p k)) (same (+ k 1))))) i (go (+ i 1)))) -1)))
;; UTF-8
(def (utf8-size c) (if (< c 128) 1 (< c 0x800) 2 (< c 0x10000) 3 (< c 0x200000) 4 (< c 0x4000000) 5 6))
(def (goes-on? c) (= (& c 0xc0) 0x80))
;; the code at place i of s and how long it is, as code * 8 + length; -1 if none is written there rightly
(closed (utf8-code p left lax)
  (let (c (if (> left 0) (load1 p 0) 0) n (if (< c 128) 1 (< c 0xc0) 0 (< c 0xe0) 2 (< c 0xf0) 3 (< c 0xf8) 4 (< c 0xfc) 5 (< c 0xfe) 6 0))
    (if (= n 1) (+ (* c 8) 1) (or (= n 0) (> n left)) -1
      (rec go (k 1 x (& c (>> 0x7f n)))
        (if (= k n) (if (or (!= (utf8-size x) n) (and (not lax) (or (> x 0x10ffff) (u< (- x 0xd800) 0x800)))) -1 (+ (* x 8) n))
          (goes-on? (load1 (+ p k) 0)) (go (+ k 1) (| (<< x 6) (& (load1 (+ p k) 0) 63)))
          -1)))))
(closed (utf8 p v)
  (if (< v 128) (do (store1 p 0 v) 1)
    (let (n (utf8-size v))
      (rec go (i (- n 1) v v)
        (if (= i 0) (do (store1 p 0 (| v (& 0xff (<< 0xff (- 8 n))))) n)
          (do (store1 (+ p i) 0 (| 128 (& v 63))) (go (- i 1) (>> v 6))))))))
(def SWAR-ONES 0x0101010101010101)
(def SWAR-HIGH 0x8080808080808080)
(def (two-units? c) (> c 0xffff))
(def (unit-of c second) (if (not (two-units? c)) c second (+ 0xdc00 (& c 1023)) (+ 0xd800 (>> (- c 0x10000) 10))))
;; How many of N bytes at P are below 128 before one isn't.
(closed (low-bytes p n)
  (rec go (i 0)
    (if (and (<= (+ i 8) n) (= (& (load8 (+ p i) 0) SWAR-HIGH) 0)) (go (+ i 8))
      (and (< i n) (< (load1 (+ p i) 0) 128)) (go (+ i 1)) i)))
(def (no-ascii? p n) (!= (low-bytes p n) n))
;; What is written there, as code * 8 + length. A byte that belongs to no letter stands for U+FFFD, and a half of a pair for itself.
(def (utf8-step p left) (let (w (utf8-code p left 1)) (if (or (< w 0) (> w (<< 0x110000 3))) (+ (<< 0xfffd 3) 1) w)))
;; The text that N bytes of UTF-8 at P, which don't move, or those of text S from FROM on, stand for.
(closed (read-wide p n (s val) from) val
  (let (many (rec go (i 0 k 0)
               (let (low (low-bytes (+ p i) (- n i)) i (+ i low) k (+ k low)) (if (>= i n) k (let (w (utf8-step (+ p i) (- n i))) (go (+ i (& w 7)) (+ k 1 (two-units? (>> w 3))))))))
        r (wide-room many) p (if (= s 0) p (+ (int s) BYTES from)))
    (rec go (i 0 k 0)
      (let (low (low-bytes (+ p i) (- n i)))
        (bytes-spread (+ (int r) BYTES (<< k 1)) (+ p i) low)
        (let (i (+ i low) k (+ k low))
          (if (>= i n) r
            (let (w (utf8-step (+ p i) (- n i)) c (>> w 3))
              (wide-put r k (unit-of c 0)) (if (two-units? c) (wide-put r (+ k 1) (unit-of c 1))) (go (+ i (& w 7)) (+ k 1 (two-units? c))))))))))
(def (utf8-text p n) val (if (and JS (no-ascii? p n)) (read-wide p n (val 0) 0) (str-of p n)))
(def (utf8-part (s val) from n) val (if (and JS (no-ascii? (+ (int s) BYTES from) n)) (read-wide (+ (int s) BYTES from) n s from) (str-part s from n)))
;; The code of the letter at place I of a text.
(def (code-at (s val) i)
  (let (u (unit-at s i) v (if (and (= (& u 0xfc00) 0xd800) (< (+ i 1) (units s))) (unit-at s (+ i 1)) 0)) (if (= (& v 0xfc00) 0xdc00) (+ 0x10000 (<< (& u 1023) 10) (& v 1023)) u)))
;; The bytes of text S in UTF-8. Half a pair gives U+FFFD in what others read; what we read again keeps it (LONE).
(closed (write-wide (s val) lone) val
  (let (n (units s))
    (rec go (i 0 k 0 r (val 0))
      (if (< i n)
        (let (c (code-at s i) c (if (and (not lone) (= (& c 0x1ff800) 0xd800)) 0xfffd c)) (do (if r (utf8 (+ (int r) BYTES k) c)) (go (+ i 1 (two-units? c)) (+ k (utf8-size c)) r)))
        r r (go 0 0 (str-room k))))))
(def (bytes-written (s val) lone) val (if (wide? s) (write-wide s lone) s))
