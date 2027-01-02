;; TYPED ARRAYS. To all others one is an object like any. Its list says that it is typed: it counts no elements, so whoever looks for one finds none there and asks
;; here (`beside` and `list-beyond` in rt/table.qc). Behind what every list begins with it has: the bytes 16, the ArrayBuffer if somebody asked for it 24, where it
;; begins 32, how many elements 40, how many bytes 48, its kind 56. An ArrayBuffer and a DataView have such a list, too, without elements.
;; THE BYTES are a block of their own that all who see them share: how many there are 8, and from 16 on themselves. So do those of a memory of WebAssembly lie.
(use "core/bytes.qc")
(def V-BYTES 16) (def V-BUFFER 24) (def V-FROM 32) (def V-SPAN 48) (def V-KIND 56)
(def VIEW-WORDS 6)
(def K-CLAMPED 3) (def K-SINGLE 8) (def K-DOUBLE 9) (def K-BIG64 10) (def K-BIGU64 11) (def K-LAST-ELEMENTS 11)
(def SHIFTS 16688384)   ; of each kind two bits: how often a byte doubles to one of its elements
(def (kind-shift k) (& (>> SHIFTS (<< k 1)) 3))
;; Where element I stands. Whatever makes an object may move the bytes, so nobody keeps this.
(def (view-place (l val) i k) (pointer (+ (int (loadv l V-BYTES)) 16 (load8 l V-FROM) (<< i (kind-shift k)))))
(def (number-seen-there (x num)) val (if (f= x x) (num-val x) (num-val (num F-NAN))))   ; the bits of what is no number could be those of any value
(def (view-read-plain p k) val
  (if (>= k K-SINGLE)
      (number-seen-there (num (if (= k K-DOUBLE) (load8 p 0) (f32 (load4 p 0) 0))))
    (>= k 6) (int-val (if (= k 6) (sx (load4 p 0) 32) (load4 p 0)))
    (>= k 4) (int-val (if (= k 4) (sx (load2 p 0) 16) (load2 p 0)))
    (int-val (if (= k 1) (sx (load1 p 0) 8) (load1 p 0)))))
(def (view-read p k) val
  (if (>= k K-BIG64) (if (= k K-BIG64) (big-of (load8 p 0)) (big-of-word (load8 p 0)))
    (view-read-plain p k)))
;; V as the bits of an element. That may ask an object, which may do anything.
(def (view-bits k (v val))
  (if (>= k K-SINGLE) (case k K-DOUBLE (int (as-float (js-number v))) K-SINGLE (f32 (int (as-float (js-number v))) 1) (big-low (js-to-big v)))
    (= k K-CLAMPED) (near-byte (as-float (js-number v))) (js-bits-in v)))
(def (near-byte (x num))
  (if (not (f< 0.0 x)) 0 (not (f< x 255.0)) 255
    (let (n (trunc x) d (f- x (float n))) (if (f< d 0.5) n (f< 0.5 d) (+ n 1) (+ n (& n 1))))))
(def (view-write p k w) (if (> k K-SINGLE) (store8 p 0 w) (>= k 6) (store4 p 0 w) (>= k 4) (store2 p 0 w) (store1 p 0 w)))
(rare (typed-get-plain (l val) i) val (if (u< i (typed-count l)) (let (k (load8 l V-KIND)) (view-read-plain (view-place l i k) k)) (val 0)))
(rare (typed-get (l val) i) val (if (u< i (typed-count l)) (let (k (load8 l V-KIND)) (view-read (view-place l i k) k)) (val 0)))
(rare (typed-set (l val) i (v val)) (let (k (load8 l V-KIND) w (view-bits k v)) (if (u< i (typed-count l)) (do (view-write (view-place l i k) k w) 0) 0)))

;; Code that is made while the program runs knows by an example of which kind they are here, and reads and writes them in place.
(def (view-known (list val)) (facts-say F-VIEW (val 0) list))
(def (view-is? (list val) i k) (and k (typed? list) (= (load8 list V-KIND) k) (u< i (typed-count list))))
(def (view-takes? k (v val)) (if (or (>= k K-SINGLE) (= k K-CLAMPED)) (number? v) (int? v)))
(def (view-put (list val) i k (v val)) (view-write (view-place list i k) k (if (or (>= k K-SINGLE) (= k K-CLAMPED)) (view-bits k v) (int-of v))))
(ahead (view-read-in (list val) i k) val (view-read (view-place list i k) k))
(ahead (view-put-in (list val) i k (v val)) (view-put list i k v))

(closed (bytes-new n) val (let (b (allocate-wide K-STR HEAP PLAIN (+ 16 (align8 n)) 8)) (do (store8 b 8 n) b)))
;; T sees N elements of this kind from byte AT of what B sees, or new ones.
(closed (js-view (f val) (self val) (t val) (b val) (at val) (n val) (kind val)) val
  (let (k (int-of kind) n (js-integer n) bytes (if (= b 0) (bytes-new (<< n (kind-shift k))) (loadv (list-of b) V-BYTES)) l (new-list-at HEAP VIEW-WORDS))
    (store4 l 12 (| TYPED KEYS-AHEAD)) (store8 l V-BYTES bytes) (store8 l V-BUFFER (if (and k (!= b 0)) b (val 0))) (store8 l V-FROM (js-integer at))
    (store8 l V-COUNT (if (u< (- k 1) K-LAST-ELEMENTS) n 0)) (store8 l V-SPAN (if k (<< n (kind-shift k)) (load8 bytes 8))) (store8 l V-KIND k)
    (let (had (list-of t)) (if (lies-in-table? (load8 had 0)) (do (store4 t 2 (- (int had) (int t))) (store2 had 0 (header K-ARRAY 2 0)))))
    (list-set t l) (if (and k (!= b 0)) (let (seen (loadv (list-of b) V-BUFFER)) (if (!= seen 0) (raw-set seen t (val TRUE))))) t))
(def (view-of (x val)) val (if (and (table? x) (typed? (list-of x))) (list-of x) (val 0)))
;; What is known of X if it is such an object: its kind 0, where it begins 1, how many bytes 2, its ArrayBuffer 4, which this may also set.
(closed (js-view-of (f val) (self val) (x val) (what val) (new val)) val
  (let (l (view-of x))
    (if (= l 0) l
      (case (int-of what) 0 (int-val (load8 l V-KIND)) 1 (int-val (load8 l V-FROM)) 2 (int-val (load8 l V-SPAN))
        3 (if (and (> (load8 l V-KIND) 0) (<= (load8 l V-KIND) K-LAST-ELEMENTS)) (val TRUE) (val FALSE))
        5 (if (and (>= (load8 l V-KIND) K-BIG64) (<= (load8 l V-KIND) K-LAST-ELEMENTS)) (val TRUE) (val FALSE))
        (do (if (!= new 0) (store8 l V-BUFFER new)) (loadv l V-BUFFER))))))
(def (js-kind-size (f val) (self val) (k val)) val (int-word (<< 1 (kind-shift (int-of k)))))
;; N elements of FROM on as they are, if both kinds have the same bits for a number.
(def (bits-agree? a b) (or (= a b) (> (min a b) K-DOUBLE) (and (< (max a b) K-SINGLE) (!= a K-CLAMPED) (= (kind-shift a) (kind-shift b)))))
(closed (js-moved (f val) (self val) (to val) (i val) (from val) (j val) (n val)) val
  (let (a (view-of to) b (view-of from) k (if (= a 0) 0 (load8 a V-KIND)))
    (if (or (= b 0) (not (bits-agree? k (load8 b V-KIND)))) (val FALSE)
      (let (shift (kind-shift k) i (<< (js-integer i) shift) j (<< (js-integer j) shift) n (min (<< (js-integer n) shift) (min (- (load8 a V-SPAN) i) (- (load8 b V-SPAN) j))))
        (if (> n 0) (bytes-moved (view-place a i 0) (view-place b j 0) n)) (val TRUE)))))
;; The bytes that text X says in base64, into TO: how many, or -1 if it has other letters.
(def (six-bits c) (case (ascii-letter-case c) 0 (case c '+' 62 '/' 63 (if (u< (- c '0') 10) (+ c 4) -1)) 1 (- c 'A') (- c 71)))
(def (ascii-letter-case c) (if (u< (- c 'A') 26) 1 (u< (- c 'a') 26) 2 0))
(closed (js-from-64 (f val) (self val) (x val) (to val)) val
  (let (x (flat x) n (units x) l (view-of to) p (int (view-place l 0 0)) most (load8 l V-SPAN))
    (rec go (i 0 bits 0 have 0 at 0)
      (let (c (if (< i n) (unit-at x i) '='))
        (if (or (= i n) (and (= c '=') (>= i (- n 2)))) (int-word at)
          (case c (' ' 9 10 12 13) 1 0) (go (+ i 1) bits have at)
          (let (v (six-bits c) bits (| (<< (& bits 63) 6) v) have (+ have 6))
            (if (< v 0) (int-word -1) (< have 8) (go (+ i 1) bits have at)
              (>= at most) (int-word -1)
              (do (store1 (+ p at) 0 (>> bits (- have 8))) (go (+ i 1) bits (- have 8) (+ at 1))))))))))
;; A DataView: an element of any kind at any byte, the largest part first if nobody asks for the smallest.
(def (bytes-turned p size) (let (w (fresh 8)) (do (rec go (i 0) (if (< i size) (do (store1 (+ w i) 0 (load1 (+ p (- size i 1)) 0)) (go (+ i 1))))) w)))
(closed (js-looked (f val) (self val) (x val) (at val) (kind val) (little val)) val
  (let (k (int-of kind) p (view-place (view-of x) (int-of at) 0)) (view-read (if (lua-truth little) p (bytes-turned p (<< 1 (kind-shift k)))) k)))
(closed (js-put-in (f val) (self val) (x val) (at val) (kind val) (little val) (v val)) val
  (let (k (int-of kind) bits (fresh 8) size (<< 1 (kind-shift k)))
    (do (store8 bits 0 (view-bits k v)) (bytes-moved (view-place (view-of x) (int-of at) 0) (if (lua-truth little) bits (bytes-turned bits size)) size) (val 0))))
;; What file PATH holds: as a text, or as what ArrayBuffer TO sees. Undefined if it can't be read. Without a PATH: what the file is called that is read now.
(closed (js-file-read (f val) (self val) (path val) (to val) (early val)) val
  (if (= path 0) (str-part (loadv ROOTS R-CHUNK) 1 (- (str-len (loadv ROOTS R-CHUNK)) 1))
  (let (fd (do (if (= early 0) (only-at-run)) (sys OPEN-AS (+ (int (path-of path)) BYTES) 0 0)) size (if (< fd 0) fd (sys 8 fd 0 2)))
    (if (< size 0) (do (if (>= fd 0) (sys 3 fd)) (val 0))
      (let (s (do (sys 8 fd 0 0) (if (= to 0) (str-room size) (bytes-new size)))
            read (rec go (at 0) (let (n (if (< at size) (sys 0 fd (+ (int s) BYTES at) (- size at)) 0)) (if (> n 0) (go (+ at n)) (+ at n)))))
        (do (sys 3 fd)
            (if (!= read size) (val 0)
              (= to 0) (utf8-part s 0 size)
              (let (l (list-of to)) (do (store8 l V-BYTES s) (store8 l V-SPAN size) to)))))))))
