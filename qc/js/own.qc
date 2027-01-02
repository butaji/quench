;; WHAT ONLY THE LIBRARY'S OWN TEXTS CALL (js/library.qc), as `#name`: what JavaScript has no words for. And how those texts are read.
(use "js/library.qc")
(use "js/json.qc")
(use "js/locales.qc")
(use "js/typed.qc")
(closed (js-callable (f val) (self val) (x val)) val (if (function-object? x) x (thrown (type-error-of x " is not a function"))))
(def (type-error-of (x val) text) val (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (str-join (if (js-object? x) (str-text "object") (js-text x 0)) (str-text text))))
(closed (js-at-place (f val) (self val) (x val) (n val) (none val)) val (int-word (js-pos x (js-integer n) (js-integer none))))
;; A whole number, which may be larger than any place.
(closed (js-whole (f val) (self val) (x val)) val
  (let (n (js-number x)) (if (int? n) n (let (v (as-float n)) (if (not (f= v v)) (int-word 0) (f= v 0.0) (int-word 0) (odd-num v) n (let (w (if (f< v 0.0) (fneg (floor (fneg v))) (floor v))) (if (f= w 0.0) (int-word 0) (short-form w))))))))
(closed (js-number-value (f val) (self val) (x val)) val (js-number-this x))
(def (js-is-array (f val) (self val) (x val)) val (lua-bool (js-array-like? x)))
(def (js-array-like? (x val)) (or (js-any-array? x) (and (table? x) (js-proxy? x) (= (proxy-asked x "array" (val 0)) TRUE))))
(closed (js-no-null (f val) (self val) (x val)) val (if (js-nullish? x) (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text "Cannot convert undefined or null to object"))) x))
;; The names of x itself as an array: whole numbers first, in their order. ALL: 1 also those that no loop finds, 2 its symbols, 4 what goes along (js-goes-along?).
(closed (js-keys (f val) (self val) (x val) (all val)) val
  (let (a (js-empty) o (js-own-holder x) all (int-of all))
    (if (str? x) (let (n (int-of (js-string-field x (js-length)))) (rec go (i 0) (if (< i n) (do (js-push-any a (int-text i)) (go (+ i 1))) (if all (js-push-any a (js-length))))))
      (= o 0) 0
      (js-proxy? o) (js-join-items f a (proxy-asked o "keys" (int-word all)))
      (let (from (js-integer (js-whole-keys a o)))
        (rec go (i 0)
          (let (p (next-place o i))
            (if (>= p 0)
              (let (k (place-key o p))
                (do (if (and (str? k) (case all 1 (not (js-own-name? k)) 2 (js-program-symbol? k) 4 (js-goes-along? o p) (not (js-hidden? o p)))) (js-push-any a k)) (go (+ p 1)))))))
        from))
    a))
(closed (js-whole-keys (a val) (o val)) val
  (if (js-filled? o) (let (n (js-size o)) (rec go (i 0) (if (< i n) (do (js-push-any a (int-text i)) (go (+ i 1))) (int-word (listed o))))) (js-whole-keys-there a o)))
(closed (js-whole-keys-there (a val) (o val)) val
  (let (n (js-size (rec go (i 0 last -1)
      (let (p (next-place o i))
        (if (or (< p 0) (not (int? (place-key o p)))) a
          (do (js-push-any a (place-key o p)) (go (+ p 1) p)))))))
    (rec go (i 0) (if (< i n) (do (js-put a i (int-text (int-of (js-at a i)))) (go (+ i 1))) (int-word n)))))
(closed (js-above-of (f val) (self val) (x val)) val
  (let (m (if (table? x) (meta-of x) (function-object? x) (meta-of (js-home x)) (= (raw-kind x) K-MADE) (val 0) (meta x)))
    (if (= m 0) JS-NULL (not (table? m)) (proxy-asked (js-own-holder x) "getPrototypeOf" (val 0)) (= m (loadv ROOTS R-GIVEN-PROTO)) (loadv ROOTS R-OBJECT-PROTO) (= m (loadv ROOTS R-FUNCTION-PROTO)) (if (function-object? x) (js-above-function x) (loadv ROOTS R-FUNCTION-OBJECT)) m)))
(closed (js-below (f val) (self val) (o val) (p val)) val
  (let (h (js-own-holder o)) (do (if (not h) 0 (js-proxy? h) (do (proxy-asked h "setPrototypeOf" p) 0) (meta-set h (if (table? p) p (function-object? p) (js-home p) (val 0)))) o)))
(closed (js-trimmed (f val) (self val) (x val) (ends val)) val (trimmed (js-text (js-no-null f self x) 0) (int-of ends)))
(closed (trimmed (s val) ends) val
  (let (n (units s) from (if (& ends 1) (rec go (i 0) (if (and (< i n) (js-white (unit-at s i))) (go (+ i 1)) i)) 0)
        to (if (& ends 2) (rec go (i n) (if (and (> i from) (js-white (unit-at s (- i 1)))) (go (- i 1)) i)) n))
    (units-part s from (- to from))))
(def (js-white c) (case c (9 10 11 12 13 32 0xa0 0x1680 0x2028 0x2029 0x202f 0x205f 0x3000 0xfeff) 1 (u< (- c 0x2000) 11)))
;; A table that takes any value for a key as it is: to it "1" and 1 are two. What it can't tell apart itself has a stand-in.
(def (js-plain-table (f val) (self val)) val (new-table))
(closed (js-exact-key (k val)) val (if (= k 0) (js-end-mark) (nan-word? k) (name-of "\s#NaN") (float? k) (let (w (whole-of k)) (if (= w 0) k w)) k))
(closed (js-finds (f val) (self val) (t val) (k val)) val (if (not (table? t)) (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text "incompatible Map receiver"))) (let (k (js-exact-key k)) (if (int? k) (integer-far t k) (slot-get (field-slot t k))))))
(closed (js-keeps (f val) (l val)) val (let (t (lua-pick l 1) k (js-exact-key (lua-pick l 2)) v (lua-pick l 3)) (do (raw-put t k v (if (int? k) 0 (field-slot t k))) (val 0))))
;; Native Map fast-path: flat open-addressing hash table [ht, ks, vs, size, used, cap, len] under slot-0 hidden key.
(def (js-map-box (m val)) val
  (let (b (if (not (table? m)) (val 0)
            (and (not (compact? m))
                 (let (l (layout-of m))
                   (and (> (keys-count l) 0)
                        (let (k0 (at (keys-of l) 0))
                          (and (str? k0) (= (str-len k0) 5) (= (load4 (+ (int k0) BYTES) 1) 0x70616d23) (= (str-byte k0 0) 0))))))
              (nth-slot m 0)
            (raw-get m (name-of "\s#map"))))
    (if (= b 0) (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text "incompatible Map receiver"))) b)))
(def (js-map-ek (k val)) val (if (int? k) k (js-exact-key k)))
(def (js-map-eq? (a val) (b val))
  (if (= a b) 1
    (and (not (table? a)) (object-word? a) (object-word? b) (same-contents a b))))
(closed (js-map-ht-new cap) val
  (let (ht (new-list-at HEAP (<< cap 1)))
    (store4 ht 8 (<< cap 1))
    (rec fill (i 0)
      (if (< i cap) (do (at-set ht (+ i 1) ht) (fill (+ i 1))) ht))))
(def (js-map-find (ht val) (ks val) cap (ek val))
  (let (mask (- cap 1))
    (rec probe (s (& (hash-of ek) mask))
      (let (cur (at ht (+ s 1)))
        (if (= cur ht) -1
          (and (!= cur ks) (js-map-eq? cur ek)) s
          (probe (& (+ s 1) mask)))))))
(closed (js-map-rehash (b val)) val
  (let (ks (stay-at b 1)
        sz (int-of (stay-at b 3))
        old-cap (int-of (stay-at b 5))
        new-cap (if (> (<< sz 1) old-cap) (<< old-cap 1) old-cap)
        nht (js-map-ht-new new-cap)
        mask (- new-cap 1)
        n (int-of (stay-at b 6)))
    (rec go (i 0 used 0)
      (if (>= i n)
        (do (stay-put b 0 nht)
            (stay-put b 4 (int-word used))
            (stay-put b 5 (int-word new-cap))
            nht)
        (let (k (js-at ks i))
          (if (= k ks) (go (+ i 1) used)
            (let (ek (js-map-ek k)
                  s (rec ins (s (& (hash-of ek) mask))
                      (if (= (at nht (+ s 1)) nht) s (ins (& (+ s 1) mask)))))
              (at-set nht (+ s 1) ek)
              (at-set nht (+ new-cap s 1) (int-word i))
              (go (+ i 1) (+ used 1)))))))))
(closed (js-map-init (f val) (self val) (m val)) val
  (let (ht (js-map-ht-new 16) k (js-empty) v (js-empty) b (stay-room 7))
    (stay-put b 0 ht)
    (stay-put b 1 k)
    (stay-put b 2 v)
    (stay-put b 3 (int-word 0))
    (stay-put b 4 (int-word 0))
    (stay-put b 5 (int-word 16))
    (stay-put b 6 (int-word 0))
    (raw-set m (name-of "\s#map") b)
    m))
(def (js-map-val-at (b val) (ht val) cap slot) val
  (let (vs (stay-at b 2) i (int-of (at ht (+ cap slot 1))) l (list-of vs))
    (if (u< i (load4 l 8)) (at l (+ i 1)) (js-at vs i))))
(closed (js-map-get (f val) (self val) (m val) (k val)) val
  (let (b (js-map-box m) ht (stay-at b 0) ks (stay-at b 1) cap (int-of (stay-at b 5))
        ek (js-map-ek k) slot (js-map-find ht ks cap ek))
    (if (< slot 0) (val 0) (js-map-val-at b ht cap slot))))
(closed (js-map-has (f val) (self val) (m val) (k val)) val
  (let (b (js-map-box m) ht (stay-at b 0) ks (stay-at b 1) cap (int-of (stay-at b 5))
        ek (js-map-ek k))
    (lua-bool (>= (js-map-find ht ks cap ek) 0))))
(closed (js-map-set (f val) (self val) (m val) (k val) (v val)) val
  (let (b (js-map-box m)
        used0 (int-of (stay-at b 4))
        cap0 (int-of (stay-at b 5))
        ht (if (>= (<< (+ used0 1) 2) (+ cap0 (<< cap0 1))) (js-map-rehash b) (stay-at b 0))
        cap (int-of (stay-at b 5))
        ks (stay-at b 1)
        vs (stay-at b 2)
        ek (js-map-ek k)
        mask (- cap 1))
    (rec probe (s (& (hash-of ek) mask) free -1)
      (let (cur (at ht (+ s 1)))
        (if (= cur ht)
          (let (dst (if (>= free 0) free s)
                was-empty (< free 0)
                n (int-of (stay-at b 6))
                nk (if (= ek (int-word 0)) (int-word 0) k))
            (at-set ht (+ dst 1) ek)
            (at-set ht (+ cap dst 1) (int-word n))
            (let (kl (list-of ks) vl (list-of vs) next (int-word (+ n 1)))
              (if (and (!= nk 0) (= (load4 kl 8) n))
                (do (at-end ks kl n nk) (nth-slot-set ks 0 next))
                (js-push-any ks nk))
              (if (and (!= v 0) (= (load4 vl 8) n))
                (do (at-end vs vl n v) (nth-slot-set vs 0 next))
                (js-push-any vs v)))
            (stay-put b 6 (int-word (+ n 1)))
            (stay-put b 3 (int-word (+ (int-of (stay-at b 3)) 1)))
            (if was-empty (stay-put b 4 (int-word (+ (int-of (stay-at b 4)) 1))))
            m)
          (= cur ks)
            (probe (& (+ s 1) mask) (if (< free 0) s free))
          (js-map-eq? cur ek)
            (let (idx (at ht (+ cap s 1)) i (int-of idx) vl (list-of vs))
              (if (u< i (load4 vl 8)) (store8 (+ (int vl) (<< (+ i 1) 3)) 8 v) (raw-set vs idx v))
              m)
          (probe (& (+ s 1) mask) free))))))
(closed (js-map-size (f val) (self val) (m val)) val
  (stay-at (js-map-box m) 3))
(closed (js-map-keys (f val) (self val) (m val)) val
  (stay-at (js-map-box m) 1))
(closed (js-map-vals (f val) (self val) (m val)) val
  (stay-at (js-map-box m) 2))
(closed (js-map-get-self (f val) (self val) (k val)) val
  (let (b (js-map-box self) ht (stay-at b 0) ks (stay-at b 1) cap (int-of (stay-at b 5))
        ek (js-map-ek k) slot (js-map-find ht ks cap ek))
    (if (< slot 0) (val 0) (js-map-val-at b ht cap slot))))
(closed (js-map-has-self (f val) (self val) (k val)) val
  (let (b (js-map-box self) ht (stay-at b 0) ks (stay-at b 1) cap (int-of (stay-at b 5))
        ek (js-map-ek k))
    (lua-bool (>= (js-map-find ht ks cap ek) 0))))
(closed (js-map-set-self (f val) (self val) (k val) (v val)) val
  (js-map-set f self self k v))
(closed (js-map-iter-set (f val) (self val) (itfn val)) val
  (do (raw-set (loadv ROOTS R-GLOBALS) (name-of "\s#mi") itfn) (val 0)))
(closed (js-map-del (f val) (self val) (m val) (k val)) val
  (let (b (js-map-box m) ht (stay-at b 0) ks (stay-at b 1) cap (int-of (stay-at b 5))
        ek (js-map-ek k) slot (js-map-find ht ks cap ek))
    (if (< slot 0) (val FALSE)
      (let (idx (at ht (+ cap slot 1)) vs (stay-at b 2))
        (at-set ht (+ slot 1) ks)
        (at-set ht (+ cap slot 1) (val 0))
        (raw-set ks idx ks)
        (raw-set vs idx (val 0))
        (stay-put b 3 (int-word (- (int-of (stay-at b 3)) 1)))
        (val TRUE)))))
(def (js-single (f val) (self val) (x val)) val (num-val (num (f32 (f32 (int (as-float (js-number x))) 1) 0))))
;; What qx makes of the locales: where the next one is 4, how long its name is 1, the name and its text.
(rare (cold-room slot)
  (let (p (load8 slot 0) r (fn 1) rec (load8 r 24) mr (load8 MAPPED-ROWS 0) aft (load8 r 32)
        m (if mr mr (if rec (+ rec (load4 r 16)) 0)))
    (if m (+ m (- p aft)) p)))
(def LOCALES-SIZE 393216)
(room LOCALES LOCALES-SIZE locales-start)
(def (locales-start to)
  (let (end (behind-term (JS-LOCALES)))
    (rec go (g (+ (JS-LOCALES) 8) o to)
      (if (< g end)
        (let (name (term-place (load8 g 8)) n (load8 name 0) text (term-place (load8 g 16)) m (load8 text 0))
          (do (if (> (- (+ o 5 n m) to) (- LOCALES-SIZE 8)) (sys 231 1)) (store4 o 0 (+ 5 n m)) (store1 o 4 n) (copy (+ o 5) (+ name 8) n) (copy (+ o 5 n) (+ text 8) m) (go (behind-term g) (+ o 5 n m))))))))
;; How the first locale writes whose name is, or begins with, the first N letters of NAME.
(closed (js-locale (f val) (self val) (name val) (n val)) val
  (let (n (int-of n))
    (rec go (o (cold-room LOCALES))
      (let (size (load4 o 0) m (load1 o 4))
        (if (= size 0) (val 0)
          (and (>= m n) (bytes-alike? (+ o 5) (+ (int name) BYTES) n) (or (= m n) (= (load1 (+ o 5 n) 0) '-'))) (utf8-text (+ o 5 m) (- size 5 m))
          (go (+ o size)))))))
(room FIRST-ASKED 8)
;; Milliseconds: 0 since 1970, 1 since it was first asked, on a clock that is never set. And days and dates, reckoned as for Lua (lua/system.qc).
(closed (js-clock (f val) (self val) (kind val)) val
  (let (kind (int-of kind) t (fresh 16))
    (do (only-at-run) (sys 228 kind t) (if kind (let (now (+ (* 1000000000 (load8 t 0)) (load8 t 8))) (do (if (= (load8 FIRST-ASKED 0) 0) (store8 FIRST-ASKED 0 now)) (num-val (f/ (float (- now (load8 FIRST-ASKED 0))) 1000000.0)))) (int-val (+ (* 1000 (load8 t 0)) (/ (load8 t 8) 1000000)))))))
(closed (js-days (f val) (self val) (y val) (m val) (d val)) val (int-val (days-until (js-integer-wide y) (js-integer-wide m) (js-integer-wide d))))
(closed (js-date (f val) (self val) (t val)) val
  (let (d (date-of (fresh 64) (js-integer-wide t)) a (js-empty)) (rec go (i 0) (if (< i 7) (do (js-push-any a (int-val (date-at d i))) (go (+ i 1))) a))))
(def (js-integer-wide (x val)) (if (int? x) (int-of x) (trunc (as-float x))))
(def (js-plain-of (f val) (self val) (x val)) val (js-plain-any x))
;; SYMBOLS, as texts (lua/rules.qc): the name of one that the language has, `n:what it is called` for one of the program's, `:key` for one that is shared.
;; KIND 0 and 1 make the last two, 2 the first.
(room SYMBOLS-MADE 8)
(closed (js-symbol (f val) (self val) (name val) (kind val)) val
  (let (kind (int-of kind) n (+ (load8 SYMBOLS-MADE 0) 1) own (if (= kind 0) (do (only-at-run) (store8 SYMBOLS-MADE 0 n) (int-text n)) (empty-str)))
    (named (marked-text (str-join own (if (= name 0) (empty-str) (= kind 2) name (str-join (letter ':') (bytes-written name 1))))))))
;; A text that is the byte 255 alone would be a wide one.
(def (marked-text (s val)) val (let (n (str-len s) r (str-room (+ n 1))) (do (store1 r BYTES 255) (copy (+ (int r) BYTES 1) (+ (int s) BYTES) n) r)))
;; What it is called, or 0 if nothing was said of it.
(closed (js-symbol-name (s val)) val
  (let (n (str-len s) at (rec go (i 1) (if (or (= i n) (= (str-byte s i) ':')) i (go (+ i 1)))))
    (if (< at n) (utf8-part s (+ at 1) (- n at 1)) (digit? (str-byte s 1)) (val 0) (str-join (str-text "Symbol.") (str-part s 1 (- n 1))))))
(rare (js-symbol-text (s val)) val (let (name (js-symbol-name s)) (str-join (str-text "Symbol(") (str-join (if name name (empty-str)) (letter ')')))))
;; KIND: 0 its name, 1 its key if it is shared.
(closed (js-symbol-says (f val) (self val) (s val) (kind val)) val
  (if (or (not (str? s)) (not (js-symbol-text? s)) (and (= kind (int-word 1)) (!= (str-byte s 1) ':'))) (val 0) (js-symbol-name s)))
(closed (js-formatted (f val) (self val) (c val) (x val) (p val)) val (formatted (str-byte c 0) x 0 (int-of p) 0 1))
;; `%XX` for each byte of a text that is no letter, digit or one of KEPT, and back; there what stands for one of KEPT stays as it is. 0 if it isn't well formed.
(def (spared? (kept val) c) (rec go (i 0) (and (< i (str-len kept)) (or (= (str-byte kept i) c) (go (+ i 1))))))
(def (hex-sign k) (+ k (if (< k 10) '0' 55)))
(closed (js-uri-in (f val) (self val) (x val) (kept val)) val
  (let (s (bytes-written (js-text x 0) 1))
    (rec go (i 0 out (text-buffer))
      (if (= i (str-len s)) (text-done out)
        (let (c (str-byte s i))
          (if (or (digit? c) (u< (- (| c 32) 'a') 26) (spared? kept c)) (go (+ i 1) (append-byte out c))
            (and (= c 0xed) (>= (byte-or-0 s (+ i 1)) 0xa0)) (val 0)
            (go (+ i 1) (append-byte (append-byte (append-byte out '%') (hex-sign (>> c 4))) (hex-sign (& c 15))))))))))
(def (unit-or-0 (s val) i) (if (u< i (units s)) (unit-at s i) 0))
(def (uri-byte (s val) i) (if (= (unit-or-0 s i) '%') (let (a (hex-digit (unit-or-0 s (+ i 1))) b (hex-digit (unit-or-0 s (+ i 2)))) (if (or (< a 0) (< b 0)) -1 (+ (* 16 a) b))) -1))
(closed (js-uri-out (f val) (self val) (x val) (kept val)) val
  (let (s (js-text x 0) b (fresh 8))
    (rec go (i 0 out (text-buffer))
      (if (= i (units s)) (text-done out)
        (!= (unit-at s i) '%') (go (+ i 1) (append-text out s i 1))
        (let (c (uri-byte s i) many (if (< c 0) 0 (< c 128) 1 (< c 0xe0) 2 (< c 0xf0) 3 4))
          (if (= many 0) (val 0)
            (= many 1) (go (+ i 3) (if (spared? kept c) (append-text out s i 3) (append-byte out c)))
            (do (store8 b 0 0) (rec each (k 0) (if (< k many) (do (store1 b k (max 0 (uri-byte s (+ i (* 3 k))))) (each (+ k 1)))))
              (if (= (& (utf8-code b many 0) 7) many) (go (+ i (* 3 many)) (append-all out (utf8-text b many))) (val 0)))))))))
;; READING THE TEXTS. Which names the program says, a bit for each hash: one too many only reads a text for nothing.
(room NAMES-SAID 4096) (room NAMES-OWN 4096)   ; by the program, and by the library itself
;; A global of the library waits until the program comes to where it says it plainly (js-resolve-later). One that is asked for in another way is read at once:
;; behind a point, under `typeof`, and all of them if the program names the global object.
(room NAMES-ASKED 512)
(def COMES-LATER 0xffff)     ; stands where others say which text makes what they go into
(def BY-OBJECT 0x8000)       ; and this, with the bit of its name, for an object that no text makes: what goes into it waits until the program says both
(def (bit-of-room room b) (& (>> (load1 (+ room (>> b 3)) 0) (& b 7)) 1))
(def (bit-put-on room b) (let (p (+ room (>> b 3))) (store1 p 0 (| (load1 p 0) (<< 1 (& b 7))))))
;; Two names may share a bit, so the names that were read have the last word: what nobody says is among them only if the library says it.
(rare (is-name? p n) (>= (place-of (loadv ROOTS R-NAMES) (str-of p n)) 0))
(def (name-bit (x val)) (few-bits (name-wide x)))
(def (term-bit t) (few-bits (term-wide t)))
(def (few-bits b) (& b 4095))
;; Said is asked in a wide room: a text that is read for a name nobody said may cost a finished program its best facts.
(def (name-wide (x val)) (said-bit (str-len x) (load8 x BYTES)))
(def (said-bit n first) (& (hash-word n first) 0x7fff))
(def (term-wide t) (let (n (load8 t 0) a (load8 t 8)) (said-bit n (if (< n 8) (& a (- (<< 1 (* 8 n)) 1)) a))))
(def (name-said-by? t) (and (said-bit? (term-wide t)) (is-name? (+ t 8) (load8 t 0))))
(def (program-says? t) (and (bit-of-room NAMES-SAID (term-wide t)) (name-said-by? t)))
(def (name-said (x val)) (bit-said (name-wide x)))
(def (bit-said b) (bit-put-on (if (load8 OWN-TEXT 0) NAMES-OWN NAMES-SAID) b))
(def (said-bit? b) (or (bit-of-room NAMES-SAID b) (bit-of-room NAMES-OWN b)))
;; What goes into an object that is there anyway: who says its name has to say that of the object too, be it the program or the library.
(def (both-said? a b) (or (and (bit-of-room NAMES-SAID a) (bit-of-room NAMES-SAID b)) (and (bit-of-room NAMES-OWN a) (bit-of-room NAMES-OWN b))))
(def (name-asked (x val)) (bit-put-on NAMES-ASKED (name-bit x)))
(rare (js-library-later (key val)) (do (name-said key) (name-asked key) (library-said) (code-away)))   ; what read them would stay beside the run
;; What qx makes of the texts: how long it all is 2, the bit of its name 2, how long are the words in front of it 1 and its name 1, which text makes what it goes
;; into 2 (its number + 1, 0, or one of the two above), then those three. The words that begin an object of the library stand at the first text of that object.
(def OWN-TEXTS-SIZE 131072)
(room OWN-TEXTS OWN-TEXTS-SIZE own-texts-start)
(def (in-words to t) (do (copy to (+ t 8) (load8 t 0)) (+ to (load8 t 0))))
(def (bytes-alike? p q n) (rec go (k 0) (or (= k n) (and (= (load1 (+ p k) 0) (load1 (+ q k) 0)) (go (+ k 1))))))
(def (text-called base from n) (rec go (p base i 1) (let (size (load2 p 0)) (if (= size 0) 0 (and (= (load1 p 5) n) (bytes-alike? (+ p 8 (load1 p 4)) from n)) i (go (+ p size) (+ i 1))))))
(def (before-dot p n) (rec go (i 0) (if (and (< i n) (!= (load1 (+ p i) 0) '.')) (go (+ i 1)) i)))
(def (own-texts-start start)
  (let (all (JS-TEXTS) end (behind-term all))
    (rec group (g (+ all 8) to start)
      (if (< g end)
        (let (last (behind-term g) object (term-place (load8 g 8)) maker (if (and (= (load8 object 0) 10) (bytes-alike? (+ object 8) (+ "globalThis" 8) 10)) COMES-LATER (let (n (load8 object 0) m (before-dot (+ object 8) n)) (if (= m n) (let (i (text-called start (+ object 8) n)) (if i i (+ BY-OBJECT (term-wide object)))) (text-called start (+ object 8) m)))))
          (rec row (r (+ g 16) to to begins (term-place (load8 g 8)))
            (if (= r last) (group last to)
              (let (name (term-place (load8 r 8)) n (load8 name 0) text (term-place (load8 r 16))
                    o (in-words (in-words (if begins (in-words (+ to 8) begins) (+ to 8)) name) text))
                (store2 to 0 (- o to)) (store2 to 2 (term-wide name))
                (store1 to 4 (if begins (load8 begins 0) 0)) (store1 to 5 n) (store2 to 6 maker)
                (row (behind-term r) o 0)))))))))
;; The list of the bindings remembers which were read: a finished program has it, too.
(def (text-read? n) (!= (integer-get (loadv ROOTS R-BINDINGS) (int-word n)) 0))
(def (said? p n) (and (said-bit? (load2 p 2)) (not (text-read? n)) (let (by (load2 p 6) asked (bit-of-room NAMES-ASKED (few-bits (load2 p 2)))) (if (= by 0) 1 (= by COMES-LATER) asked (>= by BY-OBJECT) (and asked  (both-said? (- by BY-OBJECT) (load2 p 2))) (text-read? (- by 1)))) (is-name? (+ p 8 (load1 p 4)) (load1 p 5))))
(data (JS-OWN) ("#numberValue" js-number-value) ("#nodeEnv" js-process-env) ("#nodeReadSync" js-fs-read-sync) ("#nodeHttpListen" js-http-listen) ("#mapInit" js-map-init) ("#mapGet" js-map-get) ("#mapHas" js-map-has) ("#mapSet" js-map-set) ("#mapGetSelf" js-map-get-self) ("#mapHasSelf" js-map-has-self) ("#mapSetSelf" js-map-set-self TAKES-TWO) ("#mapIterSet" js-map-iter-set) ("#mapSize" js-map-size) ("#mapDel" js-map-del) ("#mapKeys" js-map-keys) ("#mapVals" js-map-vals) ("#jsontextFast" js-json-text-fast) ("#nodePathNormalize" js-path-normalize ALL) ("#nodePathJoin" js-path-join ALL) ("#nodePathIsAbsolute" js-path-is-absolute ALL) ("#nodePathDirname" js-path-dirname ALL) ("#nodePathBasename" js-path-basename ALL) ("#nodePathExtname" js-path-extname ALL) ("#nodePathParse" js-path-parse ALL) ("#nodePathFormat" js-path-format ALL) ("#nodePathResolve" js-path-resolve ALL) ("#nodePathRelative" js-path-relative ALL) ("#nodeCache" js-node-cache) ("#nodeRequire" js-node-require) ("#nodeInstall" js-node-install) ("#fn" js-callable) ("#gap" js-gap) ("#full" js-full) ("#at" js-at-place) ("#int" js-whole) ("#array" js-is-array) ("#like" js-like) ("#made" js-made-in) ("#object" js-no-null) ("#keys" js-keys) ("#above" js-above-of) ("#proto" js-below) ("#trim" js-trimmed) ("#single" js-single) ("#lib" js-gets-own) ("#answers" js-answers-for ALL) ("#block" js-block-told) ("#table" js-plain-table) ("#json" js-json) ("#jsontext" js-json-text) ("#find" js-finds) ("#keep" js-keeps ALL) ("#clock" js-clock) ("#days" js-days) ("#date" js-date) ("#plain" js-plain-of) ("#symbol" js-symbol) ("#says" js-symbol-says) ("#format" js-formatted) ("#uri" js-uri-in) ("#unuri" js-uri-out)
  ("#view" js-view) ("#of" js-view-of) ("#size" js-kind-size) ("#move" js-moved) ("#look" js-looked) ("#put" js-put-in) ("#escape" js-escape) ("#read" js-file-read) ("#locale" js-locale) ("#last" js-last) ("#parts" js-parts) ("#code" js-module-code) ("#cell" js-cell) ("#from64" js-from-64) ("#asint" js-as-int) ("#asuint" js-as-uint)
  ("#proxy" js-proxy-made) ("#asked" proxy-asked-for) ("#get" js-read-for) ("#set" js-written-for)
  ("#wasm" js-wasm-begins) ("#module" js-wasm-module) ("#ports" js-wasm-says) ("#links" js-wasm-links) ("#sections" js-wasm-sections) ("#exception" js-wasm-exception) ("#memory" js-wasm-memory) ("#buffer" js-wasm-buffer) ("#grows" js-wasm-grows) ("#cells" js-wasm-table) ("#global" js-wasm-global) ("#function" js-wasm-function))
;; A global that the program gave a value itself keeps it.
(def (own-given (o val) (k val) (v val))
  (let (world (= o (loadv ROOTS R-GLOBALS)))
    (if (and world (js-node-enabled?) (js-node-require-name? k)) 0
      (if (not (and world (field-get o k))) (do (if v (raw-set o k v)) (if world (js-bind-global k)))))))
;; What a group gives goes into its object, where no loop finds it.
(closed (js-gets-own (f val) (self val) (to val) (from val)) val
  (let (o (js-own-holder to))
    (rec go (i 0) (let (p (next-place from i)) (if (>= p 0) (do (own-given o (place-key from p) (place-value from p)) (go (+ p 1))))))
    (js-hides-so-far o) to))
(def MOST-OWN-TEXT 131072)
;; One text for what the program says of each group: #lib(Array.prototype,{map(f,t){..},..}); How long it is.
(def (put-bytes to from n) (do (copy to from n) (+ to n)))
(def (letters-in to w n) (do (store8 to 0 w) (+ to n)))
(def (js-node-require-row? p) (and (= (load1 p 5) 7) (bytes-alike? (+ p 8 (load1 p 4)) (+ "require" 8) 7)))
(closed (texts-said to)
  (rec row (p (cold-room OWN-TEXTS) n 0 o to from p some 0)
    (let (size (load2 p 0) begins (load1 p 4) ends (and some (or (= size 0) begins)) o (if ends (letters-in o 0x3b297d 3) o) some (if ends 0 some) from (if begins p from))   ; `});`
      (if (= size 0) (do (store8 o 0 0) (- o to))
        (and (js-node-require-row? p) (not (js-node-enabled?))) (row (+ p size) (+ n 1) o from some)
        (not (said? p n)) (row (+ p size) (+ n 1) o from some)
        (let (o (if some (letters-in o ',' 1) (letters-in (put-bytes (letters-in o 0x2862696c23 5) (+ from 8) (load1 from 4)) 0x7b2c 2)))   ; `#lib(` and `,{`
          (raw-set (loadv ROOTS R-BINDINGS) (int-word n) (val TRUE))
          (row (+ p size) (+ n 1) (put-bytes o (+ p 8 begins) (- size 8 begins)) from 1))))))
(rare (texts-read)
  (let (p (map-room MOST-OWN-TEXT) env (at-hand (eval-env)) within (load8 OWN-TEXT 0))
    (store8 OWN-TEXT 0 1) (store8 ROOTS R-EVALUATING 0)
    (rec go () (let (n (texts-said p)) (if n (do (lua-call-0 (main-closure (parse p n))) (go)))))
    (store8 OWN-TEXT 0 within) (store8 ROOTS R-EVALUATING env) (sys 11 p MOST-OWN-TEXT)))
;; The names that the library answers for in what the program asks it for.
(def (answered-with of name) (if (name-said-by? of) (let (x (name-of name)) (do (name-said x) (name-asked x) (answers x)))))   ; who says the first asks for the second
(def (answered-if of name) (if (and (name-said-by? name) (bit-of-room NAMES-ASKED (term-bit name)) (both-said? (term-wide of) (term-wide name))) (answered-with of name)))   ; only who says both
;; What is read later may make a proxy, or give a name a getter that no name in the program itself has: everything that is there by then has to ask.
(rare (answers-in-text?)
  (let (proxy (load4 "Proxy" 8) define (load8 "definePr" 8))
    (rec go (p (load8 SOURCE-AT 0)) (let (at (scan-bytes p (g POS) 80 0 0 0)) (and (< at (g POS)) (or (= (load4 at 0) proxy) (= (load8 at -6) define) (go (+ at 1))))))))
(def (library-answers) (if (or (program-says? "Proxy") (and (program-says? "eval") (or (program-says? "readFile") (answers-in-text?)))) (any-answers)) (answered-if "Error" "stack") (answered-if "RegExp" "lastMatch") (answered-if "RegExp" "leftContext") (answered-if "RegExp" "rightContext") (answered-if "RegExp" "input") (answered-if "RegExp" "lastParen") (answered-if "RegExp" "$1") (answered-if "RegExp" "$2") (answered-if "RegExp" "$3") (answered-if "RegExp" "$4") (answered-if "RegExp" "$5") (answered-if "RegExp" "$6") (answered-if "RegExp" "$7") (answered-if "RegExp" "$8") (answered-if "RegExp" "$9")
  (answered-with "Map" "size") (answered-with "Set" "size") (answered-with "performance" "timeOrigin") (answered-with "Symbol" "description") (answered-with "__proto__" "__proto__")
  (if (program-says? "toStringTag") (answers (js-tag-key))) (answered-with "buffer" "buffer") (if (program-says? "byteLength") (answered-with "byteLength" "byteLength")) (if (program-says? "ArrayBuffer") (answered-with "ArrayBuffer" "byteLength"))
  (answered-with "TypedArray$" "byteLength") (answered-with "TypedArray$" "buffer") (answered-with "TypedArray$" "byteOffset") (answered-with "DataView" "byteLength") (answered-with "DataView" "buffer") (answered-with "DataView" "byteOffset") (answered-with "byteOffset" "byteOffset")
  (answered-with "Intl" "format") (answered-with "Intl" "compare") (answered-with "Locale" "language") (answered-with "Locale" "script") (answered-with "Locale" "region") (answered-with "Locale" "baseName")
  (answered-with "WebAssembly" "buffer") (answered-with "WebAssembly" "value") (answered-with "WebAssembly" "length") (answered-with "WebAssembly" "JSTag") (answered-with "WebAssembly" "Uint8Array")
  (answered-with "Int8Array" "TypedArray$") (answered-with "Uint8Array" "TypedArray$") (answered-with "Uint8ClampedArray" "TypedArray$") (answered-with "Int16Array" "TypedArray$") (answered-with "Uint16Array" "TypedArray$") (answered-with "Int32Array" "TypedArray$") (answered-with "Uint32Array" "TypedArray$") (answered-with "Float32Array" "TypedArray$") (answered-with "Float64Array" "TypedArray$") (answered-with "BigInt64Array" "TypedArray$") (answered-with "BigUint64Array" "TypedArray$"))
(def (any-text-said?) (rec go (p (cold-room OWN-TEXTS) n 0) (let (size (load2 p 0)) (if (= size 0) 0 (said? p n) 1 (go (+ p size) (+ n 1))))))
(def (library-said)
  (if (program-says? "globalThis") (rec go (i 0) (if (< i 512) (do (store8 (+ NAMES-ASKED i) 0 -1) (go (+ i 8))))))
  (if (any-text-said?) (texts-read))
  (if (load8 (fn 1) 48) (sys 28 (pages (cold-room OWN-TEXTS)) (- OWN-TEXTS-SIZE PAGE) 4)))   ; nobody writes there, so the file of quench still has them
