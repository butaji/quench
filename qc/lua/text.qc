;; TEXTS AND PATTERNS: what the library does with strings. A string may move whenever an object is made, so only `matched`, which makes none, uses addresses.
(use "lua/lib.qc")
(def (text-from i n) (if (> i 0) i (= i 0) 1 (< (+ n i) 0) 1 (+ n i 1)))
(def (text-to j n) (if (> j n) n (>= j 0) j (+ n j 1)))
(def (int-or i name (v val) other) (if (= v 0) other (need-int i name v)))
(def (byte-val c) val (int-word c))

(closed (cased (s val) from) val
  (let (n (str-len s))
    (if (= n 1) (letter (other-case (str-byte s 0) from))
      (let (r (str-part s 0 n)) (rec go (i 0) (if (< i n) (do (store1 (+ (int r) i) BYTES (other-case (str-byte r i) from)) (go (+ i 1))) r))))))
(def (other-case c from) (if (u< (- c from) 26) (^ c 32) c))
(apart (lib-lower (f val) (a val)) val (cased (need-text 1 "lower" a) 'A'))
(apart (lib-upper (f val) (a val)) val (cased (need-text 1 "upper" a) 'a'))
(def (lib-len (f val) (a val)) val (int-word (str-len (need-text 1 "len" a))))
(apart (lib-reverse (f val) (a val)) val
  (let (s (need-text 1 "reverse" a) n (str-len s))
    (if (<= n 1) s
      (let (r (str-room n)) (rec go (i 0) (if (< i n) (do (store1 (+ (int r) i) BYTES (str-byte s (- n 1 i))) (go (+ i 1))) r))))))
(def (lib-sub (f val) (a val) (b val) (c val)) val
  (let (s (need-text 1 "sub" a) n (str-len s) i (need-int 2 "sub" b) j (if (= b c) i (= c 0) -1 (need-int 3 "sub" c)))
    (known-as K-STR
      (if (and (= b c) (u< (- i 1) n)) (letter (str-byte s (- i 1)))
        (let (i (text-from i n) j (text-to j n))
          (str-part s (- i 1) (max 0 (- (+ j 1) i))))))))
(def (lib-byte (f val) (a val) (b val) (c val)) val
  (let (s (need-text 1 "byte" a) n (str-len s) i (int-or 2 "byte" b 1))
    (if (and (= c 0) (u< (- i 1) n)) (byte-val (str-byte s (- i 1))) (bytes-of s (text-from i n) (text-to (int-or 3 "byte" c i) n)))))
(closed (bytes-of (s val) i j) val
  (if (> i j) (lua-nothing)
    (let (n (+ (- j i) 1) l (fresh-list n)) (rec go (k 0) (if (< k n) (do (list-put l k (byte-val (str-byte s (+ i k -1)))) (go (+ k 1))) l)))))
(apart (lib-char (f val) (l val)) val
  (let (n (list-count l))
    (do
      (rec go (i 0) (if (< i n) (do (if (u< (need-int (+ i 1) "char" (list-at l i)) 256) 0 (wrong-argument (+ i 1) "char" (str-text "value out of range"))) (go (+ i 1)))))
      (if (= n 1) (letter (as-int (list-at l 0) UNNAMED))
        (let (r (str-room n)) (rec go (i 0) (if (< i n) (do (store1 (+ (int r) i) BYTES (as-int (list-at l i) UNNAMED)) (go (+ i 1))) r)))))))
(def MOST-PACKED (<< 1 31))
(apart (lib-rep (f val) (a val) (b val) (c val)) val
  (let (s (need-text 1 "rep" a) times (need-int 2 "rep" b) between (if (= c 0) (str-text "") (need-text 3 "rep" c)) n (str-len s) m (str-len between) one (+ n m))
    (if (or (<= times 0) (and (= one 0))) (str-text "")
      (= times 1) s
      (>= times (/ MOST-PACKED one)) (fails "resulting string too large")
      (let (size (- (* one times) m))
        (if (= size 1) (if n s between)
          (let (r (str-room size) at (+ (int r) BYTES))
            (do
              (copy at (+ (int s) BYTES) n) (if (> size n) (copy (+ at n) (+ (int between) BYTES) m))
              ;; what is there already is copied behind itself, twice as much each time
              (rec go (have one) (if (< have size) (do (copy (+ at have) at (min have (- size have))) (go (* 2 have)))))
              r)))))))

;; A MATCH. The words at m: text and its length, pattern and its length, how many captures have begun, and for each where it starts and how long it is.
(def OPEN-CAPTURE -1) (def POSITION -2) (def MOST-CAPTURES 32)
(def MATCH-DEPTH (+ 40 (* 16 MOST-CAPTURES)))      ; how many of `matched` stand in one another
(def MOST-MATCHED 200)
(def MATCH-SIZE (+ MATCH-DEPTH 8))
(def (s-at m i) (load1 (+ (load8 m 0) i) 0))
(def (p-at m i) (load1 (+ (load8 m 16) i) 0))
(def (s-end m) (load8 m 8))
(def (p-end m) (load8 m 24))
(def (captures m) (load8 m 32))
(def (capture m i) (+ m 40 (<< i 4)))
(def (match-on m (s val) (p val) skip)
  (do (store8 m 0 (+ (int s) BYTES)) (store8 m 8 (str-len s)) (store8 m 16 (+ (int p) BYTES skip)) (store8 m 24 (- (str-len p) skip)) (store8 m 32 0) (store8 m MATCH-DEPTH 0) m))
(def (between? c a b) (<= (u< (- b a) (- c a)) 0))
(def (alpha? c) (u< (- (| c 32) 'a') 26))
(def (plain-sign? c) (and (u< (- c 33) 94) (not (alpha? c)) (not (digit? c))))
(def (in-class? c kind)
  (let (yes (case (| kind 32)
              'a' (alpha? c) 'd' (digit? c) 'l' (u< (- c 'a') 26) 'u' (u< (- c 'A') 26) 's' (white c) 'w' (or (alpha? c) (digit? c))
              'x' (>= (hex-digit c) 0) 'p' (plain-sign? c) 'c' (or (u< c 32) (= c 127)) 'g' (u< (- c 33) 94) 'z' (= c 0) -1))
    (if (= yes -1) (= c kind) (= (& kind 32) 0) (= yes 0) (!= yes 0))))
;; where the item at p ends, and whether it takes c
(closed (item-end m p)
  (let (c (p-at m p) p (+ p 1))
    (if (= c '%') (if (>= p (p-end m)) (int (fails "malformed pattern (ends with '%')")) (+ p 1))
      (!= c '[') p
      (rec go (p (if (and (< p (p-end m)) (= (p-at m p) '^')) (+ p 1) p) first 1)
        (if (>= p (p-end m)) (int (fails "malformed pattern (missing ']')"))
          (let (c (p-at m p))
            (if (and (= c ']') (not first)) (+ p 1)
              (= c '%') (if (>= (+ p 1) (p-end m)) (int (fails "malformed pattern (missing ']')")) (go (+ p 2) 0))
              (go (+ p 1) 0))))))))
(def (in-set? m c p end)     ; p: at the [, end: behind the ]
  (let (not- (= (p-at m (+ p 1)) '^') last (- end 1))
    (rec go (p (+ p 1 not-))
      (if (>= p last) not-
        (let (k (p-at m p))
          (if (= k '%') (if (in-class? c (p-at m (+ p 1))) (not not-) (go (+ p 2)))
            (and (< (+ p 2) last) (= (p-at m (+ p 1)) '-')) (if (between? c k (p-at m (+ p 2))) (not not-) (go (+ p 3)))
            (= k c) (not not-)
            (go (+ p 1))))))))
(def (accepts? m s p end)
  (and (< s (s-end m))
    (let (c (s-at m s) k (p-at m p))
      (if (= k '.') 1 (= k '%') (in-class? c (p-at m (+ p 1))) (= k '[') (in-set? m c p end) (= k c)))))
(closed (longest m s p end)
  (rec go (e (rec far (e s) (if (accepts? m e p end) (far (+ e 1)) e)))
    (if (< e s) -1 (let (r (matched m e (+ end 1))) (if (>= r 0) r (go (- e 1)))))))
(closed (shortest m s p end)
  (rec go (s s) (let (r (matched m s (+ end 1))) (if (>= r 0) r (accepts? m s p end) (go (+ s 1)) -1))))
(closed (balanced m s p)
  (if (>= (+ p 1) (p-end m)) (int (fails "malformed pattern (missing arguments to '%b')"))
    (or (>= s (s-end m)) (!= (s-at m s) (p-at m p))) -1
    (let (open (p-at m p) shut (p-at m (+ p 1)))
      (rec go (s (+ s 1) depth 1)
        (if (>= s (s-end m)) -1
          (let (c (s-at m s)) (if (= c shut) (if (= depth 1) (+ s 1) (go (+ s 1) (- depth 1))) (= c open) (go (+ s 1) (+ depth 1)) (go (+ s 1) depth))))))))
(closed (began m s p what)
  (let (n (captures m))
    (if (>= n MOST-CAPTURES) (int (fails "too many captures"))
      (do (store8 (capture m n) 0 s) (store8 (capture m n) 8 what) (store8 m 32 (+ n 1))
          (let (r (matched m s p)) (do (if (< r 0) (store8 m 32 (- (captures m) 1))) r))))))
(closed (capture-ended m s p)
  (let (l (rec go (i (- (captures m) 1)) (if (< i 0) (int (fails "invalid pattern capture")) (= (load8 (capture m i) 8) OPEN-CAPTURE) i (go (- i 1)))) at (capture m l))
    (do (store8 at 8 (- s (load8 at 0))) (let (r (matched m s p)) (do (if (< r 0) (store8 at 8 OPEN-CAPTURE)) r)))))
(closed (said-again m s c)
  (let (l (- c '1'))
    (if (or (< l 0) (>= l (captures m)) (= (load8 (capture m l) 8) OPEN-CAPTURE))
        (int (complain (str-join (str-text "invalid capture index %") (int-text (+ l 1)))))
      (let (from (load8 (capture m l) 0) n (load8 (capture m l) 8))
        (if (or (< n 0) (> n (- (s-end m) s))) -1
          (rec go (i 0) (if (= i n) (+ s n) (= (s-at m (+ from i)) (s-at m (+ s i))) (go (+ i 1)) -1)))))))
;; Where the match of the pattern from p on ends that starts at s, or -1.
(closed (matched m s p)
  (let (deep (load8 m MATCH-DEPTH)) (do (if (>= deep MOST-MATCHED) (fails "pattern too complex")) (store8 m MATCH-DEPTH (+ deep 1)) (let (r (matched-from m s p)) (do (store8 m MATCH-DEPTH deep) r)))))
(def (matched-from m s p)
  (rec go (s s p p)
    (if (= p (p-end m)) s
      (let (c (p-at m p) next (if (< (+ p 1) (p-end m)) (p-at m (+ p 1)) 0))
        (if (= c '(') (if (= next ')') (began m s (+ p 2) POSITION) (began m s (+ p 1) OPEN-CAPTURE))
          (= c ')') (capture-ended m s (+ p 1))
          (and (= c '$') (= (+ p 1) (p-end m))) (if (= s (s-end m)) s -1)
          (and (= c '%') (= next 'b')) (let (s (balanced m s (+ p 2))) (if (< s 0) s (go s (+ p 4))))
          (and (= c '%') (= next 'f'))
            (let (p (+ p 2))
              (if (or (>= p (p-end m)) (!= (p-at m p) '[')) (int (fails "missing '[' after '%f' in pattern"))
                (let (end (item-end m p))
                  (if (and (not (in-set? m (if (= s 0) 0 (s-at m (- s 1))) p end)) (in-set? m (if (= s (s-end m)) 0 (s-at m s)) p end)) (go s end) -1))))
          (and (= c '%') (digit? next)) (let (s (said-again m s next)) (if (< s 0) s (go s (+ p 2))))
          (let (end (item-end m p) how (if (< end (p-end m)) (p-at m end) 0))
            (case how
              '*' (longest m s p end)
              '-' (shortest m s p end)
              '+' (if (accepts? m s p end) (longest m (+ s 1) p end) -1)
              '?' (let (r (if (accepts? m s p end) (matched m (+ s 1) (+ end 1)) -1)) (if (>= r 0) r (go s (+ end 1))))
              (if (accepts? m s p end) (go (+ s 1) end) -1))))))))
;; capture i of a match from..to; the whole match counts as the first one if there is none. S is the text, which may have moved by now.
(def (capture-of m i (s val) from to) val
  (if (>= i (captures m)) (if (= i 0) (str-part s from (- to from)) (complain (str-join (str-text "invalid capture index %") (int-text (+ i 1)))))
    (let (at (load8 (capture m i) 0) n (load8 (capture m i) 8))
      (if (= n POSITION) (int-word (+ at 1)) (= n OPEN-CAPTURE) (fails "unfinished capture") (str-part s at n)))))
(closed (captured m (s val) from to (l val)) val       ; all of them, behind what is in l
  (let (n (max (captures m) (= (list-count l) 0)))
    (if (and (= n 1) (= (list-count l) 0)) (capture-of m 0 s from to)
      (let (l (part-to (list-room (+ (list-count l) n)) l 0))
        (rec go (i 0) (if (< i n) (do (list-add l (capture-of m i s from to)) (go (+ i 1))) l))))))
(def (special? c) (case c ('^' '$' '*' '+' '?' '.' '(' '[' '%' '-') 1 0))
(def (plain-text? (p val)) (rec go (i 0) (if (= i (str-len p)) 1 (special? (str-byte p i)) 0 (go (+ i 1)))))
(def (byte-at-or-end at i end c)
  (if (>= i end) end (- (scan-text (+ at i) (+ at end) c 0 0) at)))
;; Removing a single byte has a known output size before any allocation.
;; No match keeps the input. No pointer into it survives allocation.
(closed (without-byte (s val) c) val
  (let (n (str-len s) src (+ (int s) BYTES) first (byte-at-or-end src 0 n c))
    (if (= first n) (known-as K-STR s)
      (let (out (str-room n) src (+ (int s) BYTES) dst (+ (int out) BYTES))
        (if (> first 0) (if (< first 8) (store8 dst 0 (few-bytes s 0 first)) (copy-over dst src first)))
        (let (size (if (< n 64)
                     (rec fill-short (i (+ first 1) j first)
                       (if (>= i n) j
                         (let (b (load1 src i))
                           (if (= b c) (fill-short (+ i 1) j)
                             (do (store1 dst j b) (fill-short (+ i 1) (+ j 1)))))))
                     (rec fill (i (+ first 1) j first)
                       (if (>= i n) j
                         (let (hit (byte-at-or-end src i n c) span (- hit i))
                           (if (> span 0) (copy (+ dst j) (+ src i) span))
                           (if (= hit n) (+ j span) (fill (+ hit 1) (+ j span))))))))
          (do (if (< size n) (clear-bytes (+ dst size) (- (str-size n) BYTES size)))
              (store8 out 8 size) out))))))
;; where text p stands in s from i on, or -1
(closed (text-in-many (s val) (p val) i n end)
  (let (at (+ (int s) BYTES) by (+ (int p) BYTES))
    ;; Try the other end first when the initial byte repeats.
    ;; Every match must agree at every offset. A failed comparison gives
    ;; the next byte to search for, without building a skip table.
    (rec go (i i probe (if (and (> n 2) (= (load1 by 0) (load1 by 1))) (- n 1) 0))
      (let (i (byte-at-or-end (+ at probe) i end (load1 by probe)))
        (if (= i end) -1
          (let (k (rec same (k 0)
                     (if (<= (+ k 8) n)
                       (let (diff (^ (load8 (+ at i k) 0) (load8 by k)))
                         (if diff (+ k (>> (ctz diff) 3)) (same (+ k 8))))
                       (or (= k n) (!= (load1 (+ at i k) 0) (load1 by k))) k
                       (same (+ k 1)))))
            (if (= k n) i (go (+ i 1) k))))))))
(def (text-in (s val) (p val) i)
  (let (n (str-len p) end (+ (- (str-len s) n) 1))
    (if (= n 0) (if (>= i end) -1 i)
      (= n 1) (let (hit (byte-at-or-end (+ (int s) BYTES) i end (str-byte p 0))) (if (= hit end) -1 hit))
      (text-in-many s p i n end))))
(apart (found-pattern (s val) (p val) i find) val
  (let (n (str-len s) fixed (and (> (str-len p) 0) (= (str-byte p 0) '^')) m (match-on (fresh MATCH-SIZE) s p fixed))
    (rec go (i i)
      (let (e (do (store8 m 32 0) (matched m i 0)))
        (if (>= e 0) (if find (if (captures m) (captured m s i e (list-2 (int-word (+ i 1)) (int-word e))) (list-2 (int-word (+ i 1)) (int-word e))) (captured m s i e (lua-nothing)))
          (or fixed (>= i n)) (val 0)
          (go (+ i 1)))))))
(late (found-in (s val) (p val) from plain find first) val
  (let (n (str-len s) i (- (text-from from n) 1))
    (if (> i n) (val 0)
      (and find (or plain (plain-text? p))) (let (at (text-in s p i)) (if (< at 0) (val 0) first (int-word (+ at 1)) (list-2 (int-word (+ at 1)) (int-word (+ at (str-len p))))))
      (if first (lua-first (found-pattern s p i find)) (found-pattern s p i find)))))
(def (lib-find (f val) (a val) (b val) (c val) (d val)) val (found-in (need-text 1 "find" a) (need-text 2 "find" b) (int-or 3 "find" c 1) (lua-truth d) 1 0))
(late (lib-find-first (a val) (b val) (c val) (d val)) val (found-in (need-text 1 "find" a) (need-text 2 "find" b) (int-or 3 "find" c 1) (lua-truth d) 1 1))
(apart (lib-match (f val) (a val) (b val) (c val)) val (found-in (need-text 1 "match" a) (need-text 2 "match" b) (int-or 3 "match" c 1) 0 0 0))
;; The function that `gmatch` gives has text, pattern, where to go on and where the last match ended behind its number.
(apart (lib-gmatch (f val) (a val) (b val) (c val)) val
  (let (s (need-text 1 "gmatch" a) p (need-text 2 "gmatch" b) i (- (text-from (int-or 3 "gmatch" c 1) (str-len s)) 1) g (make-closure (number-of (loadv f 16)) 0 4))
    (do (store8 g 16 s) (store8 g 24 p) (store8 g 32 (int-word i)) (store8 g 40 (int-word -1)) g)))
(apart (lib-next-match (f val)) val
  (let (s (loadv f 16) m (match-on (fresh MATCH-SIZE) s (loadv f 24) 0) last (int48 (loadv f 40)))
    (rec go (i (int48 (loadv f 32)))
      (if (> i (str-len s)) (val 0)
        (let (e (do (store8 m 32 0) (matched m i 0)))
          (if (and (>= e 0) (!= e last)) (do (store8 f 32 (int-word e)) (store8 f 40 (int-word e)) (captured m s i e (lua-nothing)))
            (go (+ i 1))))))))
;; What table or function r has for the match from..to, nil if that stays as it is. For any match a text r has itself, in which captures are named.
(closed (instead-of (r val) m (s val) from to) val
  (if (str? r) r
    (let (v (if (table? r) (lua-index r (capture-of m 0 s from to)) (let (l (as-list (captured m s from to (lua-nothing))) was (guards r) v (lua-first (lua-call-list r l))) (do (guards was) v))))
      (if (not (lua-truth v)) (val 0) (or (str? v) (number? v)) (text-of v) (says "invalid replacement value (a " (type-name v) ")")))))
(closed (put-instead (out val) (r val) (v val) m (s val) from to) val
  (if (not (str? r)) (append-all out v)
      (rec go (i 0 out out)
        (if (>= i (str-len r)) out
          (!= (str-byte r i) '%') (let (e (rec far (e i) (if (and (< e (str-len r)) (!= (str-byte r e) '%')) (far (+ e 1)) e))) (go e (append-text out r i (- e i))))
          (let (c (byte-or-0 r (+ i 1)))
            (go (+ i 2)
              (if (= c '%') (append-text out r i 1)
                (= c '0') (append-text out s from (- to from))
                (digit? c) (append-all out (text-of (capture-of m (- c '1') s from to)))
                (fails "invalid use of '%' in replacement string"))))))))
(apart (lib-gsub (f val) (a val) (b val) (r val) (d val)) val
  (let (s (need-text 1 "gsub" a) p (need-text 2 "gsub" b) r (if (number? r) (text-of r) r) n (str-len s)
        fixed (and (> (str-len p) 0) (= (str-byte p 0) '^')) most (let (most (int-or 4 "gsub" d HIGHEST)) (if fixed (min 1 most) most)) m (fresh MATCH-SIZE))
    (if (not (or (str? r) (table? r) (lua-function? r))) (bad-argument 3 "gsub" r "string/function/table")
      (and (>= most n) (str? r) (= (str-len r) 0) (= (str-len p) 1) (plain-text? p))
        (let (out (without-byte s (str-byte p 0))) (list-2 out (int-word (- n (str-len out)))))
      (waits-for (rec go (i 0 from (do (waits-on) 0) last -1 count 0 out (val 0))      ; FROM: what isn't copied yet
        (let (e (if (or (>= count most) (> i n)) -1 (matched (match-on m s p fixed) i 0)) hit (and (>= e 0) (!= e last)))
          (if hit (let (v (instead-of r m s i e))
                    (if (= v 0) (go e from e (+ count 1) out)
                      (go e e e (+ count 1) (put-instead (append-text (if (= out 0) (text-buffer) out) s from (- i from)) r v m s i e))))
            (or fixed (>= i n) (>= count most)) (list-2 (if (= out 0) s (text-done (append-text out s from (- n from)))) (int-word count))
            (go (+ i 1) from last count out))))))))

;; PACKING. A format is read item by item into the words at o: the place in it, whether the lowest byte comes first, the most that a place is aligned to,
;; and then of the item: what it is, its size, and how many bytes go before it.
(def (option o i) (load8 (+ o (<< i 3)) 0))
(def (option-set o i v) (store8 (+ o (<< i 3)) 0 v))
(def (options o) (do (option-set o 0 0) (option-set o 1 1) (option-set o 2 1) o))
(def MOST-SAID 0x7fffffff)
(def (number-there o (s val) other)      ; as far as it stays below MOST-SAID
  (let (i (option o 0))
    (if (not (digit? (byte-or-0 s i))) other
      (rec go (i i x 0) (let (c (byte-or-0 s i)) (if (and (digit? c) (<= x (/ (- MOST-SAID 9) 10))) (go (+ i 1) (+ (* 10 x) (- c '0'))) (do (option-set o 0 i) x)))))))
(def (size-there o (s val) other) (let (n (number-there o s other)) (if (u< (- n 1) 16) n (int (complain (str-join (str-text "integral size (") (str-join (int-text n) (str-text ") out of limits [1,16]"))))))))
(def SKIPS ' ')
(closed (next-option o (s val) at)      ; gives 0 at the end; AT: how far the packed text is
  (let (c (byte-or-0 s (option o 0)))
    (if (>= (option o 0) (str-len s)) 0
      (do
        (option-set o 0 (+ (option o 0) 1))
        (let (size (case c ('b' 'B' 'x') 1 ('h' 'H') 2 ('i' 'I') (size-there o s 4) ('l' 'L' 'j' 'J' 'T' 'd' 'n') 8 'f' 4 's' (size-there o s 8)
                     'c' (let (n (number-there o s -1)) (if (< n 0) (int (fails "missing size for format option 'c'")) n)) 0)
              kind (case c ('b' 'h' 'i' 'l' 'j') 'i' ('B' 'H' 'I' 'L' 'J' 'T') 'I' ('d' 'n' 'f') 'd' ('s' 'c' 'z' 'x') c
                     '<' (do (option-set o 1 1) SKIPS) '=' (do (option-set o 1 1) SKIPS) '>' (do (option-set o 1 0) SKIPS) '!' (do (option-set o 2 (size-there o s 8)) SKIPS) ' ' SKIPS
                     'X' (let (d (byte-or-0 s (option o 0)) n (do (option-set o 0 (+ (option o 0) 1)) (case d ('b' 'B') 1 ('h' 'H') 2 ('i' 'I') (size-there o s 4) ('l' 'L' 'j' 'J' 'T' 'd' 'n') 8 'f' 4 0)))
                           (if (= n 0) (int (fails "invalid next option for option 'X'")) (do (option-set o 5 (gap-before o n at)) 'X')))
                     (int (complain (str-join (str-text "invalid format option '") (str-join (letter c) (str-text "'")))))))
          (do (option-set o 3 kind) (option-set o 4 size)
              (if (!= kind 'X') (option-set o 5 (case kind ('i' 'I' 'd' 's') (gap-before o size at) 0)))
              1))))))
(def (gap-before o size at)
  (let (n (min size (option o 2))) (if (<= n 1) 0 (!= (& n (- n 1)) 0) (int (fails "format asks for alignment not power of 2")) (& (- 0 at) (- n 1)))))
(def (add-zeros (out val) n) val (rec go (n n out out) (if (> n 0) (go (- n 1) (append-all out (letter 0))) out)))
(def (add-number (out val) n size little signed-) val
  (let (b (fresh 16)) (do (rec go (i 0 n n) (if (< i size) (do (store1 (+ b (if little i (- size 1 i))) 0 n) (go (+ i 1) (if signed- (>>> n 8) (>> n 8)))))) (append-bytes out b size))))
(closed (append-bytes (out val) p n) val (rec go (i 0 out out) (if (< i n) (go (+ i 1) (append-all out (letter (load1 (+ p i) 0)))) out)))
(def (narrowed (x num)) (let (w (int x) sign (<< (>> w 63) 31) e (- (& (>> w 52) 2047) 1023) m (& w (- (<< 1 52) 1)))    ; a float of 32 bits, rounded to even
  (if (= e 1024) (| sign 0x7f800000 (if m 0x400000 0)) (< e -150) sign
    (let (drop (if (< e -126) (- -97 e) 29) m (if (< e -126) (| m (<< 1 52)) m) r (>> m drop) rest (& m (- (<< 1 drop) 1)) half (<< 1 (- drop 1)) up (or (> rest half) (and (= rest half) (& r 1)))
          n (+ r up (if (< e -126) 0 (<< (+ e 127) 23)))) (| sign (min n 0x7f800000))))))
(def (wide-float w) num
  (let (e (& (>> w 23) 255) m (& w 0x7fffff) x (if (= e 255) (num (| (<< 2047 52) (<< m 29))) (= e 0) (f* (float m) (two-to -149)) (num (| (<< (+ e 896) 52) (<< m 29))))) (if (& (>> w 31) 1) (fneg x) x)))
(apart (lib-string-pack (f val) (l val)) val
  (let (s (need-text 1 "pack" (lua-pick l 0)) o (options (fresh 48)))
    (rec go (arg 1 out (text-buffer))
      (if (not (next-option o s (str-len out))) (text-done out)
        (let (kind (option o 3) size (option o 4) out (add-zeros out (option o 5)) v (lua-pick l arg) i (+ arg 1) little (option o 1))
          (case kind
            ('i' 'I') (let (n (need-int i "pack" v))
                (if (and (< size 8) (if (= kind 'i') (let (most (<< 1 (- (* 8 size) 1))) (not (u< (+ n most) (* 2 most)))) (!= (>> n (* 8 size)) 0)))
                    (wrong-argument i "pack" (str-text (if (= kind 'i') "integer overflow" "unsigned overflow")))
                  (go i (add-number out n size little (= kind 'i')))))
            'd' (let (x (need-number i "pack" v)) (go i (add-number out (if (= size 4) (narrowed x) (int x)) size little 0)))
            's' (let (t (need-text i "pack" v)) (if (and (< size 8) (>> (str-len t) (* 8 size))) (wrong-argument i "pack" (str-text "string length does not fit in given size")) (go i (append-all (add-number out (str-len t) size little 0) t))))
            'c' (let (t (need-text i "pack" v)) (if (> (str-len t) size) (wrong-argument i "pack" (str-text "string longer than given size")) (go i (add-zeros (append-all out t) (- size (str-len t))))))
            'z' (let (t (need-text i "pack" v)) (if (rec has (k 0) (and (< k (str-len t)) (or (= (str-byte t k) 0) (has (+ k 1))))) (wrong-argument i "pack" (str-text "string contains zeros")) (go i (append-all (append-all out t) (letter 0)))))
            'x' (go arg (append-all out (letter 0)))
            (go arg out)))))))
(apart (lib-packsize (f val) (a val)) val
  (let (s (need-text 1 "packsize" a) o (options (fresh 48)))
    (rec go (at 0) (if (not (next-option o s at)) (int-word at) (case (option o 3) ('s' 'z') (wrong-argument 1 "packsize" (str-text "variable-length format")) 
      (let (end (+ at (option o 5) (option o 4))) (if (> end MOST-SAID) (wrong-argument 1 "packsize" (str-text "format result too large")) (go end))))))))
(def (number-packed (s val) at size little signed-)
  (let (n (rec go (i (- size 1) n 0) (if (< i 0) n (let (c (str-byte s (+ at (if little i (- size 1 i))))) (go (- i 1) (if (< i 8) (| (<< n 8) c) n))))) out (- 64 (* 8 size)) n (if (and signed- (> out 0)) (>>> (<< n out) out) n) more (if (and signed- (< n 0)) 255 0))
    (rec go (i 8) (if (>= i size) n (!= (str-byte s (+ at (if little i (- size 1 i)))) more) (int (says "" (int-text size) "-byte integer does not fit into Lua Integer")) (go (+ i 1))))))
(apart (lib-string-unpack (f val) (a val) (b val) (c val)) val
  (let (s (need-text 1 "unpack" a) t (need-text 2 "unpack" b) n (str-len t) from (- (text-from (int-or 3 "unpack" c 1) n) 1) o (options (fresh 48)))
    (if (> from n) (wrong-argument 3 "unpack" (str-text "initial position out of string"))
      (rec go (at from out (as-list (lua-nothing)))
        (if (not (next-option o s at)) (list-with out (int-word (+ at 1)))
          (let (kind (option o 3) size (option o 4) at (+ at (option o 5)) little (option o 1))
            (if (> (+ at size) n) (wrong-argument 2 "unpack" (str-text "data string too short"))
              (case kind
                ('i' 'I') (go (+ at size) (list-with out (int-val (number-packed t at size little (= kind 'i')))))
                'd' (let (w (number-packed t at size little 0) raw (if (= size 4) (wide-float w) (num w)) x (if (f= raw raw) raw (num F-NAN))) (go (+ at size) (list-with out (num-val x))))
                'c' (go (+ at size) (list-with out (str-part t at size)))
                's' (let (m (number-packed t at size little 0) at (+ at size)) (if (u< (- n at) m) (wrong-argument 2 "unpack" (str-text "data string too short")) (go (+ at m) (list-with out (str-part t at m)))))
                'z' (let (end (rec far (i at) (if (>= i n) -1 (str-byte t i) (far (+ i 1)) i))) (if (< end 0) (wrong-argument 2 "unpack" (str-text "unfinished string for format 'z'")) (go (+ end 1) (list-with out (str-part t at (- end at))))))
                (go (+ at size) out)))))))))
(apart (lib-dump (f val) (g val) (strip val)) val (if (block-on B-TOLD) (told-dump f g strip) (fails "unable to dump given function")))
