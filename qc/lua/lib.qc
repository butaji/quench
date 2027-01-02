;; LUA'S LIBRARY: the basic functions, and `string.format`; the others are in text.qc, lists.qc, math.qc and system.qc. A function gets itself and its arguments; a listed one gets them as a list.
(use "lua/ops.qc")
(use "lua/load.qc")

(closed (write-text fd (s val)) (only-at-run) (written-to fd (bytes-written s 0)))
(def (written-to fd (s val)) (sys 1 fd (+ (int s) BYTES) (str-len s)))
(rare (wrong-argument i name (why val)) val
  (let (i (if JS i (- i (by-method?))) name (framed "'" (if JS (str-text name) (called-name name)) "'"))
    (complain (str-join (if i (str-join (framed "bad argument #" (int-text i) " to ") name) (framed "calling " name " on bad self")) (framed " (" why ")")))))
(rare (bad-argument i name (v val) wanted) val
  (wrong-argument i name (str-join (str-text wanted) (str-join (str-text " expected, got ") (if (if JS (!= v 0) (or (!= v 0) (was-given? i))) (kind-name v) (str-text "no value"))))))
(ahead (number-needed i name (v val)) val (let (n (as-number v)) (if (= n 0) (bad-argument i name v "number") n)))
(def (need-number i name (v val)) num (to-num (number-needed i name v)))
(ahead (need-int i name (v val)) (if (int? v) (int-of v) (int-needed i name v)))
(rare (int-needed i name (v val)) (let (w (whole-of (number-needed i name v))) (int-of (if (= w 0) (wrong-argument i name (str-text "number has no integer representation")) w))))
(def (need-text i name (v val)) val (if (str? v) (flat v) (text-needed i name v)))
(rare (text-needed i name (v val)) val (let (s (text-of v)) (if (= s 0) (bad-argument i name v "string") s)))

(def HEX "0123456789abcdef0123456789ABCDEF")
(closed (hex-text n from least) val
  (let (b (fresh 24))
    (rec go (n n k 0) (if (or n (< k least)) (do (store1 (+ b (- 23 k)) 0 (load1 (+ HEX 8 from (& n 15)) 0)) (go (>> n 4) (+ k 1))) (str-of (+ b (- 24 k)) k)))))
(closed (shown (v val)) val
  (if (= v 0) (str-text "nil") (= v TRUE) (str-text "true") (= v FALSE) (str-text "false")
    (or (str? v) (number? v)) (text-of v)
    (let (m (meta-method v "__tostring"))
      (if (!= m 0) (let (r (lua-first (lua-call-1 m v)) r (if (str? r) r (text-of r))) (if (!= r 0) r (fails "'__tostring' must return a string")))
        (str-join (str-join (kind-name v) (str-text ": ")) (place-text v))))))

;; What a program says that ends with the error M. As `lua` does it, the handler stands between the error and what it asks: one level of the library.
(closed (last-words (m val)) val
  (if JS (js-last-words m) (or (str? m) (number? m)) (shown m)
    (let (h (meta-method m "__tostring") s (if (= h 0) h (do (if (telling?) (told-word! T-LEFT (int-word BY-HANDLER))) (lua-first (lua-call-1 h m)))))
      (if (str? s) s (str-join (str-text "(error object is a ") (str-join (type-name m) (str-text " value)")))))))
(apart (lib-last-words (f val) (m val)) val (last-words m))

;; Only the builder sees spare bytes. A string exposed to Lua must end in zero padding.
(closed (text-buffer) val (let (s (str-room 32)) (store4 s 8 0) s))
(def (buffer-for (out val) used end) val
  (if (<= (+ BYTES end) (size-of out)) out
    (let (r (str-room (max end (* 2 used)))) (copy (+ (int r) BYTES) (+ (int out) BYTES) used) r)))
(closed (append-text (out val) (s val) from n) val
  (if (and JS (either-wide? out s)) (append-wide out s from n) (let (used (str-len out) end (+ used n) r (buffer-for out used end)) (bytes-in r used s from n) (store4 r 8 end) r)))
(closed (append-byte (out val) c) val
  (if (and JS (or (wide? out) (> c 127))) (append-wide out (unit-text c) 0 1) (let (used (str-len out) r (buffer-for out used (+ used 1))) (store1 (+ (int r) used) BYTES c) (store4 r 8 (+ used 1)) r)))
;; A builder whose text has become wide. N counts units.
(closed (append-wide (out val) (s val) from n) val
  (let (used (units out) end (+ used n) r (if (and (wide? out) (<= (+ BYTES (<< end 1) 1) (size-of out))) out (wide-room (max 16 (* 2 end)))))
    (if (!= r out) (units-in r 0 out 0 used)) (units-in r used s from n) (wide-ends r end) r))
;; N bytes of UTF-8 in S, from FROM on.
(def (append-read (out val) (s val) from n) val (if (and JS (no-ascii? (+ (int s) BYTES from) n)) (append-all out (utf8-part s from n)) (append-text out s from n)))
;; What the builder holds as a text of its own.
(def (text-done (out val)) val (units-part out 0 (units out)))
(closed (append-all (out val) (s val)) val (append-text out s 0 (units s)))
;; What every run asks for by its number stands with the library, whose records it reads too.
;; The stack has no room left. Any other bad address is a fault of ours. What may not stop halfway (`collect`, `compile-live`) asks for its room first.
(def STACK-SIZE (<< 1 26))
(room STACK-TOP 8)
(closed (overflowed signal info)
  (let (addr (load8 info 16)
        base (if (or (= (load8 THREAD 0) 0) (= (load8 THREAD 0) MAIN-THREAD)) (load8 STACK-TOP 0) (load8 THREAD 0)))
    (if (or (u< (- (+ base STACK-SIZE) addr) (* 3 STACK-SIZE))
            (u< (- (+ (load8 HEAP 32) VALUES-BYTES STACK-SIZE) addr) (+ VALUES-BYTES (* 2 STACK-SIZE))))
      (throw (loadv ROOTS R-OVERFLOW)) (sys 231 139))))
(closed (run-app (l val)) val (do (lua-call-list (loadv ROOTS R-MAIN) l) (val TRUE)))
(closed (lib-print (f val) (l val)) val (print-to 1 l))
(closed (print-to where (l val)) val
  (let (n (list-count l) line (rec go (i 0 s (text-buffer))
        (if (= i n) (append-byte s 10) (go (+ i 1) (append-all (if i (append-byte s (if JS 32 9)) s) (if JS (js-text (list-at l i) 1) (shown (list-at l i))))))))
    (do (write-text where line) (if JS (val 0) (lua-nothing)))))
(apart (lib-warn (f val) (l val)) val
  (let (s (rec go (i 0 s (text-buffer)) (if (= i (list-count l)) (text-done s) (go (+ i 1) (append-all s (need-text (+ i 1) "warn" (list-at l i)))))))
    (do (if (= (list-count l) 0) (need-text 1 "warn" (val 0)))
      (only-at-run)
      (if (or (!= (list-count l) 1) (!= (byte-or-0 s 0) '@')) (do (warned s) 0) (says? s "@on") (store8 WARNS 0 1) (says? s "@off") (store8 WARNS 0 0))      ; one text with @ is an order
      (lua-nothing))))
(room WARNS 8)
(def (warned (s val)) (if (load8 WARNS 0) (do (write-text 2 (str-join (str-text "Lua warning: ") (str-join s (letter 10)))) 0)))
;; The first of the values in l, which has to be given, even if it is nil. So what asks for it gets a list, which knows how many there are.
(def (has-given (l val) i name) val (if (< i (list-count l)) (list-at l i) (wrong-argument (+ i 1) name (str-text "value expected"))))
(def (lib-type (f val) (l val)) val (type-name (has-given l 0 "type")))
(closed (lib-tostring (f val) (l val)) val (shown (has-given l 0 "tostring")))
(closed (lib-tonumber (f val) (l val)) val
  (let (v (has-given l 0 "tonumber") base (lua-pick l 1)) (if (= base 0) (as-number v) (number-to v (need-int 2 "tonumber" base)))))
(closed (number-to (v val) base) val
  (if (not (str? v)) (bad-argument 1 "tonumber" v "string") (> (- base 2) 34) (wrong-argument 2 "tonumber" (str-text "base out of range"))
    (let (n (str-len v)
          end (rec go (i n) (if (and (> i 0) (white (str-byte v (- i 1)))) (go (- i 1)) i))
          i (rec go (i 0) (if (and (< i end) (white (str-byte v i))) (go (+ i 1)) i))
          neg (= (byte-or-0 v i) '-') i (+ i (or neg (= (byte-or-0 v i) '+'))))
      (if (>= i end) (val 0)
        (rec go (i i x 0)
          (if (= i end) (int-val (if neg (- 0 x) x))
            (let (d (sign-value (str-byte v i))) (if (u< d base) (go (+ i 1) (+ (* x base) d)) (val 0)))))))))
(def (sign-value c) (if (digit? c) (- c '0') (u< (- (| c 32) 'a') 26) (- (| c 32) 87) -1))
(apart (lib-rawequal (f val) (l val)) val (let (a (has-given l 0 "rawequal") b (has-given l 1 "rawequal")) (lua-bool (raw-equal a b))))
;; A table, as far as the language is concerned.
(def (own-table? (v val)) (and (table? v) (or JS (!= (meta-of v) (loadv ROOTS R-FILES)))))
(apart (lib-rawlen (f val) (v val)) val (if (own-table? v) (int-word (border-of v)) (str? v) (int-word (str-len v)) (bad-argument 1 "rawlen" v "table or string")))
(def (need-table i name (v val)) val (if (own-table? v) v (bad-argument i name v "table")))
(closed (raw-get (t val) (k val)) val (let (k (key-of k)) (if (int? k) (if JS (integer-far t k) (integer-get t k)) (slot-get (field-slot t k)))))
(apart (lib-rawget (f val) (t val) (k val)) val (raw-get (need-table 1 "rawget" t) k))
(apart (lib-rawset (f val) (t val) (k val) (w val)) val
  (let (k (key-of k) v (at-hand w) t (need-table 1 "rawset" t)) (do (raw-put t k v (if (int? k) 0 (field-slot t k))) (if (and (not JS) (= k (loadv ROOTS R-NEWINDEX))) (newindex-comes t)) t)))
(apart (lib-getmetatable (f val) (v val)) val (let (m (meta v)) (if (= m 0) m (let (own (under m (name-like "__metatable"))) (if (= own 0) m own)))))
;; Of any value, and without asking the metatable whether that may be.
(apart (lib-own-metatable (f val) (v val)) val (meta v))
(apart (lib-set-any-metatable (f val) (v val) (m val)) val
  (if (not (or (= m 0) (table? m))) (bad-argument 2 "setmetatable" m "nil or table")
    (do (if (table? v) (meta-set v m) (str? v) (store8 ROOTS R-STRINGS m)
          (do (if (= (loadv ROOTS R-BASIC) 0) (store8 ROOTS R-BASIC (new-table))) (raw-set (loadv ROOTS R-BASIC) (int-word (basic-kind v)) m)))
        v)))
;; Open: which metatable an object gets is what the facts of a finished program begin with.
(def (lib-setmetatable (f val) (t val) (m val)) val
  (if (not (table? t)) (bad-argument 1 "setmetatable" t "table")
    (not (or (= m 0) (table? m))) (bad-argument 2 "setmetatable" m "nil or table")
    (!= (if (= (meta-of t) 0) (val 0) (meta-method t "__metatable")) 0) (fails "cannot change a protected metatable")   ; facts tell of what it gets here
    (do (meta-set t m) t)))

(apart (lib-error (f val) (v val) (n val)) val
  (let (level (if (= n 0) 1 (need-int 2 "error" n))) (fail (if (and (telling?) (str? v) (> level 0)) (let (at (where f level 0)) (if (= at 0) v (str-join at v))) v))))
(def (lib-assert (f val) (l val)) val
  (let (v (has-given l 0 "assert")) (if (lua-truth v) l (< (list-count l) 2) (fails "assertion failed!") (let (v (list-at l 1)) (if (str? v) (complain v) (fail v))))))
(use "lua/math.qc")

;; What is thrown is what pcall gives: false and the error.
(closed (tried (l val)) val (list-with (list-1 (val TRUE)) (list-args (lua-pick l 0) (lua-rest l 1))))
(closed (guarded (h val) (l val)) val
  (let (deep (load8 GUARDS 0) depth (open-depth) was (loadv ROOTS R-HANDLER) n (load8 HANDLING 0) still (load8 UNYIELDING 0) fr (if (telling?) (told-word T-FRAME) (val 0)) in-hook (and (telling?) (!= (told-word T-ASIDE) 0))
        r (do (if (>= deep MOST-GUARDS) (fails "C stack overflow")) (store8 GUARDS 0 (+ deep 1)) (guards (lua-pick l 0)) (handler-set h 0) (catch tried l))
        r (if (= (lua-pick r 0) FALSE) (let (err (do (store8 UNYIELDING 0 still) (if (and n (= r (loadv ROOTS R-OVERFLOW))) (str-text IN-HANDLER) (caught-error r)))) (if (telling?) (do (told-word! T-FRAME fr) (if (and (not in-hook) (!= (told-word T-ASIDE) 0)) (hook-over)))) (list-2 (val FALSE) (unwound depth err))) r))
    (do (store8 GUARDS 0 deep) (handler-set was n) r)))
(closed (lib-pcall (f val) (l val)) val (do (has-given l 0 "pcall") (guarded (val 0) l)))
(apart (lib-xpcall (f val) (l val)) val
  (let (h (lua-pick l 1)) (if (lua-function? h) (guarded h (list-with (list-1 (lua-pick l 0)) (lua-rest l 2))) (bad-argument 2 "xpcall" h "function"))))
(def (as-list (x val)) val (part-to (list-room (count-in x)) x 0))

;; MODULES. `require` asks each function in package.searchers for a loader: it gives one and what goes with it, or a text that says where it looked.
;; They have the table `package` behind their number.
(def (package-field (f val) name) val (field-get (loadv f 16) (name-of name)))
(def (each-instead (s val) (what val) (with val)) val       ; s with text WITH for each WHAT
  (rec go (i 0 out (text-buffer))
    (let (e (text-in s what i))
      (if (< e 0) (text-done (append-text out s i (- (str-len s) i)))
        (go (+ e (str-len what)) (append-all (append-text out s i (- e i)) with))))))
(def (readable? (name val)) (let (n (sys 2 (+ (int (path-of name)) BYTES) 0 0)) (if (< n 0) 0 (do (sys 3 n) 1))))
;; The first file that is there of those that PATH names, one behind each `;`, with NAME for each `?`. Else nil and all of them.
(closed (path-searched (name val) (path val) (sep val) (border val)) val
  (let (name (if (str-len sep) (each-instead name sep border) name) path (each-instead path (letter '?') name) n (str-len path))
    (rec go (i 0)
      (let (e (rec far (e i) (if (and (< e n) (!= (str-byte path e) ';')) (far (+ e 1)) e)) file (str-part path i (- e i)))
        (if (readable? file) (list-1 file) (< e n) (go (+ e 1))
          (list-2 (val 0) (str-join (str-text "no file '") (str-join (each-instead path (letter ';') (str-text "'\n\tno file '")) (letter 39)))))))))
(apart (lib-searchpath (f val) (a val) (b val) (c val) (d val)) val
  (let (name (need-text 1 "searchpath" a) path (need-text 2 "searchpath" b) sep (if (= c 0) (letter '.') (need-text 3 "searchpath" c)) border (if (= d 0) (letter '/') (need-text 4 "searchpath" d)))
    (do (only-at-run) (path-searched name path sep border))))
(def (file-of-module (f val) (name val) field) val
  (let (path (package-field f field)) (if (str? path) (path-searched name path (letter '.') (letter '/')) (says "'package." (str-text field) "' must be a string"))))
(apart (lib-from-preload (f val) (a val)) val
  (let (name (need-text 1 "require" a) all (package-field f "preload") v (if (table? all) (field-get all name) (val 0)))
    (if (= v 0) (str-join (str-text "no field package.preload['") (str-join name (str-text "']"))) (list-2 v (str-text ":preload:")))))
(rare (not-loaded (name val) (file val) (why val)) val
  (complain (str-join (str-join (str-text "error loading module '") (str-join name (str-text "' from file '"))) (str-join file (str-join (str-text "':\n\t") why)))))
(apart (lib-from-file (f val) (a val)) val
  (let (name (need-text 1 "require" a) found (file-of-module f name "path") file (lua-pick found 0))
    (if (= file 0) (lua-pick found 1)
      (let (r (catch file-main (list-2 file (val 0)))) (if (= (list-count r) 1) (list-2 (list-at r 0) file) (not-loaded name file (shown (list-at r 1))))))))
;; Libraries of machine code are looked for, but there is no way to load one.
(def NO-LIBRARIES "dynamic libraries not enabled; check your Lua installation")
(apart (lib-from-library (f val) (a val)) val
  (let (name (need-text 1 "require" a) found (file-of-module f name "cpath") file (lua-pick found 0)) (if (= file 0) (lua-pick found 1) (not-loaded name file (str-text NO-LIBRARIES)))))
;; A module inside another may also be in the library of the outermost one.
(apart (lib-from-outer (f val) (a val)) val
  (let (name (need-text 1 "require" a) dot (text-in name (letter '.') 0))
    (if (< dot 0) (lua-nothing)
      (let (found (file-of-module f (str-part name 0 dot) "cpath") file (lua-pick found 0)) (if (= file 0) (lua-pick found 1) (not-loaded name file (str-text NO-LIBRARIES)))))))
(apart (lib-loadlib (f val)) val (list-3 (val 0) (str-text NO-LIBRARIES) (str-text "absent")))
(apart (lib-require (f val) (a val)) val
  (let (name (need-text 1 "require" a) loaded (loadv ROOTS R-LOADED) known (raw-get loaded name))
    (if (lua-truth known) known
      (let (searchers (do (only-at-run) (package-field f "searchers")))
        (if (not (table? searchers)) (fails "'package.searchers' must be a table")
          (rec go (i 1 said (text-buffer))
            (let (s (raw-get searchers (int-word i)))
              (if (= s 0) (complain (str-join (str-text "module '") (str-join name (str-join (str-text "' not found:") (text-done said)))))
                (let (r (lua-call-1 s name) first (lua-first r) with (lua-pick r 1))
                  (if (lua-function? first)
                      (let (v (lua-one-2 first name with)) (do (if (!= v 0) (raw-set loaded name v)) (if (= (raw-get loaded name) 0) (raw-set loaded name (val TRUE))) (list-2 (raw-get loaded name) with)))
                    (go (+ i 1) (if (str? first) (append-all (append-all said (str-text "\n\t")) first) said))))))))))))

(apart (lib-select (f val) (l val)) val
  (let (n (- (list-count l) 1) a (lua-pick l 0))
    (if (and (str? a) (= (str-len a) 1) (= (str-byte a 0) '#')) (int-word n)
      (let (i (need-int 1 "select" a) i (if (< i 0) (+ n i 1) i))
        (if (<= i 0) (wrong-argument 1 "select" (str-text "index out of range")) (lua-rest l (min i (+ n 1))))))))
;; Behind their number these hold the function that they give to a loop.
(def (lib-ipairs (f val) (l val)) val (let (v (has-given l 0 "ipairs")) (list-3 (loadv f 16) v (int-word 0))))
(def (lib-next-element (f val) (t val) (i val)) val
  (let (i (int-val (+ (need-int 2 "for iterator" i) 1)) v (lua-index t i)) (if (= v 0) v (list-2 i v))))
(def (lib-pairs (f val) (l val)) val
  (let (v (has-given l 0 "pairs") m (meta-method v "__pairs"))
    (if (= m 0) (list-3 (loadv f 16) v (val 0))
      (let (r (lua-call-1 m v)) (list-3 (lua-pick r 0) (lua-pick r 1) (lua-pick r 2))))))
(def (says? (s val) t) (str-same s (str-text t)))
(def (heap-used) (+ (- (load8 HEAP 0) (load8 HEAP 96)) (- (load8 HEAP 64) (load8 HEAP 56))))
;; Mode, pause and step are kept for who asks: this collector goes by what it finds (`heap-budget`) and does all at once. What lua.c starts with is the usual.
;; Stopped, it leaves so much room that nobody asks for it again.
(room STOPPED 8)
(def (collected-now) (do (collect (if (load8 STOPPED 0) (<< 1 33) 0)) (finalized)))
(room COLLECTOR-SET 24)
;; It can't stop halfway. So a step of N KB, or the usual one, is put aside until the steps reach what the heap holds: then all is done at once.
(room STEPPED 8)
(def (gc-stepped n)
  (let (sum (+ (load8 STEPPED 0) (<< (if (> n 0) (min n (<< 1 40)) 8) 10)) all (or (>= sum (heap-used)) (= (load8 COLLECTOR-SET 0) 0)))
    (do (store8 STEPPED 0 (if all 0 sum)) (if all (collected-now) 0) all)))
(def (collector-set i n) val
  (let (usual (case i 8 200 16 100 1) was (^ (load8 COLLECTOR-SET i) usual))
    (do (store8 COLLECTOR-SET i (^ n usual)) (if i (int-word was) (str-text (if was "generational" "incremental"))))))
(apart (lib-collectgarbage (f val) (a val) (b val)) val
  (let (what (if (= a 0) (str-text "collect") (need-text 1 "collectgarbage" a)))
    (only-at-run)
    (if (load8 DUE 8) (val 0)      ; a finalizer is part of a collection and has nothing to say about it
      (says? what "collect") (do (collected-now) (int-word 0))
      (says? what "count") (num-val (f/ (float (heap-used)) 1024.0))
      (says? what "step") (lua-bool (gc-stepped (int-or 2 "collectgarbage" b 0)))
      (says? what "isrunning") (lua-bool (not (load8 STOPPED 0)))
      (says? what "incremental") (collector-set 0 0)
      (says? what "generational") (collector-set 0 1)
      (says? what "stop") (do (store8 STOPPED 0 1) (collected-now) (int-word 0))
      (says? what "restart") (do (store8 STOPPED 0 0) (store8 HEAP 8 (load8 HEAP 0)) (int-word 0))
      (says? what "setpause") (collector-set 8 (& (int-or 2 "collectgarbage" b 0) -4))
      (says? what "setstepmul") (collector-set 16 (& (int-or 2 "collectgarbage" b 0) -4))
      (wrong-argument 1 "collectgarbage" (str-join (str-text "invalid option '") (str-join what (str-text "'")))))))
(closed (lib-next (f val) (t val) (k val)) val (if (table? t) (next-pair t k) (bad-argument 1 "next" t "table")))

;; TEXTS
;; Zeros go behind what stands in front of the digits: a sign, a blank and 0x.
(def (front-of (s val)) (let (i (case (byte-or-0 s 0) ('-' '+' ' ') 1 0)) (+ i (if (and (= (byte-or-0 s i) '0') (= (| (byte-or-0 s (+ i 1)) 32) 'x')) 2 0))))
(closed (padded (s val) width left zero) val
  (let (n (str-len s) more (- width n))
    (if (<= more 0) s
      (= width 1) (letter (if zero '0' ' '))
      (let (r (str-room width) at (+ (int r) BYTES) front (if zero (front-of s) 0))
        (do
          (rec go (i 0) (if (< i width) (do (store1 (+ at i) 0 (if zero '0' ' ')) (go (+ i 1)))))
          (if left (copy at (+ (int s) BYTES) n)
            (do (copy at (+ (int s) BYTES) front) (copy (+ at more front) (+ (int s) BYTES front) (- n front))))
          r)))))
;; FORMATS. A conversion is `%`, flags, a width, a precision and a letter; the letter says which of them it may have. Gives -1 for a letter that is none.
(def LONGEST-FORMAT 21)
(def FLAG-LEFT 1) (def FLAG-PLUS 2) (def FLAG-ALT 4) (def FLAG-ZERO 8) (def FLAG-BLANK 16)
(def (format-flag c) (case c '-' FLAG-LEFT '+' FLAG-PLUS '#' FLAG-ALT '0' FLAG-ZERO ' ' FLAG-BLANK 0))
(def (flags-for c) (case c ('a' 'A' 'e' 'E' 'f' 'g' 'G') 31 ('d' 'i') (+ FLAG-LEFT FLAG-PLUS FLAG-ZERO FLAG-BLANK) 'u' (+ FLAG-LEFT FLAG-ZERO) ('o' 'x' 'X') (+ FLAG-LEFT FLAG-ALT FLAG-ZERO) ('c' 'p' 's') FLAG-LEFT 'q' 0 -1))
(def (two-at-most (s val) i) (+ i (if (digit? (byte-or-0 s i)) (+ 1 (digit? (byte-or-0 s (+ i 1)))) 0)))
(def (says-of text (s val) from to more) val (says text (str-part s from (- (min to (str-len s)) from)) more))
(apart (lib-format (f val) (l val)) val
  (let (s (need-text 1 "format" (lua-pick l 0)) n (str-len s))
    (rec go (i 0 from 0 arg 1 out (text-buffer))
      (if (>= i n) (text-done (append-text out s from (- n from)))
        (!= (str-byte s i) '%') (go (+ i 1) from arg out)
        (= (byte-or-0 s (+ i 1)) '%') (go (+ i 2) (+ i 2) arg (append-text out s from (- (+ i 1) from)))
        (let (out (append-text out s from (- i from))
              start i i (+ i 1) end (rec go (i i) (let (c (byte-or-0 s i)) (if (or (format-flag c) (digit? c) (= c '.')) (go (+ i 1)) i))) c (byte-or-0 s end) may (flags-for c)
              seen (rec go (i i seen 0) (let (f (& (format-flag (byte-or-0 s i)) may)) (if f (go (+ i 1) (| seen f)) (+ (<< i 5) seen)))) flags (>> seen 5)
              w (if (= (byte-or-0 s flags) '0') flags (two-at-most s flags)) point (and (= (byte-or-0 s w) '.') (case c ('c' 'p' 'q') 0 1))
              p (if point (two-at-most s (+ w 1)) w) v (lua-pick l arg))
          (if (>= arg (list-count l)) (wrong-argument (+ arg 1) "format" (str-text "no value"))
            (> (- end i) LONGEST-FORMAT) (fails "invalid format (too long)")
            (< may 0) (says-of "invalid conversion '" s start (+ end 1) "' to 'format'")
            (and (= c 'q') (!= end i)) (fails "specifier '%q' cannot have modifiers")
            (!= p end) (says-of "invalid conversion specification: '" s start (+ end 1) "'")
            (let (left (& seen FLAG-LEFT) exact (and point (case c ('a' 'A' 'e' 'E' 'f' 'g' 'G') 0 1))
                  t (formatted c v (+ arg 1) (if point (whole-in s (+ w 1) p) -1) (& seen FLAG-ALT) (!= end i))
                  t (if (= (byte-or-0 t 0) '-') t (& seen FLAG-PLUS) (str-join (letter '+') t) (& seen FLAG-BLANK) (str-join (letter ' ') t) t))
              (go (+ end 1) (+ end 1) (+ arg 1)
                (append-all out (padded t (whole-in s flags w) left (and (& seen FLAG-ZERO) (not left) (not exact) (digit? (byte-or-0 t (front-of t))))))))))))))
(def (byte-or-0 (s val) i) (if (< i (str-len s)) (str-byte s i) 0))
(def (whole-in (s val) from to) (rec go (i from n 0) (if (< i to) (go (+ i 1) (+ (* n 10) (- (str-byte s i) '0'))) n)))
(def (unsigned-text n) val (if (>= n 0) (int-text n) (let (q (unsigned-over n 10)) (str-join (int-text q) (int-text (- n (* q 10)))))))
;; ALT: the flag #. CHANGED: something stands between the % and the letter.
(closed (formatted c (v val) arg p alt changed) val
  (case c
    's' (let (s (shown v))
          (if (not changed) s
            (rec has (i 0) (and (< i (str-len s)) (or (= (str-byte s i) 0) (has (+ i 1))))) (wrong-argument arg "format" (str-text "string contains zeros"))
            (and (>= p 0) (< p (str-len s))) (str-part s 0 p) s))
    ('d' 'i' 'u' 'x' 'X' 'o')
      (let (n (need-int arg "format" v) hex (= (| c 32) 'x') minus (and (< n 0) (case c ('d' 'i') 1 0))
            t (if hex (hex-text n (if (= c 'x') 0 16) 1) (!= c 'o') (unsigned-text (if minus (- 0 n) n)) (and alt n) (str-join (letter '0') (octal-text n)) (octal-text n)))
        ;; A precision is the least number of digits. Nought has none if none are asked for.
        (str-join (str-text (if minus "-" (not (and hex alt n)) "" (= c 'x') "0x" "0X")) (if (or (!= p 0) n (and alt (= c 'o'))) (padded t p 0 1) (str-text ""))))
    'c' (letter (& (need-int arg "format" v) 255))
    ('a' 'A' 'e' 'E' 'f' 'g' 'G')
      (let (x (need-number arg "format" v) b (fresh 2048) q (if (< p 0) 6 p))
        (in-case c b (case c ('a' 'A') (hex-float x p alt b) ('e' 'E') (power-form x q alt b) ('g' 'G') (short-text x q alt b)
                       (- (pointed (+ b (fixed-text x q b)) (and alt (= p 0) (not (odd-num x)))) b))))
    'q' (in-quotes arg v)
    (if (or (= v 0) (number? v) (!= (tag-of v) 0)) (str-text "(null)") (place-text v))))
;; Where an object is, as far as a program can see: it moves, so this is made of its number. Short texts that are the same are one object for Lua.
(closed (place-text (v val)) val
  (str-join (str-text "0x") (hex-text (if (and (str? v) (<= (str-len v) SHORT-TEXT)) (+ (<< (str-len v) 40) (str-hash v)) (+ 0x55550000 (* 32 (identity-of v)))) 0 14)))
(def SHORT-TEXT 40)

(closed (in-case c b n) val
  (do (if (< c 'a') (rec go (i 0) (if (< i n) (do (let (k (load1 (+ b i) 0)) (if (u< (- k 'a') 26) (store1 (+ b i) 0 (- k 32)))) (go (+ i 1)))))) (str-of b n)))
(closed (octal-text n) val (let (b (fresh 24)) (rec go (n n p (+ b 24)) (let (p (- p 1)) (do (store1 p 0 (+ '0' (& n 7))) (if (>> n 3) (go (>> n 3) p) (str-of p (- (+ b 24) p))))))))
;; like C's %.{p}e and %a
(closed (power-form (x num) p alt out)
  (if (odd-num x) (odd-text x out)
    (let (end (+ (fresh 2000) 2000) n (+ p 1) g (digits-of x n end)) (- (power-text g (pointed (digits-text (- end n) n 0 (- 0 p) (sign-text x out)) (and alt (= p 0)))) out))))
;; M: the digit in front of the point and 13 behind it. Only P are wanted: what is half a unit goes to the even one.
(closed (hex-float (x num) p alt out)
  (if (odd-num x) (odd-text x out)
    (let (w (& (int x) HIGHEST) e (>> w 52) m (+ (& w (- (<< 1 52) 1)) (<< (!= e 0) 52)) drop (if (u< p 13) (* 4 (- 13 p)) 0) unit (<< 1 drop)
          rest (& m (- unit 1)) m (+ (- m rest) (if (and drop (or (> (* 2 rest) unit) (and (= (* 2 rest) unit) (& (>> m drop) 1)))) unit 0))
          o (sign-text x out) low (- (<< 1 52) 1) behind (& m low)
          o (do (store1 o 0 '0') (store1 o 1 'x') (store1 o 2 (+ '0' (>> m 52))) (pointed (+ o 3) (or behind alt (> p 0))))
          o (rec go (o o m behind k 0) (if (or m (< k p)) (do (store1 o 0 (load1 (+ HEX 8 (>> m 48)) 0)) (go (+ o 1) (& (<< m 4) low) (+ k 1))) o))
          e (if (= w 0) 0 (= e 0) -1022 (- e 1023)) t (int-text e))
      (do (store1 o 0 'p') (store1 o 1 '+') (let (o (+ o 1 (>= e 0))) (do (copy o (+ (int t) BYTES) (str-len t)) (- (+ o (str-len t)) out)))))))
(closed (in-quotes arg (v val)) val
  (if (float? v) (let (x (num-of v))
      (if (not (f= x x)) (str-text "(0/0)") (odd-num x) (str-text (if (f< x 0.0) "-1e9999" "1e9999")) (let (b (fresh 64)) (str-of b (hex-float x -1 0 b)))))
    (whole? v) (if (= (int-of v) LOWEST) (str-text "0x8000000000000000") (int-text (int-of v)))
    (not (str? v)) (if (or (= v 0) (= (tag-of v) T-BOOL)) (shown v) (wrong-argument arg "format" (str-text "value has no literal form")))
    (rec go (i 0 out (append-byte (text-buffer) 34))
      (if (= i (str-len v)) (text-done (append-byte out 34))
        (let (c (str-byte v i))
          (go (+ i 1)
            (if (or (= c 34) (= c 92) (= c 10)) (append-text (append-byte out 92) v i 1)
              (or (< c 32) (= c 127)) (append-all (append-byte out 92) (padded (int-text c) (if (digit? (byte-or-0 v (+ i 1))) 3 1) 0 1))
              (append-text out v i 1))))))))

(apart (lib-clock (f val)) val
  (let (t (fresh 16)) (do (only-at-run) (sys 228 2 t) (num-val (f+ (float (load8 t 0)) (f/ (float (load8 t 8)) 1000000000.0))))))
(def (program-over) (do (all-finalized) (waiting-written)))
(apart (lib-exit (f val) (c val) (closes val)) val (let (n (if (= c 0) 0 (= c TRUE) 0 (= c FALSE) 1 (need-int 1 "exit" c))) (do (only-at-run) (if (lua-truth closes) (do (unwound 0 (val 0)) (all-finalized))) (waiting-written) (sys 231 n) c)))

(def (listing f) (do (note (fn f) LISTED) f))
;; A LIBRARY IS DATA: for each table, a name or the number of its root, and then its rows: names, the function for them (each next name has the next
;; function), ALL if it gets its arguments as a list, and what it holds: the root, or a STEP, a function that it gives to a loop.
(def ALL 1) (def ROOT 2) (def ALL-ROOT 3) (def STEP 4) (def ALL-STEP 5)
(def (bind-lib (t val) name f how x) val
  (let (holds (if (& how STEP) (make-closure x 0 0) (loadv ROOTS x))
        c (make-closure (if (& how ALL) (listing f) f) (& how ALL) (+ JS (!= (& how (| ROOT STEP)) 0))))
    (if JS (do (store8 c 16 0)
      (let (arity (>> how 3)) (store8 c 8 (| (| f (if (= t (loadv ROOTS R-GLOBALS)) 0 JS-NONCONSTRUCTOR)) (<< (if arity arity 2) JS-ARITY))))))
    (if (& how (| ROOT STEP)) (store8 c (+ 16 (* 8 JS)) holds))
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
  (R-GLOBALS ("print" lib-print ALL) ("type" lib-type ALL) ("tostring" lib-tostring ALL) ("tonumber" lib-tonumber ALL) ("error" lib-error) ("assert" lib-assert ALL)
    ("pcall" lib-pcall ALL) ("xpcall" lib-xpcall ALL) ("select" lib-select ALL) ("pairs" lib-pairs ALL-ROOT R-NEXT) ("ipairs" lib-ipairs ALL-STEP lib-next-element)
    ("getmetatable" lib-getmetatable) ("setmetatable" lib-setmetatable) ("rawequal" lib-rawequal ALL) ("rawlen" lib-rawlen) ("rawget" lib-rawget)
    ("rawset" lib-rawset) ("collectgarbage" lib-collectgarbage) ("warn" lib-warn ALL))
  ("string" ("len" lib-len) ("sub" lib-sub) ("byte" lib-byte) ("char" lib-char ALL) ("upper" lib-upper) ("lower" lib-lower) ("rep" lib-rep)
    ("reverse" lib-reverse) ("format" lib-format ALL) ("find" lib-find) ("match" lib-match) ("gmatch" lib-gmatch STEP lib-next-match)
    ("gsub" lib-gsub) ("pack" lib-string-pack ALL) ("packsize" lib-packsize) ("unpack" lib-string-unpack) ("dump" lib-dump))
  ("coroutine" ("create" lib-create) ("resume" lib-resume ALL) ("yield" lib-yield ALL) ("wrap" lib-wrap)
    ("status" lib-costatus) ("running" lib-running) ("isyieldable" lib-isyieldable) ("close" lib-close))
  ("table" ("insert" lib-insert ALL) ("remove" lib-remove) ("concat" lib-concat) ("unpack" lib-unpack) ("pack" lib-pack ALL) ("sort" lib-sort) ("move" lib-move))
  ("math" ("sqrt" lib-sqrt) ("abs" lib-abs) ("floor" lib-floor) ("ceil" lib-ceil) ("max" lib-max ALL) ("min" lib-min ALL) ("sin" lib-sin) ("cos" lib-cos)
    ("tan" lib-tan) ("asin" lib-asin) ("acos" lib-acos) ("atan" lib-atan) ("exp" lib-exp) ("log" lib-log) ("deg" lib-deg) ("rad" lib-rad)
    ("fmod" lib-fmod) ("modf" lib-modf) ("tointeger" lib-tointeger ALL) ("type" lib-math-type ALL) ("ult" lib-ult) ("random" lib-random) ("randomseed" lib-randomseed))
  ("os" ("clock" lib-clock) ("time" lib-time) ("date" lib-date) ("exit" lib-exit) ("getenv" lib-getenv) ("remove" lib-os-remove) ("rename" lib-os-rename)
    ("tmpname" lib-tmpname) ("difftime" lib-difftime) ("setlocale" lib-setlocale) ("execute" lib-execute))
  (R-FILES ("__tostring" lib-file-text) ("__close" lib-file-shut))
  ("io" ("read" lib-io-read ALL) ("write" lib-io-write ALL) ("lines" lib-io-lines ALL-STEP lib-next-line) ("open" lib-open) ("close" lib-io-close) ("input" lib-io-input)
    ("output" lib-io-output) ("type" lib-io-type) ("flush" lib-file-flush) ("tmpfile" lib-tmpfile) ("popen" lib-popen))
  ("utf8" ("char" lib-utf8-char ALL) ("len" lib-utf8-len) ("codepoint" lib-codepoint) ("offset" lib-utf8-offset) ("codes" lib-codes))
  ("package" ("searchpath" lib-searchpath) ("loadlib" lib-loadlib))
  ("debug" ("traceback" lib-traceback ALL) ("debug" lib-debug) ("getinfo" lib-getinfo ALL) ("sethook" lib-sethook ALL) ("gethook" lib-gethook ALL) ("getmetatable" lib-own-metatable) ("setmetatable" lib-set-any-metatable)
    ("getlocal" lib-getlocal ALL) ("setlocal" lib-setlocal ALL) ("getupvalue" lib-getupvalue) ("setupvalue" lib-setupvalue ALL)
    ("getlocal" lib-getlocal ALL) ("setlocal" lib-setlocal ALL) ("getupvalue" lib-getupvalue) ("setupvalue" lib-setupvalue ALL)
    ("getregistry" lib-getregistry) ("getuservalue" lib-getuservalue) ("setuservalue" lib-setuservalue)
    ("upvalueid" lib-upvalueid) ("upvaluejoin" lib-upvaluejoin)))
(data (FILE-METHODS) ("read" lib-file-read ALL) ("write" lib-file-write ALL) ("lines" lib-file-lines ALL-STEP lib-next-line) ("close" lib-file-close) ("seek" lib-file-seek)
  ("flush" lib-file-flush) ("setvbuf" lib-setvbuf))
(data (LOADERS) ("load" lib-load ALL) ("loadfile" lib-loadfile ALL) ("dofile" lib-dofile))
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
      (raw-set m (name-of "pi") (num-val (num PI-BITS))) (raw-set m (name-of "huge") (num-val (num 0x7ff0000000000000)))
      (raw-set m (name-of "maxinteger") (boxed-int HIGHEST)) (raw-set m (name-of "mininteger") (boxed-int LOWEST)))
    (bind-list w (FILE-METHODS))
    (raw-set m (loadv ROOTS R-INDEX) w) (raw-set m (name-of "__name") (str-text "FILE*"))
    (let (i (global "io")) (raw-set i (name-of "stdin") (standard-made 0)) (raw-set i (name-of "stdout") (standard-made 1)) (raw-set i (name-of "stderr") (file-of 2)))
    (let (u (global "utf8") c (make-closure lib-codes 0 2))
      (store8 c 16 (make-closure lib-next-code 0 0)) (store8 c 24 (make-closure lib-next-code-lax 0 0)) (raw-set u (name-of "codes") c)
      (raw-set u (name-of "charpattern") (let (s (str-room 14)) (do (store8 s BYTES 0x5dfd2dc27f2d005b) (store8 s (+ BYTES 8) 0x2a5dbf2d805b) s))))
    (let (p (global "package") s (new-table))
      (raw-set p (name-of "loaded") loaded) (raw-set p (name-of "path") (str-text "/usr/local/share/lua/5.4/?.lua;/usr/local/share/lua/5.4/?/init.lua;/usr/local/lib/lua/5.4/?.lua;/usr/local/lib/lua/5.4/?/init.lua;./?.lua;./?/init.lua"))
      (raw-set p (name-of "cpath") (str-text "/usr/local/lib/lua/5.4/?.so;/usr/local/lib/lua/5.4/loadall.so;./?.so")) (raw-set p (name-of "preload") (new-table)) (raw-set p (name-of "config") (str-text "/\n;\n?\n!\n-\n"))
      (raw-set s (int-word 1) (closure-with lib-from-preload p)) (raw-set s (int-word 2) (closure-with lib-from-file p)) (raw-set s (int-word 3) (closure-with lib-from-library p)) (raw-set s (int-word 4) (closure-with lib-from-outer p))
      (raw-set p (name-of "searchers") s)
      (arg-made)
      (bind-list g (LOADERS)) (lib-with g "require" lib-require p) 0)))
(def (closure-with f (x val)) val (let (c (make-closure f 0 1)) (do (store8 c 16 x) c)))
(def (lib-with (t val) name f (x val)) (raw-set t (name-of name) (closure-with f x)))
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
                (store8 state 0 (| (header K-BYTES PLAIN (- (take 0) state)) (<< OPAQUE-CLASS 48)))
                (moving-objects objects end)
                (survivors start (vals)))
            (do (fixed-objects objects end) start)))
      (spaces! at SPACE-SIZE start start FIRST-BUDGET 0) (store8 HEAP 0 free) 0)))
;; A finished program reads only the pages that it needs.
(closed (app sp) (let (from (& (load8 (fn 0) 56) (- 0 PAGE)) end (load8 (fn 0) 8)) (do (resumed 0) (if (> (- end from) AROUND) (pages-alone (pointer from) end)) (lua-main sp 0 run-app))))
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
    (store8 ROOTS R-OVERFLOW (list-2 (val FALSE) (str-text "stack overflow"))) (store8 ROOTS R-NO-MEMORY (list-2 (val FALSE) (str-text "not enough memory")))
    (rule-named R-INDEX INDEX-HOME "__index") (rule-named R-NEWINDEX 2 "__newindex") (rule-named R-EQ (if JS 0 3) (if JS "prototype" "__eq")) (rule-named R-LEN (if JS 1 4) (if JS "length" "__len")) (name-of "__metatable")
    (store8 ROOTS R-TYPE-NIL (name-of (if JS "undefined" "nil")))
    (store8 ROOTS R-TYPE-BOOL (name-of "boolean"))
    (store8 ROOTS R-TYPE-NUM (name-of "number"))
    (store8 ROOTS R-TYPE-STR (name-of "string"))
    (store8 ROOTS R-TYPE-TABLE (name-of (if JS "object" "table")))
    (store8 ROOTS R-TYPE-FN (name-of "function"))
    (store8 ROOTS R-TYPE-USER (name-of (if JS "symbol" "userdata")))
    (store8 ROOTS R-TYPE-THREAD (name-of (if JS "bigint" "thread")))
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
(rare (main-closure f) val (if (telling?) (told-closure) (load8 MAIN-CATCHES 0) (catching-closure f (load8 MAIN-CATCHES 0) (val 0)) (let (c (lua-closure f 1)) (do (store8 c (up-word 0) (loadv ROOTS R-GLOBALS)) c))))
;; The name is argument zero. Only the remaining arguments go to the chunk.
;; What a program leaves to run when it is over (js/later.qc).
(closed (left-run (f val)) val (do (lua-call-0 f) (val TRUE)))
(closed (lua-main sp at run)
  (let (name (c-text (load8 (+ sp 8 (* 8 at)) 0)) n (- (load8 sp 0) at 1) l (fixed-list n) t (loadv ROOTS R-ARG))
    (do
      (store8 STACK-TOP 0 sp) (stack-guarded (code-of overflowed) STACK-SIZE)
      (list-set t (new-list-at HEAP (+ n JS))) (count-set t (+ n JS))
      (if JS (do (at-set (list-of t) 1 name) (js-sized t (+ n 1)))
        (do (store4 (list-of t) 12 BEYOND) (store8 (field-slot t (int-word 0)) 0 name)))
      (rec go (i 0) (if (< i n) (let (a (c-text (load8 (+ sp 16 (* 8 (+ at i))) 0))) (list-put l i a) (at-set (list-of t) (+ i 1 JS) a) (go (+ i 1)))))
      (let (r (catch run l) r (if (and JS (= r TRUE) (!= (loadv ROOTS R-RUNNER) 0)) (catch left-run (loadv ROOTS R-RUNNER)) r))
        (if (= r TRUE) (do (if (not JS) (program-over)) 0)
          (do (write-text 2 (str-join (if JS (str-text "js: ") (str-join (c-text (load8 sp 8)) (str-text ": "))) (str-join (last-words (unwound 0 (caught-error r))) (str-text "\n")))) (if (not JS) (program-over)) 1))))))
