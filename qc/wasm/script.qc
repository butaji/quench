;; WHAT JAVASCRIPT'S `WebAssembly` NEEDS OF US (its text is in js/library.qc): modules, memories and the rest are numbers here, where they lie.
;; A word of WebAssembly and a value of JavaScript: a function is its number there and here a function of ours that holds it; `null` is 0 there, which here is `undefined`.
(use "js/typed.qc")
(use "wasm/heat.qc")
(use "wasm/objects.qc")
;; The collector sees: the prototypes of what we throw, the functions for the numbers, the values of the import that is read.
(def W-BAD 0) (def W-LINK 8) (def W-TRAP 16) (def W-MADE 24) (def W-FUNCTIONS 32) (def W-VALUES 40) (def W-WORDS 6)
(room WASM-ROOTS 8)
(def (wasm-root i) val (loadv (pointer (load8 WASM-ROOTS 0)) i))
;; Called before all else here, and never while qx or aot run the library ahead.
(apart (js-wasm-begins (f val) (self val) (bad val) (link val) (trap val) (made val)) val
  (only-at-run)
  (areas-begun)
  (let (p (cells (* 8 W-WORDS)))
    (store8 WASM-ROOTS 0 p) (root-list-new (root-range-of p W-WORDS)) (store8 MORE-ROOTS 0 roots-listed) (store8 HOST-DOES 0 js-from-wasm) (store8 TRAP-ERROR 0 trap-error)
    (store8 p W-BAD bad) (store8 p W-LINK link) (store8 p W-TRAP trap) (store8 p W-MADE made) (store8 p W-FUNCTIONS (new-table))
    (let (hot (if (load8 COUNTS 0) 1000 0)) (do (store8 CALLS-HOT 0 hot) (store8 LOOPS-HOT 0 hot)))   ; where calls are counted at all
    (stack-guarded (code-of wasm-or-overflowed) STACK-SIZE) (val 0)))
(closed (wasm-or-overflowed signal info) (if (near-memories? (load8 info SIGNAL-ADDRESS)) (outside) (overflowed signal info)))
(rare (wasm-fails (proto val) (text val)) val (thrown (js-error-object proto text)))
(rare (wasm-mistake text) val (wasm-fails (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text text)))
;; VALUES. What JavaScript gives is made a plain value first: that may run anything. Then the word of it is taken, which makes nothing.
(def (js-for-wasm (v val) t) val
  (case t (I32 F32 F64) (js-number v) I64 (js-to-big v) V128 (wasm-mistake "JavaScript has no such value") (if (and (= v JS-NULL) (not (has-default? t))) (wasm-mistake "null where none may be") v)))
(def (word-for-wasm (v val) t)
  (case t I32 (wrap (js-bits-in v)) I64 (big-low (if (= v 0) (js-to-big v) v)) F32 (f32 (int (as-float v)) 1) F64 (int (as-float v))
    (if (= v JS-NULL) 0 (not (under-function? t)) (int (if (= v 0) (js-end-mark) v))
      (function-of-wasm? v) (int-of (loadv v 24)) (int (wasm-mistake "not a function of WebAssembly")))))
(def (under-function? t) (let (h (ref-heap t)) (or (= h H-FUNC) (= h H-NOFUNC) (and (>= h 0) (= (type-kind (type-at h)) K-FUNC)))))
(def (from-wasm (w val) t) val
  (case t I32 (int-val (sx (int w) 32)) F32 (number-seen-there (num (f32 (int w) 0))) F64 (number-seen-there (num (int w))) I64 (big-of (int w)) V128 (wasm-mistake "JavaScript has no such value")
    (if (= w 0) JS-NULL (under-function? t) (wasm-function (int w)) (= w (js-end-mark)) (val 0) w)))
;; The one function that stands for number N, which it holds. Its `length` is how many values it takes.
(apart (wasm-function n) val
  (let (all (wasm-root W-FUNCTIONS) k (int-word n) f (raw-get all k))
    (if (!= f 0) f
      (let (t (type-at (fn-type n)) m (signature-function t) c (make-closure (if m m (listing js-into-wasm)) (not m) 2))
        (do (store8 c 8 (| (load8 c 8) (| JS-NONCONSTRUCTOR (<< (min (+ (type-takes t) 1) 63) JS-ARITY)))) (store8 c 16 0) (store8 c 24 k) (raw-set all k c) c)))))
(def (function-of-wasm? (v val)) (and (function-object? v) (let (k (loadv v 24)) (and (int? k) (= (raw-get (wasm-root W-FUNCTIONS) k) v)))))
;; For functions of type T one of JavaScript whose one call says in a constant what becomes of each value, so mix opens all of it where it is called. 0: it takes or gives
;; something else than numbers, or too much. The constant: how many it takes 3 bits, what it gives + 1, and what it takes, each as one of NUMBER-TYPES.
(def NUMBER-TYPES (+ I32 (<< I64 8) (<< F32 16) (<< F64 24)))
(def MOST-TYPED 4)
(def (kind-in-signature t) (rec go (i 0) (if (or (= i 4) (= (number-type i) t)) i (go (+ i 1)))))
(def (number-type i) (& (>> NUMBER-TYPES (<< i 3)) 255))
(def (signature-how t)
  (let (k (type-takes t) m (type-gives t) r (if (= m 1) (+ (kind-in-signature (type-value t k)) 1) (* 5 m)))
    (rec go (i 0 how (+ k (<< r 3)))
      (if (or (> k MOST-TYPED) (> r 4)) -1 (= i k) how
        (let (n (kind-in-signature (type-value t i))) (if (= n 4) -1 (go (+ i 1) (+ how (<< n (+ 6 (* 2 i)))))))))))
(closed (signature-function t)
  (let (all (wasm-root W-FUNCTIONS) how (signature-how t) key (int-word (- -1 how)) known (if (< how 0) (int-word 0) (raw-get all key)))
    (if (!= known 0) (int-of known)
      (let (n (function) f (fn n) k (type-takes t) x (+ k 2) count (+ 4 (arg-rows (+ k 3))) rows (+ (row-room (+ 24 (* ROW count))) 8) pool (+ rows (* ROW count)))
        (store8 (- rows 8) 0 0)
        (store8 pool 0 (int-word how))
        (row! rows O-CONST x 1 0) (row! (row-at rows 1) O-CONST (+ x 1) 0 0)
        (row! (row-at rows 2) O-CALL x (+ lua-one-2 (* 2 k)) (+ k 3))
        (rec go (i 0) (if (< i (* 3 (arg-rows (+ k 3)))) (do (signed-arg (+ rows (* 3 ROW)) i (case i 0 x 1 (+ x 1) 2 0 (if (< i (+ k 3)) (- i 1) NONE))) (go (+ i 1)))))
        (row! (row-at rows (- count 1)) O-RET 0 x 0)
        (store8 f 0 rows) (store8 f 8 pool) (store4 f 32 count) (store2 f 36 (+ k 4)) (store2 f FN-ARITY (+ k 2)) (store4 f 40 VALUE) (store4 f 44 0) (store8 f 24 (code-of lua-enter))
        (store8 pool 8 (lasting (make-closure js-signed 0 0)))
        (raw-set all key (int-word n))
        n))))
(def (signed-arg rows i r) (let (p (row-at rows (/ i 3)) k (% i 3)) (do (if (= k 0) (row! p O-ARGS NONE NONE NONE)) (store2 p (+ 2 (* 2 k)) r))))
;; SELF is the exported function: it holds who is called.
(def (js-signed (f val) (how val) (self val) (a val) (b val) (c val) (d val)) val
  (let (h (int-of how) k (& h 7) n (int-of (loadv self 24))
        a (if (> k 0) (js-for-wasm a (signed-type h 0)) a) b (if (> k 1) (js-for-wasm b (signed-type h 1)) b) c (if (> k 2) (js-for-wasm c (signed-type h 2)) c) d (if (> k 3) (js-for-wasm d (signed-type h 3)) d)
        w (wasm-goes n k (signed-word a h 0) (signed-word b h 1) (signed-word c h 2) (signed-word d h 3)) r (& (>> h 3) 7))
    (if (load8 WASM-THROWN 0) (wasm-threw) r (from-wasm (val w) (number-type (- r 1))) (val 0))))
(def (signed-type how i) (number-type (& (>> how (+ 6 (* 2 i))) 3)))
(def (signed-word (v val) how i) (if (< i (& how 7)) (word-of-given v (signed-type how i)) 0))
(def (wasm-goes n k a b c d)
  (if (and (block-on B-WALKS) (unmade? n)) (wasm-given n k a b c d)
    (case k 0 (call n) 1 (call n a) 2 (call n a b) 3 (call n a b c) (call n a b c d))))
(closed (wasm-given n k a b c d) (do (store8 WORDS-GIVEN 0 a) (store8 WORDS-GIVEN 8 b) (store8 WORDS-GIVEN 16 c) (store8 WORDS-GIVEN 24 d) (wasm-gives n WORDS-GIVEN k)))
;; Nothing given is 0 as a whole number, too.
(def (word-of-given (v val) t) (word-for-wasm (if (and (= v 0) (= t I32)) (int-word 0) v) t))
;; The N words that were passed, of the types of T from the K-th on, as values in a list from AT on. Making one can move what the others lead to.
(def (words-taken at n t k) val
  (let (l (do (store8 CROSSING 0 (int t)) (store8 CROSSING 8 k) (store8 CROSSING 16 n) (fixed-list (+ at n))))
    (rec go (i 0) (if (< i n) (do (list-put l (+ at i) (from-wasm (loadv (nth WORDS-PASSED i) 0) (type-value t (+ k i)))) (go (+ i 1)))))
    (store8 CROSSING 16 0) l))
;; INTO WEBASSEMBLY. L: `this` and what the function gets.
(room WORDS-GIVEN 8192) (room ALL-WELL 8)
;; Said last by what ran to its end; who asks takes it back, as another may run around it.
(def (all-well (v val)) val (do (store8 ALL-WELL 0 1) v))
(def (well-ended) (let (w (load8 ALL-WELL 0)) (do (store8 ALL-WELL 0 0) w)))
(apart (js-into-wasm (f val) (l val)) val
  (let (n (int-of (loadv f 24)) t (type-at (fn-type n)) k (type-takes t) m (type-gives t) given (- (list-count l) 1))
    (rec go (i 0) (if (and (< i k) (< i given)) (do (list-put l (+ i 1) (js-for-wasm (list-at l (+ i 1)) (type-value t i))) (go (+ i 1)))))
    (rec go (i 0) (if (< i k) (do (store8 (nth WORDS-GIVEN i) 0 (word-of-given (lua-pick l (+ i 1)) (type-value t i))) (go (+ i 1)))))
    (let (w (val (wasm-gives n WORDS-GIVEN k)) w (if (load8 WASM-THROWN 0) (wasm-threw) w))
      (if (= m 0) (val 0) (= m 1) (from-wasm w (type-value t k))
        (let (got (do (rec up (i (- m 1)) (if i (do (store8 (nth WORDS-PASSED i) 0 (word-passed (- i 1))) (up (- i 1))) (store8 WORDS-PASSED 0 (int w)))) (words-taken 0 m t k)) a (js-empty))
          (rec go (i 0) (if (< i m) (do (js-push-any a (list-at got i)) (go (+ i 1))) a)))))))
;; RUNS does that for X. What is thrown on the way comes by here, and the frames of who will never go on are given back.
(def (ran-in-wasm runs (x val)) val
  (let (top (load8 FRAMES-TOP 0) frames (load8 REF-FRAMES 0) v (do (store8 ALL-WELL 0 0) (catch runs x)))
    (if (and (well-ended) (not (load8 WASM-THROWN 0))) v (wasm-left top frames v))))
(rare (wasm-left top frames (v val)) val
  (frames-top! top) (ref-frames! frames) (store8 NEXT-WALKED 0 0)
  (if (load8 WASM-THROWN 0) (wasm-threw) (val (throw v))))
(rare (wasm-threw) val (let (e (loadv WASM-THROWN 0)) (do (store8 WASM-THROWN 0 0) (thrown (exception-out e)))))
(closed (trap-error (v val)) val (let (o (js-error-object (wasm-root W-TRAP) (str-text (pointer (int v))))) (do (raw-set o (exception-key) (val TRUE)) o)))
;; OUT OF IT: the record R says who is called, and what comes back goes on as the words of its type.
(closed (js-from-wasm r)
  (let (r (pointer r) t (type-at (load8 r 8)) k (type-takes t) m (type-gives t) l (words-taken 1 k t 0))
    (let (v (if (load8 EVER-THROWS 0) (host-tried (loadv r 0) l) (lua-first (lua-call-list (loadv r 0) l))))
      (if (or (= m 0) (load8 WASM-THROWN 0)) 0
        (= m 1) (word-for-wasm (js-for-wasm v (type-value t k)) (type-value t k))
        (let (got (fixed-list m))
          (rec go (i 0) (if (< i m) (do (list-put got i (js-for-wasm (js-at v i) (type-value t (+ k i)))) (go (+ i 1)))))
          (rec go (i 1) (if (< i m) (do (store8 (nth WORDS-PASSED (- i 1)) 0 (word-for-wasm (list-at got i) (type-value t (+ k i)))) (go (+ i 1)))))
          (word-for-wasm (list-at got 0) (type-value t k)))))))
;; EXCEPTIONS. One of WebAssembly is an object there that says its tag and has the values; for JavaScript a WebAssembly.Exception holds it. What JavaScript throws has the
;; first tag, and its value is what was thrown.
(def (exception-key) val (name-of "\sexception"))
(def (exception-tag (e val)) (load8 e 8))
(def (exception-type tag) (type-at (load8 (pointer tag) 0)))
(def (exception-new tag (l val)) val
  (let (t (exception-type tag) n (type-takes t))
    (rec go (i 0) (if (< i n) (do (list-put l i (js-for-wasm (list-at l i) (type-value t i))) (go (+ i 1)))))
    (let (e (struct-made t))
      (store8 e 8 tag)
      (rec go (i 0) (if (< i n) (let (k (type-value t i) at (+ (int e) (offset-of t i)) w (word-for-wasm (list-at l i) k)) (do (if (and (not (ref? k)) (= (size-log k) 2)) (store4 at 0 w) (ref? k) (store8 at 0 w) (do (store4 at 0 w) (store4 (+ at (if (halves? t (offset-of t i)) 8 4)) 0 (>> w 32)))) (go (+ i 1))))))
      e)))
(def (exception-value (e val) i) val
  (let (t (exception-type (exception-tag e)) k (type-value t i) at (+ (int e) (offset-of t i)))
    (from-wasm (if (ref? k) (loadv (pointer at) 0) (val (if (= (size-log k) 2) (load4 at 0) (+ (load4 at 0) (<< (load4 (+ at (if (halves? t (offset-of t i)) 8 4)) 0) 32))))) k)))
(closed (exception-out (e val)) val
  (if (= (exception-tag e) (load8 JS-TAG 0)) (exception-value e 0) (let (o (js-instance (wasm-root W-MADE) (val 0))) (do (raw-set o (exception-key) e) o))))
(closed (exception-in (v val)) val
  (let (e (if (table? v) (raw-get v (exception-key)) (val 0))) (if (!= e 0) e (let (l (fixed-list 1)) (do (list-put l 0 v) (exception-new (load8 JS-TAG 0) l))))))
(closed (host-runs (p val)) val (all-well (lua-first (lua-call-list (list-at p 0) (list-at p 1)))))
(closed (host-tried (f val) (l val)) val
  (let (v (do (store8 ALL-WELL 0 0) (catch host-runs (list-2 f l)))) (if (well-ended) v (or (= v (loadv ROOTS R-OVERFLOW)) (trapped? v)) (val (throw v))
    (let (e (exception-in (list-at v 1))) (if (= e (val TRUE)) (val (throw v)) (do (store8 WASM-THROWN 0 e) (val 0)))))))
;; WHAT 0 makes a tag of the bytes X of a type; 1 puts a new exception of tag X with the values V in O; 2: is the one in O of tag X; 3: its value V.
(apart (js-wasm-exception (f val) (self val) (what val) (x val) (o val) (v val)) val
  (case (int-of what)
    0 (let (l (view-of x) m (notes MODULE) n (load8 l V-SPAN) p (notes n))
        (bytes-moved p (view-place l 0 0) n)
        (store8 THIS-MODULE 0 m) (store8 AT-BYTE 0 p) (store8 END-BYTE 0 (+ p n)) (group-read)
        (let (tag (tag-new (type-number 0))) (do (if (not (load8 JS-TAG 0)) (store8 JS-TAG 0 tag)) (int-word tag))))
    4 (int-word (type-takes (exception-type (int-of x))))
    1 (let (n (type-takes (exception-type (int-of x))) l (fixed-list n))
        (rec go (i 0) (if (< i n) (do (list-put l i (js-at v i)) (go (+ i 1)))))
        (raw-set o (exception-key) (exception-new (int-of x) l)) o)
    (let (e (raw-get o (exception-key)) same (and (!= e 0) (= (exception-tag e) (int-of x))))
      (if (= (int-of what) 2) (lua-bool same) (and same (int? v) (u< (int-of v) (type-takes (exception-type (int-of x))))) (exception-value e (int-of v)) (val 0)))))
;; MODULES. What F does without a word, or the text of what is wrong.
(apart (wasm-reads (p val)) val (let (p (pointer (int p)) m (module-read (pointer (load8 p 0)) (load8 p 8))) (all-well (int-word m))))
(def (module-tried p n ask open) val
  (let (a (fresh 16)) (do (store8 a 0 p) (store8 a 8 n) (store8 ASK-IMPORT 0 ask) (store8 ASK-IMPORT 8 open) (store8 ALL-WELL 0 0) (let (r (catch wasm-reads (val (int a)))) (if (well-ended) r (str-text (pointer (int r))))))))
;; The bytes stay, for functions get their code from them later: what was made of them 0, they 8, how many 16, and if an instance took that 24.
;; A program that is kept has the modules that it names with the code of all their functions: each is for the first who comes with the same bytes.
(room MODULES-KEPT VEC)
(def (module-kept p n)
  (rec go (i 0)
    (if (= i (vec-size MODULES-KEPT)) 0
      (let (h (vec-get MODULES-KEPT i))
        (if (and h (= (load8 (pointer h) 16) n) (same-bytes? (pointer p) (load8 (pointer h) 8) n)) (do (store8 (nth (load8 MODULES-KEPT 16) i) 0 0) h) (go (+ i 1)))))))
(def (module-ahead h)
  (let (l (pointer (+ (load8 (pointer h) 0) M-FUNCS)))
    (rec go (i 0) (if (< i (vec-size l)) (let (n (vec-get l i)) (do (if (and (fn-rows (fn n)) (load8 (- (fn-rows (fn n)) STEPS-HEAD) 0) (unmade? n)) (function-compiled n)) (go (+ i 1))))))
    (store8 KEPT-BEGINS 0 areas-kept) (vec-add MODULES-KEPT h)))
(closed (areas-kept writes)
  (let (next (pages (load8 CELLS-NEXT 0)) top (& (load8 CELLS-TOP 0) (- 0 PAGE)) end (+ CELLS-AT CELLS-BYTES))
    (if writes
      (do (outside-too STAYS-AT (load8 STAYS-NEXT 0) 6) (outside-too NOTES-AT (load8 NOTES-NEXT 0) 6) (outside-too CELLS-AT next 6) (outside-too top end 6)
          (rec go (i 0) (if (< i (vec-size MEMORIES)) (let (m (vec-get MEMORIES i)) (do (outside-too (- m PAGE) (+ m (memory-bytes m)) 6) (go (+ i 1)))))))
      (do (area-goes-on STAYS-NEXT STAYS-AT STAYS-BYTES) (area-goes-on NOTES-NEXT NOTES-AT NOTES-BYTES) (pages-mapped next (- top next))
          (store8 FOUND-ROOTS 0 0) (publish (code-base) (load8 CODE-SIZE 0)) (stack-guarded (code-of wasm-or-overflowed) STACK-SIZE)))))
(def (area-goes-on next at bytes) (let (from (pages (load8 next 0))) (pages-mapped from (- (+ at bytes) from))))
(room FOUND-VALUE 24)
;; Nobody has given anything yet, but what this name has is known: the functions on texts, whose names are the values.
(closed (text-found module name)
  (let (l (wasm-root W-VALUES))
    (if (or (= l 0) (not (same-text? module "wasm:js-string"))) 0
      (rec go (i 0)
        (let (s (js-at l i))
          (if (not (str? s)) 0 (and (= (str-len s) (load8 (pointer name) 0)) (same-bytes? (+ (int s) BYTES) (+ name 8) (str-len s))) (do (store8 FOUND-VALUE 8 IMPORT-FN) (store8 FOUND-VALUE 16 (- -1 i)) (int FOUND-VALUE)) (go (+ i 1))))))))
;; If a module with the imports L can be the one that runs: the memories that stand in for its own wait for who comes, and its code is worth to be made ahead.
(def (ready-to-run? l)
  (and (rec go (i 0) (or (= i (vec-size l)) (let (e (pointer (vec-get l i))) (and (not (case (load8 e 8) IMPORT-TABLE 1 IMPORT-GLOBAL (load4 (pointer (load8 e 16)) 20) 0)) (go (+ i 1))))))
       (rec go (i 0) (if (< i (vec-size l)) (let (e (pointer (vec-get l i))) (do (if (= (load8 e 8) IMPORT-MEMORY) (vec-add STAND-INS (load8 e 16))) (go (+ i 1)))) 1))))
(apart (js-wasm-module (f val) (self val) (x val) (codes val)) val
  (let (l (view-of x))
    (if (= l 0) (wasm-mistake "Argument 0 must be a buffer source")
      (let (n (load8 l V-SPAN) from (view-place l 0 0) kept (module-kept from n))
        (if kept (int-word kept)
          (let (h (notes 32) p (notes (+ n 8)))
            (bytes-moved p from n) (store8 h 8 p) (store8 h 16 n)
            (let (m (do (store8 (pointer (load8 WASM-ROOTS 0)) W-VALUES codes) (module-tried p n text-found 1))) (if (str? m) m (do (store8 h 0 (int-of m)) (if (ready-to-run? (pointer (+ (int-of m) M-IMPORTS))) (if (load8 KEPT-IN 0) (module-ahead (int h)))) (int-word (int h)))))))))))
(def (module-of (h val)) (pointer (load8 (pointer (int-of h)) 0)))
;; What module M imports (WHAT 0) or exports (1 of an instance, 2 of the module H): for each its module, its name, its kind and its item, one behind the other. Of an import the item is its type.
(apart (js-wasm-says (f val) (self val) (h val) (what val)) val
  (let (imports (= (int-of what) 0) m (if (= (int-of what) 1) (pointer (int-of h)) (module-of h)) l (+ m (if imports M-IMPORTS M-EXPORTS)) a (js-empty))
    (rec go (i 0)
      (if (< i (vec-size l))
        (let (e (pointer (vec-get l i)) kind (load8 e 8) item (load8 e 16))
          (js-push-any a (if imports (text-there (load8 e 24)) (val 0))) (js-push-any a (text-there (load8 e 0))) (js-push-any a (int-word kind))
          (js-push-any a (int-word (if (and imports (= kind IMPORT-GLOBAL)) (load4 (pointer item) 16) item))) (go (+ i 1)))
        a))))
(def (text-there p) val (str-of (pointer (+ p 8)) (load8 (pointer p) 0)))
;; The sections of module H that have a name of their own, X: for each where its bytes stand and how many they are; or, with an ArrayBuffer TO, the bytes at X go there.
(apart (js-wasm-sections (f val) (self val) (h val) (x val) (to val)) val
  (if (!= to 0) (let (l (view-of to)) (do (bytes-moved (view-place l 0 0) (pointer (int-of x)) (load8 l V-SPAN)) to))
    (let (h (pointer (int-of h)) at (load8 h 8) a (js-empty))
      (store8 AT-BYTE 0 (+ at 8)) (store8 END-BYTE 0 (+ at (load8 h 16)))
      (rec go ()
        (if (bytes-left)
          (let (id (u8) n (u32) end (+ (load8 AT-BYTE 0) n))
            (if (= id 0) (let (k (u32) p (raw-bytes k) from (+ p k)) (if (and (= k (str-len x)) (same-bytes? p (+ (int x) BYTES) k)) (do (js-push-any a (int-word from)) (js-push-any a (int-word (- end from)))))))
            (store8 AT-BYTE 0 end) (go))
          a)))))
;; The import that is asked for is the next of the values: a function has no item, if it isn't one of WebAssembly, and all others are numbers; of our text functions -1 - which (wasm/texts.qc).
(room NEXT-VALUE 8)
(closed (value-found module name)
  (let (i (load8 NEXT-VALUE 0) v (js-at (wasm-root W-VALUES) (* 2 i)))
    (store8 NEXT-VALUE 0 (+ i 1)) (store8 FOUND-VALUE 8 (int-of (js-at (wasm-root W-VALUES) (+ (* 2 i) 1))))
    (store8 FOUND-VALUE 16 (if (int? v) (int-of v) (= (number-of v) js-into-wasm) (int-of (loadv v 24)) 0)) (int FOUND-VALUE)))
(apart (acts-run (m val)) val (let (m (int-of m)) (do (acts-done (acts-of m) (acts-count m)) (all-well (val 0)))))
;; An instance of module H with VALUES, for each import its value and its kind. The one that was made to check the bytes is the first, if what stood in for the values can become
;; them: a word that never changes is copied, a memory lies there already, and a number is in the code. Who wants another reads the bytes again.
(def (stand-ins-fit? m (values val))
  (let (l (+ m M-IMPORTS) out (+ m M-EXPORTS))
    (and (rec go (i 0)
           (or (= i (vec-size l))
             (let (e (pointer (vec-get l i)) v (js-at values (* 2 i)) p (if (int? v) (int-of v) 0) item (load8 e 16))
               (and (case (load8 e 8)
                      IMPORT-FN (if (int? v) (= item p) (> item 0))
                      IMPORT-GLOBAL (let (g (pointer p) s (pointer item) t (load4 s 16))
                        (and (not (| (load4 g 20) (load4 s 20))) (below? (load4 g 16) t) (or (moves? t) (and (= (load8 g 0) (load8 s 0)) (or (!= t V128) (= (load8 g 8) (load8 s 8)))))))
                      IMPORT-MEMORY (and (= item p) (not (u< (page-count p) (load8 e 32))) (or (= (load8 e 40) -1) (not (u< (load8 e 40) (memory-most p)))))
                      IMPORT-TAG (= item p) 0)
                    (go (+ i 1))))))
         ;; Who exports what it got gives that very one.
         (rec go (i 0) (or (= i (vec-size out)) (let (e (pointer (vec-get out i))) (and (not (and (= (load8 e 8) IMPORT-GLOBAL) (imported? l (load8 e 16)))) (go (+ i 1)))))))))
(def (imported? l item) (rec go (i 0) (and (< i (vec-size l)) (or (= (load8 (pointer (vec-get l i)) 16) item) (go (+ i 1))))))
(apart (js-wasm-links (f val) (self val) (h val) (values val)) val
  (let (h (pointer (int-of h)) m (load8 h 0))
    (store8 (pointer (load8 WASM-ROOTS 0)) W-VALUES values) (store8 NEXT-VALUE 0 0)
    (let (again (or (load8 h 24) (not (stand-ins-fit? (pointer m) values))) r (if again (module-tried (load8 h 8) (load8 h 16) value-found 0) (int-word m)))
      (if (str? r) (wasm-fails (wasm-root W-LINK) r)
        (let (l (pointer (+ (int-of r) M-IMPORTS)))
          (if (not again) (store8 h 24 1))
          (rec go (i 0) (if (< i (vec-size l)) (let (e (pointer (vec-get l i))) (do (case (load8 e 8) IMPORT-FN (if (> (load8 e 16) 0) (store8 (pointer (load8 e 16)) 0 (js-at values (* 2 i)))) IMPORT-GLOBAL (if (not again) (store8 (pointer (load8 e 16)) 0 (load8 (pointer (int-of (js-at values (* 2 i)))) 0))) 0) (go (+ i 1))))))
          (ran-in-wasm acts-run r) r)))))
;; MEMORIES. The ArrayBuffer of one has its bytes for its own, and a table that knows who else sees them but keeps nobody alive: when the memory grows, all those see nothing
;; any more. The memory holds it in a word in front of itself.
(def (buffer-of m) (- (pointer m) 32))
(apart (js-wasm-memory (f val) (self val) (least val) (most val) (shared val)) val
  (let (most (if (= most 0) -1 (js-integer most)) m (memory-given (js-integer least) most (if (lua-truth shared) 2 0))) (int-word m)))
(apart (js-wasm-buffer (f val) (self val) (m val) (b val)) val
  (let (m (int-of m) at (buffer-of m))
    (if (!= b 0)
      (let (l (list-of b) seen (new-table) mode (new-table))
        (raw-set mode (name-of "__mode") (letter 'k')) (meta-set seen mode)
        (if (= (load8 at 0) 0) (root-list-new (root-range-of at 1)))
        (store8 l V-BYTES (- m 16)) (store8 l V-SPAN (memory-bytes m)) (store8 l V-BUFFER seen) (store8 at 0 b) (store8 WHEN-GROWN 0 buffer-left)))
    (loadv at 0)))
(closed (buffer-left m)
  (let (b (loadv (buffer-of m) 0))
    (if (and (!= b 0) (!= b JS-NULL))
      (let (l (list-of b) seen (loadv l V-BUFFER))
        (rec go (i 0) (let (p (next-place seen i)) (if (>= p 0) (let (view (place-key seen p)) (do (js-sized view 0) (sees-nothing (list-of view)) (go (+ p 1)))))))
        (store8 l V-BUFFER (val 0)) (sees-nothing l) (store8 (buffer-of m) 0 JS-NULL)))))
(def (sees-nothing (l val)) (do (store8 l V-COUNT 0) (store8 l V-SPAN 0)))
(apart (js-wasm-grows (f val) (self val) (m val) (n val)) val (let (r (memory-grow (js-integer n) (int-of m))) (if (= r LOW-32) (val 0) (int-word r))))
;; TABLES AND GLOBALS: WHAT 0 makes one, 1 reads, 2 writes, and of a table 3 says its size and 4 grows it.
(apart (js-wasm-table (f val) (self val) (what val) (x val) (i val) (v val)) val
  (case (int-of what)
    0 (int-word (table-new (js-integer x) (if (= i 0) -1 (js-integer i)) (int-of v) 0))
    1 (let (t (int-of x)) (from-wasm (table-got-at t i) (table-type t)))
    2 (let (t (int-of x)) (do (table-got-at t i) (store8 (entry-at (int-of i) t) 0 (word-for-wasm v (table-type t))) (val 0)))
    3 (int-word (table-count (int-of x)))
    (let (t (int-of x)) (do (store8 WORDS-PASSED 0 (word-for-wasm v (table-type t))) (store8 WORDS-PASSED 8 (int-of i)) (store8 WORDS-PASSED 16 t) (let (r (table-grow 0 0)) (if (= r LOW-32) (val 0) (int-word r)))))))
(def (table-got-at t (i val)) val (if (and (int? i) (u< (int-of i) (table-count t))) (loadv (entry-at (int-of i) t) 0) (val 0)))
(apart (js-wasm-global (f val) (self val) (what val) (x val) (v val) (changes val)) val
  (let (k (int-of what))
    (if (= k 0) (let (t (int-of x) v (js-for-wasm (if (and (= v 0) (= t I64)) (big-of 0) v) t) g (global-new t (lua-truth changes))) (do (store8 g 0 (word-for-wasm v t)) (int-word (int g))))
      (let (g (pointer (int-of x)) t (load4 g 16))
        (if (= k 1) (from-wasm (loadv g 0) t) (= k 2) (let (v (js-for-wasm v t)) (do (store8 g 0 (word-for-wasm v t)) v)) (int-word (load4 g 20)))))))
(apart (js-wasm-function (f val) (self val) (n val)) val (wasm-function (int-of n)))
