;; LUA'S LIBRARY, as much of it as the benchmarks use. A function gets itself and its arguments; a listed one gets them as a list.
(use "lua/ops.qc")

(def (write-text fd (s val)) (only-at-run) (sys 1 fd (+ (int s) BYTES) (str-len s)))
(rare (bad-argument i name (v val) wanted) val
  (fail (str-join (str-join (str-text "bad argument #") (int-text i)) (str-join (str-join (str-text " to '") (str-text name))
    (str-join (str-text "' (") (str-join (str-text wanted) (str-join (str-text " expected, got ") (str-join (if (= v 0) (str-text "no value") (type-name v)) (str-text ")")))))))))
(def (number-needed i name (v val)) val (let (n (as-number v)) (if (= n 0) (bad-argument i name v "number") n)))
(def (need-number i name (v val)) num (to-num (number-needed i name v)))
(def (need-int i name (v val)) (if (int? v) (int-of v) (int-needed i name v)))
(rare (int-needed i name (v val)) (as-int (number-needed i name v)))
(def (need-text i name (v val)) val (if (str? v) v (text-needed i name v)))
(rare (text-needed i name (v val)) val (let (s (text-of v)) (if (= s 0) (bad-argument i name v "string") s)))

(def HEX "0123456789abcdef0123456789ABCDEF")
(def (hex-text n from least) val
  (let (b (fresh 24))
    (rec go (n n k 0) (if (or n (< k least)) (do (store1 (+ b (- 23 k)) 0 (load1 (+ HEX 8 from (& n 15)) 0)) (go (>> n 4) (+ k 1))) (str-of (+ b (- 24 k)) k)))))
(def (shown (v val)) val
  (if (= v 0) (str-text "nil") (= v TRUE) (str-text "true") (= v FALSE) (str-text "false")
    (or (str? v) (number? v)) (text-of v)
    (let (m (meta-method v "__tostring"))
      (if (!= m 0) (let (r (lua-first (lua-call-1 m v))) (if (str? r) r (fails "'__tostring' must return a string")))
        (str-join (str-join (type-name v) (str-text ": 0x")) (hex-text (+ 0x55550000 (* 32 (identity-of v))) 0 14))))))

;; Only the builder sees spare bytes. A string exposed to Lua must end in zero padding.
(def (text-buffer) val (let (s (str-room 32)) (store4 s 8 0) s))
(def (append-text (out val) (s val) from n) val
  (let (used (str-len out) end (+ used n)
        r (if (<= (+ BYTES end) (size-of out)) out
            (let (r (str-room (max end (* 2 used)))) (copy (+ (int r) BYTES) (+ (int out) BYTES) used) r)))
    (copy (+ (int r) BYTES used) (+ (int s) BYTES from) n)
    (store4 r 8 end) r))
(def (append-all (out val) (s val)) val (append-text out s 0 (str-len s)))
(def (lib-print (f val) (l val)) val
  (let (n (list-count l) line (rec go (i 0 s (text-buffer))
        (if (= i n) (append-all s (letter 10)) (go (+ i 1) (append-all (if i (append-all s (letter 9)) s) (shown (list-at l i)))))))
    (do (write-text 1 line) (lua-nothing))))
(def (lib-write (f val) (l val)) val
  (rec go (i 1) (if (< i (list-count l)) (do (write-text 1 (need-text i "write" (list-at l i))) (go (+ i 1))) (lua-pick l 0))))
(def (lib-type (f val) (v val)) val (type-name v))
(def (lib-tostring (f val) (v val)) val (shown v))
(def (lib-tonumber (f val) (v val)) val (as-number v))
(def (lib-next (f val) (t val) (k val)) val (if (table? t) (next-pair t k) (bad-argument 1 "next" t "table")))
(def (lib-setmetatable (f val) (t val) (m val)) val
  (if (not (table? t)) (bad-argument 1 "setmetatable" t "table")
    (not (or (= m 0) (table? m))) (bad-argument 2 "setmetatable" m "nil or table")
    (!= (if (= (meta-of t) 0) (val 0) (meta-method t "__metatable")) 0) (fails "cannot change a protected metatable")   ; facts tell of what it gets here
    (do (meta-set t m) t)))

;; ERRORS. What is thrown is what pcall gives: false and the error.
(def (lib-error (f val) (v val)) val (fail v))
(def (lib-assert (f val) (l val)) val
  (let (v (lua-pick l 0)) (if (lua-truth v) l (< (list-count l) 2) (fails "assertion failed!") (fail (list-at l 1)))))
(def (tried (l val)) val (list-with (list-1 (val TRUE)) (list-args (lua-pick l 0) (lua-rest l 1))))
(def (lib-pcall (f val) (l val)) val
  (let (depth (open-depth) r (catch tried l)) (if (= (lua-pick r 0) FALSE) (list-2 (val FALSE) (unwound depth (lua-pick r 1))) r)))

;; TEXTS
(def (lower c) (if (u< (- c 'A') 26) (+ c 32) c))
(def (lib-lower (f val) (a val)) val
  (let (s (need-text 1 "lower" a) n (str-len s))
    (if (= n 1) (letter (lower (str-byte s 0)))
      (let (r (str-part s 0 n)) (rec go (i 0) (if (< i n) (do (store1 (+ (int r) i) BYTES (lower (str-byte r i))) (go (+ i 1))) r))))))
(def (lib-sub (f val) (a val) (b val) (c val)) val
  (let (s (need-text 1 "sub" a) n (str-len s) i (need-int 2 "sub" b) j (if (= c 0) -1 (need-int 3 "sub" c)))
    (if (and (= i j) (u< (- i 1) n)) (letter (str-byte s (- i 1)))
      (let (i (if (> i 0) i (= i 0) 1 (< (+ n i) 0) 1 (+ n i 1)) j (if (> j n) n (>= j 0) j (+ n j 1)))
        (if (> i j) (str-text "")
          (and (= i 1) (= j n)) s
          (str-part s (- i 1) (- (+ j 1) i)))))))
(def (padded (s val) width left zero) val
  (let (n (str-len s) more (- width n))
    (if (<= more 0) s
      (= width 1) (letter (if zero '0' ' '))
      (let (r (str-room width) at (+ (int r) BYTES) sign- (and zero (> n 0) (not (digit? (str-byte s 0)))))
        (do
          (rec go (i 0) (if (< i width) (do (store1 (+ at i) 0 (if zero '0' ' ')) (go (+ i 1)))))
          (if left (copy at (+ (int s) BYTES) n)
            (do (if sign- (store1 at 0 (str-byte s 0))) (copy (+ at more sign-) (+ (int s) BYTES sign-) (- n sign-))))
          r)))))
(def (lib-format (f val) (l val)) val
  (let (s (need-text 1 "format" (lua-pick l 0)) n (str-len s))
    (rec go (i 0 from 0 arg 1 out (text-buffer))
      (if (>= i n) (let (r (append-text out s from (- n from))) (str-part r 0 (str-len r)))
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
(def (formatted c (v val) arg p) val
  (case c
    's' (let (s (shown v)) (if (and (>= p 0) (< p (str-len s))) (str-part s 0 p) s))
    ('d' 'i') (let (s (int-text (need-int arg "format" v))) (if (> p 0) (padded s p 0 1) s))
    'x' (hex-text (need-int arg "format" v) 0 (if (> p 0) p 1))
    'X' (hex-text (need-int arg "format" v) 16 (if (> p 0) p 1))
    'c' (letter (& (need-int arg "format" v) 255))
    'f' (let (b (fresh 2048) n (fixed-text (need-number arg "format" v) (if (< p 0) 6 p) b)) (str-of b n))
    'g' (let (b (fresh 2048) n (short-text (need-number arg "format" v) (if (< p 0) 6 p) b)) (str-of b n))
    (fails "invalid conversion to 'format'")))

;; NUMBERS
(def (lib-sqrt (f val) (x val)) val
  (num-val (fsqrt (if (float? x) (num-of x) (need-number 1 "sqrt" x)))))
(def (lib-abs (f val) (x val)) val
  (if (int? x) (let (n (int48 x) sign (>>> n 63)) (int-val (^ (+ n sign) sign)))
    (float? x) (num-val (magnitude (num-of x)))
    (if (boxed? x) (let (n (load8 x 8) sign (>>> n 63)) (int-val (^ (+ n sign) sign)))
      (num-val (magnitude (need-number 1 "abs" x))))))
(def (lib-floor (f val) (x val)) val
  (if (or (int? x) (boxed? x)) x
    (let (y (num-val (floor (if (float? x) (num-of x) (need-number 1 "floor" x)))) w (whole-of y)) (if (= w 0) y w))))
(def (lib-max (f val) (l val)) val
  (rec go (i 1 m (number-needed 1 "max" (lua-pick l 0)))
    (if (< i (list-count l)) (let (v (number-needed (+ i 1) "max" (list-at l i))) (go (+ i 1) (if (lua-lt m v) v m))) m)))
;; x = n * pi/2 + r, pi/2 in two parts; then the series of the sine or cosine of r, |r| < pi/4
(def (lib-sin (f val) (x val)) val (num-val (turned (need-number 1 "sin" x) 0)))
(def (lib-cos (f val) (x val)) val (num-val (turned (need-number 1 "cos" x) 1)))
(def (turned (x num) quarter) num
  (if (odd-num x) F-NAN
    (let (n (floor (f+ (f* x (num 0x3fe45f306dc9c883)) 0.5)) a (f- x (f* n (num 0x3ff921fb54400000))) w (f* n 0.0000000000607710050650619)
          r (f- a w) e (f- (f- a r) w) q (+ (trunc n) quarter) z (f* r r)
          y (if (& q 1)
              (f+ (f- 1.0 (f* z 0.5)) (f- (f* (f* z z) (f+ (num 0x3fa555555555554c) (f* z (f+ (num 0xbf56c16c16c15177) (f* z (f+ (num 0x3efa01a019cb1590)
                (f* z (f+ (num 0xbe927e4f809c52ad) (f* z (f+ (num 0x3e21ee9ebdb4b1c4) (f* z (num 0xbda8fae9be8838d4)))))))))))) (f* r e)))
              (f+ r (f+ e (f* (f* z r) (f+ (num 0xbfc5555555555549) (f* z (f+ (num 0x3f8111111110f8a6) (f* z (f+ (num 0xbf2a01a019c161d5)
                (f* z (f+ (num 0x3ec71de357b1fe7d) (f* z (f+ (num 0xbe5ae5e68a2b9ceb) (f* z (num 0x3de5d93a5acfd57c))))))))))))))))
      (if (& q 2) (f- 0.0 y) y))))

(def (lib-clock (f val)) val
  (let (t (fresh 16)) (do (only-at-run) (sys 228 2 t) (num-val (f+ (float (load8 t 0)) (f/ (float (load8 t 8)) 1000000000.0))))))
(def (lib-exit (f val) (c val)) val (let (n (if (= c 0) 0 (= c TRUE) 0 (= c FALSE) 1 (need-int 1 "exit" c))) (do (only-at-run) (sys 231 n) c)))

;; the text of a file, outside the heap: START and LENGTH; 0 if there is none
(room FILE 16)
(def (file-read (name val))
  (let (fd (sys 2 (+ (int (str-join name (str-text "\0"))) BYTES) 0 0))
    (if (< fd 0) 0
      (let (n (sys 8 fd 0 2) p (sys 9 0 (+ n 8) 1 2 fd 0)) (do (sys 3 fd) (store8 FILE 0 p) (store8 FILE 8 n) 1)))))
(def (lib (t val) name f listed) val
  (let (c (object (if listed K-LISTED K-FN) 2 16)) (do (store8 c 8 f) (raw-set t (name-of name) c) c)))
(def (part name) val (let (t (new-table)) (do (raw-set (loadv ROOTS R-GLOBALS) (name-of name) t) t)))
(def (library)
  (let (g (new-table))
    (do
      (store8 ROOTS R-GLOBALS g)
      (raw-set g (name-of "_G") g)
      (raw-set g (name-of "_VERSION") (str-text "Lua 5.4"))
      (lib g "print" lib-print 1) (lib g "type" lib-type 0) (lib g "tostring" lib-tostring 0) (lib g "tonumber" lib-tonumber 0)
      (store8 ROOTS R-NEXT (lib g "next" lib-next 0))
      (lib g "setmetatable" lib-setmetatable 0) (lib g "error" lib-error 0) (lib g "assert" lib-assert 1) (lib g "pcall" lib-pcall 1)
      (let (s (part "string") m (new-table))
        (do (lib s "lower" lib-lower 0) (lib s "sub" lib-sub 0) (lib s "format" lib-format 1) (raw-set m (name-of "__index") s) (store8 ROOTS R-STRINGS m)))
      (let (m (part "math"))
        (do (lib m "sqrt" lib-sqrt 0) (lib m "abs" lib-abs 0) (lib m "floor" lib-floor 0) (lib m "max" lib-max 1) (lib m "sin" lib-sin 0) (lib m "cos" lib-cos 0)))
      (let (o (part "os")) (do (lib o "clock" lib-clock 0) (lib o "exit" lib-exit 0)))
      (let (o (new-table)) (do (raw-set (part "io") (name-of "stdout") o) (lib o "write" lib-write 1)))
      (arg-made) (store8 ROOTS R-LOADED (new-table)) 0)))
(def (arg-made) (let (t (new-table)) (do (store8 ROOTS R-ARG t) (raw-set (loadv ROOTS R-GLOBALS) (name-of "arg") t))))

(room FIRST-LUA 8)
(room USER 8)              ; where the memory of the Lua program begins
(def (lua-start) (do (store8 PROGRAM 0 (functions)) (store8 FIRST-LUA 0 (made)) (store8 USER 0 (take 0)) (runtime-start) (library)))
;; A FINISHED PROGRAM: record 0 says at 56 where the state is that it starts from, and at 48 where that ends: a block with ROOTS, and then the
;; objects. They stay where they are. One of the roots is its main function.
(def STATE-OBJECTS 520)
(def (resumed)
  (do
    (store8 PROGRAM 0 (functions))
    (heap-start)
    (let (state (load8 (fn 0) 56)) (do (copy8 ROOTS (+ state 8) 64) (store8 HEAP 72 (+ state STATE-OBJECTS)) (store8 HEAP 80 (load8 (fn 0) 48)) 0))))
(closed (run-app (l val)) val (do (lua-call-list (loadv ROOTS R-MAIN) (list-at l 1)) (val TRUE)))
(closed (app sp) (do (resumed) (lua-main sp 0 run-app)))
;; The names that rules of the language look for often are at hand and have their homes.
(def (rule-named root home text) (let (k (name-of text)) (do (store4 k 12 home) (store8 ROOTS root k))))
;; What the parser needs too when it runs in qx.
(def (runtime-start)
  (do
    (heap-start) (tables-start)
    ;; It never moves, so that mix can know it.
    (store8 ROOTS R-NOTHING (| (<< T-MANY TAG) (int (room-for K-LIST 2 16 0))))
    (store8 ROOTS R-NAMES (new-layout 0 256 0)) (reserved-start)
    (store8 ROOTS R-OVERFLOW (list-2 (val FALSE) (str-text "stack overflow")))
    (rule-named R-INDEX INDEX-HOME "__index") (rule-named R-NEWINDEX 2 "__newindex") (rule-named R-EQ 3 "__eq") (rule-named R-LEN 4 "__len") (name-of "__metatable") 0))
(def (c-text p) val (str-of p (rec go (n 0) (if (load1 (+ p n) 0) (go (+ n 1)) n))))
;; The main function of a chunk, number f.
(def (main-closure f) val (let (c (lua-closure f 1)) (do (store8 c 16 (loadv ROOTS R-GLOBALS)) c)))
;; The stack has no room left. Any other bad address is a fault of ours. What may not stop halfway (`collect`, `compile-live`) asks for its room first.
(def STACK-SIZE (<< 1 26))
(room STACK-TOP 8)
(closed (overflowed signal info)
  (if (u< (- (load8 STACK-TOP 0) (load8 info 16)) (+ STACK-SIZE STACK-SIZE)) (throw (loadv ROOTS R-OVERFLOW)) (sys 231 139)))
;; Runs RUN with a list: the text argv[at], and the list of the arguments behind it. Gives the exit status.
(def (lua-main sp at run)
  (let (name (c-text (load8 (+ sp 8 (* 8 at)) 0)) n (- (load8 sp 0) at 1) l (list-room n) t (loadv ROOTS R-ARG))
    (do
      (store8 STACK-TOP 0 sp) (stack-guarded (code-of overflowed) STACK-SIZE)
      (rec go (i 0) (if (< i n) (do (let (a (c-text (load8 (+ sp 16 (* 8 (+ at i))) 0))) (do (list-add l a) (raw-set t (int-word (+ i 1)) a))) (go (+ i 1)))))
      (let (r (catch run (list-2 name l)))
        (if (= r TRUE) 0
          (do (write-text 2 (str-join (str-text "lua: ") (str-join (shown (unwound 0 (lua-pick r 1))) (str-text "\n")))) 1))))))
