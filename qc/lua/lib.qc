;; LUA'S LIBRARY: the basic functions, and `string.format`; the others are in text.qc, lists.qc, math.qc and system.qc. A function gets itself and its arguments; a listed one gets them as a list.
(use "lua/ops.qc")
(use "lua/load.qc")

(closed (write-text fd (s val)) (only-at-run) (sys 1 fd (+ (int s) BYTES) (str-len s)))
(rare (wrong-argument i name (why val)) val
  (fail (str-join (str-join (str-text "bad argument #") (int-text i)) (str-join (str-join (str-text " to '") (str-text name)) (str-join (str-text "' (") (str-join why (str-text ")")))))))
(rare (bad-argument i name (v val) wanted) val
  (wrong-argument i name (str-join (str-text wanted) (str-join (str-text " expected, got ") (if (= v 0) (str-text "no value") (type-name v))))))
(ahead (number-needed i name (v val)) val (let (n (as-number v)) (if (= n 0) (bad-argument i name v "number") n)))
(def (need-number i name (v val)) num (to-num (number-needed i name v)))
(ahead (need-int i name (v val)) (if (int? v) (int-of v) (int-needed i name v)))
(rare (int-needed i name (v val)) (let (w (whole-of (number-needed i name v))) (int-of (if (= w 0) (wrong-argument i name (str-text "number has no integer representation")) w))))
(def (need-text i name (v val)) val (if (str? v) v (text-needed i name v)))
(rare (text-needed i name (v val)) val (let (s (text-of v)) (if (= s 0) (bad-argument i name v "string") s)))

(def HEX "0123456789abcdef0123456789ABCDEF")
(closed (hex-text n from least) val
  (let (b (fresh 24))
    (rec go (n n k 0) (if (or n (< k least)) (do (store1 (+ b (- 23 k)) 0 (load1 (+ HEX 8 from (& n 15)) 0)) (go (>> n 4) (+ k 1))) (str-of (+ b (- 24 k)) k)))))
(closed (shown (v val)) val
  (if (= v 0) (str-text "nil") (= v TRUE) (str-text "true") (= v FALSE) (str-text "false")
    (or (str? v) (number? v)) (text-of v)
    (let (m (meta-method v "__tostring"))
      (if (!= m 0) (let (r (lua-first (lua-call-1 m v))) (if (str? r) r (fails "'__tostring' must return a string")))
        (str-join (str-join (type-name v) (str-text ": 0x")) (hex-text (+ 0x55550000 (* 32 (identity-of v))) 0 14))))))

;; Only the builder sees spare bytes. A string exposed to Lua must end in zero padding.
(closed (text-buffer) val (let (s (str-room 32)) (store4 s 8 0) s))
(closed (append-text (out val) (s val) from n) val
  (let (used (str-len out) end (+ used n)
        r (if (<= (+ BYTES end) (size-of out)) out
            (let (r (str-room (max end (* 2 used)))) (copy (+ (int r) BYTES) (+ (int out) BYTES) used) r)))
    (bytes-in r used s from n)
    (store4 r 8 end) r))
;; What the builder holds as a text of its own.
(def (text-done (out val)) val (str-part out 0 (str-len out)))
(closed (append-all (out val) (s val)) val (append-text out s 0 (str-len s)))
(closed (lib-print (f val) (l val)) val
  (let (n (list-count l) line (rec go (i 0 s (text-buffer))
        (if (= i n) (append-all s (letter 10)) (go (+ i 1) (append-all (if i (append-all s (letter (if JS 32 9))) s) (if JS (js-text (list-at l i) 1) (shown (list-at l i))))))))
    (do (write-text 1 line) (if JS (val 0) (lua-nothing)))))
(apart (lib-warn (f val) (l val)) val
  (let (s (rec go (i 0 s (text-buffer)) (if (= i (list-count l)) (text-done s) (go (+ i 1) (append-all s (need-text (+ i 1) "warn" (list-at l i)))))))
    (do
      (only-at-run)
      (if (says? s "@on") (do (store8 WARNS 0 1) 0) (says? s "@off") (do (store8 WARNS 0 0) 0) (load8 WARNS 0) (do (write-text 2 (str-join (str-text "Lua warning: ") (str-join s (letter 10)))) 0) 0)
      (lua-nothing))))
(room WARNS 8)
(def (lib-type (f val) (v val)) val (type-name v))
(closed (lib-tostring (f val) (v val)) val (shown v))
(closed (lib-tonumber (f val) (v val) (base val)) val (if (= base 0) (as-number v) (number-to v (need-int 2 "tonumber" base))))
(closed (number-to (v val) base) val
  (if (not (str? v)) (bad-argument 1 "tonumber" v "string") (> (- base 2) 34) (wrong-argument 2 "tonumber" (str-text "base out of range"))
    (let (n (str-len v)
          end (rec go (i n) (if (and (> i 0) (white (str-byte v (- i 1)))) (go (- i 1)) i))
          i (rec go (i 0) (if (and (< i end) (white (str-byte v i))) (go (+ i 1)) i))
          neg (and (< i end) (= (str-byte v i) '-')) i (+ i neg))
      (if (>= i end) (val 0)
        (rec go (i i x 0)
          (if (= i end) (int-val (if neg (- 0 x) x))
            (let (d (sign-value (str-byte v i))) (if (u< d base) (go (+ i 1) (+ (* x base) d)) (val 0)))))))))
(def (sign-value c) (if (digit? c) (- c '0') (u< (- (| c 32) 'a') 26) (- (| c 32) 87) -1))
(apart (lib-rawequal (f val) (a val) (b val)) val (lua-bool (raw-equal a b)))
(apart (lib-rawlen (f val) (v val)) val (if (table? v) (int-word (border-of v)) (str? v) (int-word (str-len v)) (wrong-argument 1 "rawlen" (str-text "table or string expected"))))
(def (need-table i name (v val)) val (if (table? v) v (bad-argument i name v "table")))
(closed (raw-get (t val) (k val)) val (let (k (key-of k)) (if (int? k) (integer-get t k) (slot-get (field-slot t k)))))
(apart (lib-rawget (f val) (t val) (k val)) val (raw-get (need-table 1 "rawget" t) k))
(apart (lib-rawset (f val) (t val) (k val) (w val)) val
  (let (k (key-of k) v (at-hand w) t (need-table 1 "rawset" t)) (do (raw-put t k v (if (int? k) 0 (field-slot t k))) (if (and (not JS) (= k (loadv ROOTS R-NEWINDEX))) (newindex-comes t)) t)))
(apart (lib-getmetatable (f val) (v val)) val (let (m (meta v)) (if (= m 0) m (let (own (under m (name-like "__metatable"))) (if (= own 0) m own)))))
;; Open: which metatable an object gets is what the facts of a finished program begin with.
(def (lib-setmetatable (f val) (t val) (m val)) val
  (if (not (table? t)) (bad-argument 1 "setmetatable" t "table")
    (not (or (= m 0) (table? m))) (bad-argument 2 "setmetatable" m "nil or table")
    (!= (if (= (meta-of t) 0) (val 0) (meta-method t "__metatable")) 0) (fails "cannot change a protected metatable")   ; facts tell of what it gets here
    (do (meta-set t m) t)))

(apart (lib-error (f val) (v val)) val (fail v))
(def (lib-assert (f val) (l val)) val
  (let (v (lua-pick l 0)) (if (lua-truth v) l (< (list-count l) 2) (fails "assertion failed!") (fail (list-at l 1)))))
(use "lua/math.qc")

;; What is thrown is what pcall gives: false and the error.
(closed (tried (l val)) val (list-with (list-1 (val TRUE)) (list-args (lua-pick l 0) (lua-rest l 1))))
(closed (lib-pcall (f val) (l val)) val
  (let (depth (open-depth) r (catch tried l)) (if (= (lua-pick r 0) FALSE) (list-2 (val FALSE) (unwound depth (lua-pick r 1))) r)))
(apart (lib-xpcall (f val) (l val)) val
  (let (depth (open-depth) r (catch tried (list-with (list-1 (lua-pick l 0)) (lua-rest l 2))))
    (if (= (lua-pick r 0) FALSE) (list-with (list-1 (val FALSE)) (lua-call-1 (lua-pick l 1) (unwound depth (lua-pick r 1)))) r)))
(def (as-list (x val)) val (part-to (list-room (count-in x)) x 0))

;; f has the table `package` behind its number.
(apart (lib-require (f val) (a val)) val
  (let (name (need-text 1 "require" a) loaded (loadv ROOTS R-LOADED) known (field-get loaded name))
    (if (!= known 0) known
      (let (package (loadv f 16) before (field-get package (str-text "preload")) ready (if (table? before) (field-get before name) (val 0)) path (field-get package (str-text "path")))
        (if (!= ready 0) (required name (lua-one-2 ready name (str-text ":preload:")))
          (rec go (i 0)
            (if (or (not (str? path)) (>= i (str-len path))) (fail (str-join (str-text "module '") (str-join name (str-text "' not found"))))
              (let (end (rec far (e i) (if (and (< e (str-len path)) (!= (str-byte path e) ';')) (far (+ e 1)) e)) file (place-named path i end name) entry (file-parsed file))
                (if entry (required name (lua-one-2 (main-closure entry) name file)) (go (+ end 1)))))))))))
(def (required (name val) (v val)) val
  (let (loaded (loadv ROOTS R-LOADED) v (if (= v 0) (field-get loaded name) v) v (if (= v 0) (val TRUE) v)) (do (raw-set loaded name v) v)))
;; path from i to end, with the name for each ?; a dot in it is a border between folders
(def (place-named (path val) i end (name val)) val
  (let (i (if (and (= (byte-or-0 path i) '.') (= (byte-or-0 path (+ i 1)) '/')) (+ i 2) i))
    (rec go (i i out (text-buffer))
      (if (>= i end) (text-done out)
        (!= (str-byte path i) '?') (go (+ i 1) (append-text out path i 1))
        (go (+ i 1) (rec put (k 0 out out) (if (= k (str-len name)) out (put (+ k 1) (if (= (str-byte name k) '.') (append-all out (letter '/')) (append-text out name k 1))))))))))

(apart (lib-select (f val) (l val)) val
  (let (n (- (list-count l) 1) a (lua-pick l 0))
    (if (and (str? a) (= (str-len a) 1) (= (str-byte a 0) '#')) (int-word n)
      (let (i (need-int 1 "select" a) i (if (< i 0) (+ n i 1) i))
        (if (<= i 0) (wrong-argument 1 "select" (str-text "index out of range")) (lua-rest l (min i (+ n 1))))))))
;; Behind their number these hold the function that they give to a loop.
(def (lib-ipairs (f val) (v val)) val (list-3 (loadv f 16) v (int-word 0)))
(def (lib-next-element (f val) (t val) (i val)) val
  (let (i (int-word (+ (int-of i) 1)) v (lua-index t i)) (if (= v 0) v (list-2 i v))))
(def (lib-pairs (f val) (v val)) val
  (let (m (meta-method v "__pairs"))
    (if (= m 0) (list-3 (loadv f 16) v (val 0))
      (let (r (lua-call-1 m v)) (list-3 (lua-pick r 0) (lua-pick r 1) (lua-pick r 2))))))
(def (says? (s val) t) (str-same s (str-text t)))
(def (heap-used) (+ (- (load8 HEAP 0) (load8 HEAP 96)) (- (load8 HEAP 64) (load8 HEAP 56))))
(apart (lib-collectgarbage (f val) (a val)) val
  (let (what (if (= a 0) (str-text "collect") (need-text 1 "collectgarbage" a)))
    (only-at-run)
    (if (says? what "collect") (do (collect 0) (int-word 0))
      (says? what "count") (num-val (f/ (float (heap-used)) 1024.0))
      (says? what "step") (do (collect 0) TRUE)
      (says? what "isrunning") TRUE
      (or (says? what "incremental") (says? what "generational")) (str-text "incremental")
      (or (says? what "stop") (says? what "restart") (says? what "setpause") (says? what "setstepmul")) (int-word 0)
      (wrong-argument 1 "collectgarbage" (str-join (str-text "invalid option '") (str-join what (str-text "'")))))))
(closed (lib-next (f val) (t val) (k val)) val (if (table? t) (next-pair t k) (bad-argument 1 "next" t "table")))

;; TEXTS
(closed (padded (s val) width left zero) val
  (let (n (str-len s) more (- width n))
    (if (<= more 0) s
      (= width 1) (letter (if zero '0' ' '))
      (let (r (str-room width) at (+ (int r) BYTES) sign- (and zero (> n 0) (not (digit? (str-byte s 0)))))
        (do
          (rec go (i 0) (if (< i width) (do (store1 (+ at i) 0 (if zero '0' ' ')) (go (+ i 1)))))
          (if left (copy at (+ (int s) BYTES) n)
            (do (if sign- (store1 at 0 (str-byte s 0))) (copy (+ at more sign-) (+ (int s) BYTES sign-) (- n sign-))))
          r)))))
(apart (lib-format (f val) (l val)) val
  (let (s (need-text 1 "format" (lua-pick l 0)) n (str-len s))
    (rec go (i 0 from 0 arg 1 out (text-buffer))
      (if (>= i n) (text-done (append-text out s from (- n from)))
        (!= (str-byte s i) '%') (go (+ i 1) from arg out)
        (= (byte-or-0 s (+ i 1)) '%') (go (+ i 2) (+ i 2) arg (append-text out s from (- (+ i 1) from)))
        (let (out (append-text out s from (- i from))
              i (+ i 1)
              flags (rec more (i i) (case (byte-or-0 s i) ('-' '0' '+' ' ' '#') (more (+ i 1)) i))
              left (flag s i flags '-') zero (flag s i flags '0') plus (flag s i flags '+')
              w (number-end s flags) width (whole-in s flags w)
              point (= (byte-or-0 s w) '.') p (if point (number-end s (+ w 1)) w) digits- (if point (whole-in s (+ w 1) p) -1)
              c (byte-or-0 s p) v (lua-pick l arg))
          (if (>= arg (list-count l)) (bad-argument (+ arg 1) "format" (val 0) (case c 's' "string" "number"))
            (go (+ p 1) (+ p 1) (+ arg 1) (append-all out (padded (plussed (formatted c v (+ arg 1) digits-) (and plus (!= c 's'))) width left (and zero (not left) (!= c 's')))))))))))
(def (plussed (s val) plus) val (if (and plus (!= (str-byte s 0) '-')) (str-join (str-text "+") s) s))
(def (byte-or-0 (s val) i) (if (< i (str-len s)) (str-byte s i) 0))
(def (flag (s val) from to c) (rec go (i from) (if (>= i to) 0 (= (str-byte s i) c) 1 (go (+ i 1)))))
(def (number-end (s val) i) (if (digit? (byte-or-0 s i)) (number-end s (+ i 1)) i))
(def (whole-in (s val) from to) (rec go (i from n 0) (if (< i to) (go (+ i 1) (+ (* n 10) (- (str-byte s i) '0'))) n)))
(closed (formatted c (v val) arg p) val
  (case c
    's' (let (s (shown v)) (if (and (>= p 0) (< p (str-len s))) (str-part s 0 p) s))
    ('d' 'i') (let (s (int-text (need-int arg "format" v))) (if (> p 0) (padded s p 0 1) s))
    'x' (hex-text (need-int arg "format" v) 0 (if (> p 0) p 1))
    'X' (hex-text (need-int arg "format" v) 16 (if (> p 0) p 1))
    'c' (letter (& (need-int arg "format" v) 255))
    'f' (let (b (fresh 2048) n (fixed-text (need-number arg "format" v) (if (< p 0) 6 p) b)) (str-of b n))
    ('g' 'G') (let (b (fresh 2048) n (short-text (need-number arg "format" v) (if (< p 0) 6 p) b)) (in-case c b n))
    ('e' 'E') (let (b (fresh 2048) n (power-form (need-number arg "format" v) (if (< p 0) 6 p) b)) (in-case c b n))
    ('a' 'A') (let (b (fresh 64) n (hex-float (need-number arg "format" v) b)) (in-case c b n))
    'o' (octal-text (need-int arg "format" v))
    'u' (int-text (need-int arg "format" v))
    'q' (in-quotes v)
    'p' (if (or (= v 0) (number? v) (!= (tag-of v) 0)) (str-text "(null)") (str-join (str-text "0x") (hex-text (+ 0x55550000 (* 32 (identity-of v))) 0 14)))
    (fail (str-join (str-text "invalid conversion '%") (str-join (if c (letter c) (str-text "")) (str-text "' to 'format'"))))))

(closed (in-case c b n) val
  (do (if (< c 'a') (rec go (i 0) (if (< i n) (do (let (k (load1 (+ b i) 0)) (if (u< (- k 'a') 26) (store1 (+ b i) 0 (- k 32)))) (go (+ i 1)))))) (str-of b n)))
(closed (octal-text n) val (let (b (fresh 24)) (rec go (n n p (+ b 24)) (let (p (- p 1)) (do (store1 p 0 (+ '0' (& n 7))) (if (>> n 3) (go (>> n 3) p) (str-of p (- (+ b 24) p))))))))
;; like C's %.{p}e and %a
(closed (power-form (x num) p out)
  (if (odd-num x) (odd-text x out)
    (let (end (+ (fresh 2000) 2000) n (+ p 1) g (digits-of x n end)) (- (power-text g (digits-text (- end n) n 0 (- 0 p) (sign-text x out))) out))))
(closed (hex-float (x num) out)
  (if (odd-num x) (odd-text x out)
    (let (w (& (int x) HIGHEST) e (>> w 52) m (& w (- (<< 1 52) 1)) o (sign-text x out)
          o (do (store1 o 0 '0') (store1 o 1 'x') (store1 o 2 (if e '1' '0')) (if m (store1 o 3 '.')) (+ o 3 (!= m 0)))
          o (rec go (o o m m) (if m (do (store1 o 0 (load1 (+ HEX 8 (>> m 48)) 0)) (go (+ o 1) (& (<< m 4) (- (<< 1 52) 1)))) o))
          e (if (= w 0) 0 (= e 0) -1022 (- e 1023)) t (int-text e))
      (do (store1 o 0 'p') (store1 o 1 '+') (let (o (+ o 1 (>= e 0))) (do (copy o (+ (int t) BYTES) (str-len t)) (- (+ o (str-len t)) out)))))))
(closed (in-quotes (v val)) val
  (if (float? v) (let (x (num-of v))
      (if (not (f= x x)) (str-text "(0/0)") (odd-num x) (str-text (if (f< x 0.0) "-1e9999" "1e9999")) (let (b (fresh 64)) (str-of b (hex-float x b)))))
    (whole? v) (if (= (int-of v) LOWEST) (str-text "0x8000000000000000") (int-text (int-of v)))
    (not (str? v)) (if (or (= v 0) (= (tag-of v) T-BOOL)) (shown v) (fails "value has no literal form"))
    (rec go (i 0 out (append-all (text-buffer) (letter 34)))
      (if (= i (str-len v)) (text-done (append-all out (letter 34)))
        (let (c (str-byte v i))
          (go (+ i 1)
            (if (or (= c 34) (= c 92) (= c 10)) (append-text (append-all out (letter 92)) v i 1)
              (or (< c 32) (= c 127)) (append-all (append-all out (letter 92)) (padded (int-text c) (if (digit? (byte-or-0 v (+ i 1))) 3 1) 0 1))
              (append-text out v i 1))))))))

(apart (lib-clock (f val)) val
  (let (t (fresh 16)) (do (only-at-run) (sys 228 2 t) (num-val (f+ (float (load8 t 0)) (f/ (float (load8 t 8)) 1000000000.0))))))
(apart (lib-exit (f val) (c val)) val (let (n (if (= c 0) 0 (= c TRUE) 0 (= c FALSE) 1 (need-int 1 "exit" c))) (do (only-at-run) (sys 231 n) c)))

(def (listing f) (do (note (fn f) LISTED) f))
;; A LIBRARY IS DATA: for each table, a name or the number of its root, and then its rows: names, the function for them (each next name has the next
;; function), ALL if it gets its arguments as a list, and what it holds: the root, or a STEP, a function that it gives to a loop.
(def ALL 1) (def ROOT 2) (def ALL-ROOT 3) (def STEP 4) (def ALL-STEP 5)
(def (bind-lib (t val) name f how x) val
  (let (holds (if (& how STEP) (make-closure x 0 0) (loadv ROOTS x))
        c (make-closure (if (& how ALL) (listing f) f) (& how ALL) (+ JS (!= (& how (| ROOT STEP)) 0))))
    (if JS (store8 c 16 0)) (if (& how (| ROOT STEP)) (store8 c (+ 16 (* 8 JS)) holds))
    (raw-set t (name-of name) c) c))
(def (bind-row (t val) at)
  (let (end (behind-term at) to (rec go (p (+ at 8)) (if (= (term-kind (load8 p 0)) TERM-TOKEN) (go (+ p 8)) p)) many (>> (- end to) 3))
    (rec go (p (+ at 8) f (term-number (load8 to 0)))
      (if (< p to)
        (do (bind-lib t (term-place (load8 p 0)) f (if (> many 1) (term-number (load8 to 8)) 0) (if (> many 2) (term-number (load8 to 16)) 0))
            (go (+ p 8) (+ f 1)))))))
(def (bind-rows (t val) at end) (if (< at end) (do (bind-row t at) (bind-rows t (behind-term at) end))))
(def (bind-list (t val) at) (bind-rows t (+ at 8) (behind-term at)))
(def (bind-all at)
  (let (end (behind-term at))
    (rec go (s (+ at 8))
      (if (< s end)
        (let (w (load8 s 8))
          (bind-rows (if (= (term-kind w) TERM-TOKEN) (part (term-place w)) (loadv ROOTS (term-number w))) (+ s 16) (behind-term s))
          (go (behind-term s)))))))
(def (part name) val
  (let (t (new-table) k (name-of name)) (do (raw-set (loadv ROOTS R-GLOBALS) k t) (raw-set (loadv ROOTS R-LOADED) k t) t)))
(def (standard-made n) val (let (t (file-of n)) (do (standard-set n t) t)))
(data (LUA-LIBRARY)
  (R-GLOBALS ("print" lib-print ALL) ("type" lib-type) ("tostring" lib-tostring) ("tonumber" lib-tonumber) ("error" lib-error) ("assert" lib-assert ALL)
    ("pcall" lib-pcall ALL) ("xpcall" lib-xpcall ALL) ("select" lib-select ALL) ("pairs" lib-pairs ROOT R-NEXT) ("ipairs" lib-ipairs STEP lib-next-element)
    ("getmetatable" lib-getmetatable) ("setmetatable" lib-setmetatable) ("rawequal" lib-rawequal) ("rawlen" lib-rawlen) ("rawget" lib-rawget)
    ("rawset" lib-rawset) ("collectgarbage" lib-collectgarbage) ("warn" lib-warn ALL))
  ("string" ("len" lib-len) ("sub" lib-sub) ("byte" lib-byte) ("char" lib-char ALL) ("upper" lib-upper) ("lower" lib-lower) ("rep" lib-rep)
    ("reverse" lib-reverse) ("format" lib-format ALL) ("find" lib-find) ("match" lib-match) ("gmatch" lib-gmatch STEP lib-next-match)
    ("gsub" lib-gsub) ("pack" lib-string-pack ALL) ("packsize" lib-packsize) ("unpack" lib-string-unpack) ("dump" lib-dump))
  ("coroutine" ("create" lib-create) ("resume" lib-resume ALL) ("yield" lib-yield ALL) ("wrap" lib-wrap)
    ("status" lib-costatus) ("running" lib-running) ("isyieldable" lib-isyieldable) ("close" lib-close))
  ("table" ("insert" lib-insert ALL) ("remove" lib-remove) ("concat" lib-concat) ("unpack" lib-unpack) ("pack" lib-pack ALL) ("sort" lib-sort) ("move" lib-move))
  ("math" ("sqrt" lib-sqrt) ("abs" lib-abs) ("floor" lib-floor) ("ceil" lib-ceil) ("max" lib-max ALL) ("min" lib-min ALL) ("sin" lib-sin) ("cos" lib-cos)
    ("tan" lib-tan) ("asin" lib-asin) ("acos" lib-acos) ("atan" lib-atan) ("exp" lib-exp) ("log" lib-log) ("deg" lib-deg) ("rad" lib-rad)
    ("fmod" lib-fmod) ("modf" lib-modf) ("tointeger" lib-tointeger) ("type" lib-math-type) ("ult" lib-ult) ("random" lib-random) ("randomseed" lib-randomseed))
  ("os" ("clock" lib-clock) ("time" lib-time) ("date" lib-date) ("exit" lib-exit) ("getenv" lib-getenv) ("remove" lib-os-remove) ("rename" lib-os-rename)
    ("tmpname" lib-tmpname) ("difftime" lib-difftime) ("setlocale" lib-setlocale) ("execute" lib-execute))
  (R-FILES ("__tostring" lib-file-text) ("__close" lib-file-shut))
  ("io" ("read" lib-io-read ALL) ("write" lib-io-write ALL) ("lines" lib-io-lines ALL-STEP lib-next-line) ("open" lib-open) ("close" lib-file-close) ("input" lib-io-input)
    ("output" lib-io-output) ("type" lib-io-type) ("flush" lib-file-flush) ("tmpfile" lib-tmpfile) ("popen" lib-popen))
  ("utf8" ("char" lib-utf8-char ALL) ("len" lib-utf8-len) ("codepoint" lib-codepoint) ("offset" lib-utf8-offset) ("codes" lib-codes))
  ("debug" ("traceback" lib-traceback) ("getinfo" lib-getinfo) ("sethook" lib-sethook) ("getmetatable" lib-getmetatable) ("setmetatable" lib-setmetatable)))
(data (FILE-METHODS) ("read" lib-file-read ALL) ("write" lib-file-write ALL) ("lines" lib-file-lines ALL-STEP lib-next-line) ("close" lib-file-close) ("seek" lib-file-seek)
  ("flush" lib-file-flush) ("setvbuf" lib-file-flush))
(data (LOADERS) ("load" lib-load) ("loadfile" lib-loadfile) ("dofile" lib-dofile))
(def (global name) val (raw-get (loadv ROOTS R-GLOBALS) (name-of name)))
(closed (library)
  (let (g (new-table) loaded (new-table) m (new-table) w (new-table))
    (store8 ROOTS R-GLOBALS g) (store8 ROOTS R-LOADED loaded) (store8 ROOTS R-FILES m)
    (raw-set g (name-of "_G") g) (raw-set loaded (name-of "_G") g) (raw-set g (name-of "_VERSION") (str-text "Lua 5.4"))
    (store8 ROOTS R-NEXT (bind-lib g "next" lib-next 0 0))
    (bind-all (LUA-LIBRARY))
    (let (texts (new-table)) (raw-set texts (loadv ROOTS R-INDEX) (global "string")) (store8 ROOTS R-STRINGS texts))
    (lib-with (global "coroutine") "wrap" lib-wrap (make-closure (listing lib-wrapped) 1 0))
    (let (m (global "math"))
      (raw-set m (name-of "pi") (num-val (num 0x400921fb54442d18))) (raw-set m (name-of "huge") (num-val (num 0x7ff0000000000000)))
      (raw-set m (name-of "maxinteger") (boxed-int HIGHEST)) (raw-set m (name-of "mininteger") (boxed-int LOWEST)))
    (bind-list w (FILE-METHODS))
    (raw-set m (loadv ROOTS R-INDEX) w) (raw-set m (name-of "__name") (str-text "FILE*"))
    (let (i (global "io")) (raw-set i (name-of "stdin") (standard-made 0)) (raw-set i (name-of "stdout") (standard-made 1)) (raw-set i (name-of "stderr") (file-of 2)))
    (let (u (global "utf8") c (make-closure lib-codes 0 2))
      (store8 c 16 (make-closure lib-next-code 0 0)) (store8 c 24 (make-closure lib-next-code-lax 0 0)) (raw-set u (name-of "codes") c)
      (raw-set u (name-of "charpattern") (let (s (str-room 14)) (do (store8 s BYTES 0x5dfd2dc27f2d005b) (store8 s (+ BYTES 8) 0x2a5dbf2d805b) s))))
    (let (p (part "package"))
      (raw-set p (name-of "loaded") loaded) (raw-set p (name-of "path") (str-text "./?.lua;./?/init.lua"))
      (raw-set p (name-of "cpath") (str-text "")) (raw-set p (name-of "preload") (new-table))
      (arg-made)
      (bind-list g (LOADERS)) (lib-with g "require" lib-require p) 0)))
(def (lib-with (t val) name f (x val)) (let (c (make-closure f 0 1)) (do (store8 c 16 x) (raw-set t (name-of name) c))))
(def (argument-name) val (name-of (if JS "scriptArgs" "arg")))
;; Lua keeps argv[0] outside its list. Reserve it with a string so layout selection retains the key.
(def (arg-made)
  (let (t (new-table))
    (if (not JS) (raw-set t (int-word 0) (argument-name)))
    (store8 ROOTS R-ARG t) (raw-set (loadv ROOTS R-GLOBALS) (argument-name) t)))

(def (fixed-objects from end) (store8 HEAP 72 from) (store8 HEAP 80 end))
(rooms LIBRARY 24 build-library)   ; the first object behind the texts, the state that a run starts from, its end
;; A closed image keeps its objects in place. In an open image they must be
;; movable again for the next specialization. Start in the upper half so the
;; first collection can grow from the beginning of the page.
(closed (resumed open)
  (if (region?) (store8 REGION 40 INITIAL))
  (let (state (load8 (fn 0) 56) size (size-of (val state)) roots (- size 8)
        objects (+ state size) end (load8 (fn 0) 48) at (pages FIRST-HEAP) start (+ at HALF-SPACE))
    (store8 ROOT-SIZE 0 roots) (store8 HEAP 32 (vals)) (copy8 ROOTS (+ state 8) (>> roots 3))
    (let (free (if open
            (do ;; The spent snapshot and any space before new objects are one opaque block.
                (store8 state 0 (header K-BYTES PLAIN (- (take 0) state)))
                (moving-objects objects end)
                (survivors start (vals)))
            (do (fixed-objects objects end) start)))
      (spaces! at SPACE-SIZE start start FIRST-BUDGET 0) (store8 HEAP 0 free) 0)))
(closed (run-app (l val)) val (do (lua-call-list (loadv ROOTS R-MAIN) l) (val TRUE)))
;; A finished program reads only the pages that it needs.
(closed (app sp) (do (resumed 0) (pages-alone (pointer (& (load8 (fn 0) 56) (- 0 PAGE))) (load8 (fn 0) 8)) (lua-main sp 0 run-app)))
;; The names that rules of the language look for often are at hand and have their homes.
(def (rule-named root home text) (let (k (name-of text)) (do (store2 k 6 home) (store8 ROOTS root k))))
;; QX builds the library in the target arena. OWN is scratch until the collector
;; packs the live objects into the same state format used for a finished program.
(closed (build-library p)
  (let (scratch (+ OWN (* JS (>> SPACE-SIZE 1))) objects (+ scratch SPACE-SIZE) layouts (+ objects SPACE-SIZE))   ; each language builds in a place of its own
    (clear-wide ROOTS ROOT-CAPACITY) (clear-wide HEAP 104) (store8 CELL-COUNT 0 0)
    (store8 p 0 (take 0)) (store8 (fn 0) 8 layouts)
    (store8 ROOT-SIZE 0 (fixed-roots)) (spaces! scratch SPACE-SIZE scratch scratch SPACE-SIZE 0) (tables-start)
    ;; It never moves, so that mix can know it.
    (store8 ROOTS R-NOTHING (| (<< T-MANY TAG) (int (room-for K-LIST 2 16 0))))
    ;; 410 names plus a quarter spare fit the 512 buckets of the initial index.
    (store8 ROOTS R-NAMES (new-layout 0 410 0)) (reserved-start)
    (store8 ROOTS R-OVERFLOW (list-2 (val FALSE) (str-text "stack overflow")))
    (rule-named R-INDEX INDEX-HOME "__index") (rule-named R-NEWINDEX 2 "__newindex") (rule-named R-EQ (if JS 0 3) (if JS "prototype" "__eq")) (rule-named R-LEN (if JS 1 4) (if JS "length" "__len")) (name-of "__metatable")
    (store8 ROOTS R-TYPE-NIL (name-of (if JS "undefined" "nil")))
    (store8 ROOTS R-TYPE-BOOL (name-of "boolean"))
    (store8 ROOTS R-TYPE-NUM (name-of "number"))
    (store8 ROOTS R-TYPE-STR (name-of "string"))
    (store8 ROOTS R-TYPE-TABLE (name-of (if JS "object" "table")))
    (store8 ROOTS R-TYPE-FN (name-of "function"))
    (store8 ROOTS R-TYPE-USER (name-of "userdata"))
    (store8 ROOTS R-TYPE-THREAD (name-of "thread"))
    ;; Only the __index transition must keep its identity across the library and
    ;; user tables. Make it first so it owns the empty layout's shared key array.
    (let (empty (loadv ROOTS R-EMPTY) index (layout-with empty (loadv ROOTS R-INDEX)))
      (if JS (js-library) (library))
      (store8 empty 48 index))
    ;; Collect permanent data first with the library as roots, then the library itself.
    (fixed-objects objects (load8 HEAP 0)) (moving-objects layouts (take 0))
    (store8 (fn 0) 8 (survivors (load8 p 0) (vals)))
    (fixed-objects 0 0) (moving-objects objects layouts)
    (store8 p 8 (state)) (store8 p 16 (load8 (fn 0) 48))))
(def (begun open) (store8 (fn 0) 56 (load8 LIBRARY 8)) (store8 (fn 0) 48 (load8 LIBRARY 16)) (resumed open))   ; from the library alone
(rare (c-text p) val (str-of p (rec go (n 0) (if (load1 (+ p n) 0) (go (+ n 1)) n))))
;; The main function of a chunk, number f.
(rare (main-closure f) val (let (c (lua-closure f 1)) (do (store8 c (up-word 0) (loadv ROOTS R-GLOBALS)) c)))
;; The stack has no room left. Any other bad address is a fault of ours. What may not stop halfway (`collect`, `compile-live`) asks for its room first.
(def STACK-SIZE (<< 1 26))
(room STACK-TOP 8)
(closed (overflowed signal info)
  (let (addr (load8 info 16)
        base (if (or (= (load8 THREAD 0) 0) (= (load8 THREAD 0) MAIN-THREAD)) (load8 STACK-TOP 0) (load8 THREAD 0)))
    (if (or (u< (- (+ base STACK-SIZE) addr) (* 3 STACK-SIZE))
            (u< (- (+ (load8 HEAP 32) (* 2 STACK-SIZE)) addr) (* 4 STACK-SIZE)))
      (throw (loadv ROOTS R-OVERFLOW)) (sys 231 139))))
;; The name is argument zero. Only the remaining arguments go to the chunk.
(closed (lua-main sp at run)
  (let (name (c-text (load8 (+ sp 8 (* 8 at)) 0)) n (- (load8 sp 0) at 1) l (fixed-list n) t (loadv ROOTS R-ARG))
    (do
      (store8 STACK-TOP 0 sp) (stack-guarded (code-of overflowed) STACK-SIZE)
      (list-set t (new-list-at HEAP (+ n JS))) (count-set t (+ n JS))
      (if JS (do (at-set (list-of t) 1 name) (js-sized t (+ n 1)))
        (do (store4 (list-of t) 12 BEYOND) (store8 (field-slot t (int-word 0)) 0 name)))
      (rec go (i 0) (if (< i n) (let (a (c-text (load8 (+ sp 16 (* 8 (+ at i))) 0))) (list-put l i a) (at-set (list-of t) (+ i 1 JS) a) (go (+ i 1)))))
      (let (r (catch run l))
        (if (= r TRUE) 0
          (do (write-text 2 (str-join (str-text (if JS "js: " "lua: ")) (str-join (shown (unwound 0 (lua-pick r 1))) (str-text "\n")))) 1))))))
