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
(closed (js-wasm-begins (f val) (self val) (bad val) (link val) (trap val) (made val)) val
  (only-at-run)
  (areas-begun)
  (let (p (cells (* 8 W-WORDS)))
    (store8 WASM-ROOTS 0 p) (root-list-new (root-range-of p W-WORDS)) (store8 MORE-ROOTS 0 roots-listed) (store8 HOST-DOES 0 js-from-wasm)
    (store8 p W-BAD bad) (store8 p W-LINK link) (store8 p W-TRAP trap) (store8 p W-MADE made) (store8 p W-FUNCTIONS (new-table))
    (let (hot (if (load8 COUNTS 0) 1000 0)) (do (store8 CALLS-HOT 0 hot) (store8 LOOPS-HOT 0 hot)))   ; where calls are counted at all
    (stack-guarded (code-of wasm-or-overflowed) STACK-SIZE) (val 0)))
(closed (wasm-or-overflowed signal info) (if (near-memories? (load8 info SIGNAL-ADDRESS)) (outside) (overflowed signal info)))
(rare (wasm-fails (proto val) (text val)) val (thrown (js-error-object proto text)))
(rare (wasm-mistake text) val (wasm-fails (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text text)))
;; VALUES. What JavaScript gives is made a plain value first: that may run anything. Then the word of it is taken, which makes nothing.
(def (js-for-wasm (v val) t) val
  (case t (I32 F32 F64) (js-number v) (I64 V128) (wasm-mistake "no such value yet") v))
(def (word-for-wasm (v val) t)
  (case t I32 (wrap (js-bits-in v)) F32 (f32 (int (as-float v)) 1) F64 (int (as-float v))
    (if (= v JS-NULL) 0 (not (under-function? t)) (int (if (= v 0) (js-end-mark) v))
      (and (function-object? v) (= (number-of v) js-into-wasm)) (int-of (loadv v 24)) (int (wasm-mistake "not a function of WebAssembly")))))
(def (under-function? t) (let (h (ref-heap t)) (or (= h H-FUNC) (= h H-NOFUNC) (and (>= h 0) (= (type-kind (type-at h)) K-FUNC)))))
(def (from-wasm (w val) t) val
  (case t I32 (int-val (sx (int w) 32)) F32 (number-seen-there (num (f32 (int w) 0))) F64 (number-seen-there (num (int w))) (I64 V128) (wasm-mistake "no such value yet")
    (if (= w 0) JS-NULL (under-function? t) (wasm-function (int w)) (= w (js-end-mark)) (val 0) w)))
;; The one function that stands for number N.
(closed (wasm-function n) val
  (let (all (wasm-root W-FUNCTIONS) k (int-word n) f (raw-get all k))
    (if (!= f 0) f (let (c (make-closure (listing js-into-wasm) 1 2)) (do (store8 c 16 0) (store8 c 24 k) (raw-set all k c) c)))))
;; INTO WEBASSEMBLY. L: `this` and what the function gets.
(room WORDS-GIVEN 8192) (room COUNT-GIVEN 8) (room ALL-WELL 8)
(def (all-well (v val)) val (do (store8 ALL-WELL 0 1) v))
(closed (wasm-runs (n val)) val (all-well (val (wasm-gives (int-of n) WORDS-GIVEN (load8 COUNT-GIVEN 0)))))
(closed (js-into-wasm (f val) (l val)) val
  (let (n (int-of (loadv f 24)) t (type-at (fn-type n)) k (type-takes t) m (type-gives t) given (- (list-count l) 1))
    (rec go (i 0) (if (and (< i k) (< i given)) (do (list-put l (+ i 1) (js-for-wasm (list-at l (+ i 1)) (type-value t i))) (go (+ i 1)))))
    (rec go (i 0) (if (< i k) (do (store8 (nth WORDS-GIVEN i) 0 (word-for-wasm (let (v (lua-pick l (+ i 1)) t (type-value t i)) (if (and (= v 0) (= t I32)) (int-word 0) v)) (type-value t i))) (go (+ i 1)))))
    (let (w (do (store8 COUNT-GIVEN 0 k) (ran-in-wasm wasm-runs (int-word n))))
      (if (= m 0) (val 0) (= m 1) (from-wasm w (type-value t k))
        (let (got (fixed-list m) a (do (rec go (i 0) (if (< i m) (do (list-put got i (from-wasm (if i (loadv (nth WORDS-PASSED (- i 1)) 0) w) (type-value t (+ k i)))) (go (+ i 1))))) (js-empty)))
          (rec go (i 0) (if (< i m) (do (js-push-any a (list-at got i)) (go (+ i 1))) a)))))))
;; RUNS does that for X. What is thrown on the way comes by here, and the frames of who will never go on are given back.
(def (ran-in-wasm runs (x val)) val
  (let (top (load8 FRAMES-TOP 0) frames (load8 REF-FRAMES 0) v (do (store8 ALL-WELL 0 0) (catch runs x)))
    (if (and (load8 ALL-WELL 0) (not (load8 WASM-THROWN 0))) v (wasm-left top frames v))))
(rare (wasm-left top frames (v val)) val
  (store8 FRAMES-TOP 0 top) (store8 REF-FRAMES 0 frames) (store8 NEXT-WALKED 0 0)
  (if (load8 WASM-THROWN 0) (do (store8 WASM-THROWN 0 0) (wasm-fails (wasm-root W-TRAP) (str-text "uncaught exception")))
    (= (int v) (load8 TRAPPED 0)) (wasm-fails (wasm-root W-TRAP) (str-text (pointer (int v))))
    (val (throw v))))
;; OUT OF IT: the record R says who is called, and what comes back goes on as the words of its type.
(closed (js-from-wasm r)
  (let (r (pointer r) t (type-at (load8 r 8)) k (type-takes t) m (type-gives t) l (fixed-list (+ k 1)))
    (list-put l 0 (val 0))
    (rec go (i 0) (if (< i k) (do (list-put l (+ i 1) (from-wasm (loadv (nth WORDS-PASSED i) 0) (type-value t i))) (go (+ i 1)))))
    (let (v (lua-first (lua-call-list (loadv r 0) l)))
      (if (= m 0) 0
        (= m 1) (word-for-wasm (js-for-wasm v (type-value t k)) (type-value t k))
        (let (got (fixed-list m))
          (rec go (i 0) (if (< i m) (do (list-put got i (js-for-wasm (js-at v i) (type-value t (+ k i)))) (go (+ i 1)))))
          (rec go (i 1) (if (< i m) (do (store8 (nth WORDS-PASSED (- i 1)) 0 (word-for-wasm (list-at got i) (type-value t (+ k i)))) (go (+ i 1)))))
          (word-for-wasm (list-at got 0) (type-value t k)))))))
;; MODULES. What F does without a word, or the text of what is wrong.
(closed (wasm-reads (p val)) val (let (p (pointer (int p)) m (module-read (pointer (load8 p 0)) (load8 p 8))) (all-well (int-word m))))
(def (module-tried p n ask) val
  (let (a (fresh 16)) (do (store8 a 0 p) (store8 a 8 n) (store8 ASK-IMPORT 0 ask) (store8 ALL-WELL 0 0) (let (r (catch wasm-reads (val (int a)))) (if (load8 ALL-WELL 0) r (str-text (pointer (int r))))))))
;; The bytes stay, for functions get their code from them later: what was made of them 0, they 8, how many 16, and if an instance took that 24.
(closed (js-wasm-module (f val) (self val) (x val)) val
  (let (l (view-of x))
    (if (= l 0) (wasm-mistake "Argument 0 must be a buffer source")
      (let (n (load8 l V-SPAN) h (notes 32) p (notes (+ n 8)))
        (bytes-moved p (view-place l 0 0) n) (store8 h 8 p) (store8 h 16 n)
        (let (m (module-tried p n 0)) (if (str? m) m (do (store8 h 0 (int-of m)) (int-word (int h)))))))))
(def (module-of (h val)) (pointer (load8 (pointer (int-of h)) 0)))
;; What module M imports (WHAT 0) or exports (1 of an instance, 2 of the module H): for each its module, its name, its kind and its item, one behind the other. Of an import the item is its type.
(closed (js-wasm-says (f val) (self val) (h val) (what val)) val
  (let (imports (= (int-of what) 0) m (if (= (int-of what) 1) (pointer (int-of h)) (module-of h)) l (+ m (if imports M-IMPORTS M-EXPORTS)) a (js-empty))
    (rec go (i 0)
      (if (< i (vec-size l))
        (let (e (pointer (vec-get l i)) kind (load8 e 8) item (load8 e 16))
          (js-push-any a (if imports (text-there (load8 e 24)) (val 0))) (js-push-any a (text-there (load8 e 0))) (js-push-any a (int-word kind))
          (js-push-any a (int-word (if (and imports (= kind IMPORT-GLOBAL)) (load4 (pointer item) 16) item))) (go (+ i 1)))
        a))))
(def (text-there p) val (str-of (pointer (+ p 8)) (load8 (pointer p) 0)))
;; The import that is asked for is the next of the values: a function has no item, if it isn't one of WebAssembly, and all others are numbers.
(room NEXT-VALUE 8) (room FOUND-VALUE 24)
(closed (value-found module name)
  (let (i (load8 NEXT-VALUE 0) v (js-at (wasm-root W-VALUES) (* 2 i)))
    (store8 NEXT-VALUE 0 (+ i 1)) (store8 FOUND-VALUE 8 (int-of (js-at (wasm-root W-VALUES) (+ (* 2 i) 1))))
    (store8 FOUND-VALUE 16 (if (int? v) (int-of v) (= (number-of v) js-into-wasm) (int-of (loadv v 24)) 0)) (int FOUND-VALUE)))
(closed (acts-run (m val)) val (let (m (int-of m)) (do (acts-done (acts-of m) (acts-count m)) (all-well (val 0)))))
;; An instance of module H with VALUES, for each import its value and its kind. The one that was made to check the bytes is the first if it imports functions only; who wants
;; another reads the bytes again.
(closed (js-wasm-links (f val) (self val) (h val) (values val) (others val)) val
  (let (h (pointer (int-of h)) m (load8 h 0))
    (store8 (pointer (load8 WASM-ROOTS 0)) W-VALUES values) (store8 NEXT-VALUE 0 0)
    (let (again (or (load8 h 24) (lua-truth others)) r (if again (module-tried (load8 h 8) (load8 h 16) value-found) (int-word m)))
      (if (str? r) (wasm-fails (wasm-root W-LINK) r)
        (let (l (pointer (+ (int-of r) M-IMPORTS)))
          (if (not again) (store8 h 24 1))
          (rec go (i 0) (if (< i (vec-size l)) (let (e (pointer (vec-get l i))) (do (if (and (= (load8 e 8) IMPORT-FN) (load8 e 16)) (store8 (pointer (load8 e 16)) 0 (js-at values (* 2 i)))) (go (+ i 1))))))
          (ran-in-wasm acts-run r) r)))))
;; MEMORIES. The ArrayBuffer of one has its bytes for its own, and a table that knows who else sees them but keeps nobody alive: when the memory grows, all those see nothing
;; any more. The memory holds it in a word in front of itself.
(def (buffer-of m) (- (pointer m) 32))
(closed (js-wasm-memory (f val) (self val) (least val) (most val)) val
  (let (most (if (= most 0) -1 (js-integer most)) m (memory-new (js-integer least) most 0)) (int-word m)))
(closed (js-wasm-buffer (f val) (self val) (m val) (b val)) val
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
(closed (js-wasm-grows (f val) (self val) (m val) (n val)) val (let (r (memory-grow (js-integer n) (int-of m))) (if (= r LOW-32) (val 0) (int-word r))))
;; TABLES AND GLOBALS: WHAT 0 makes one, 1 reads, 2 writes, and of a table 3 says its size and 4 grows it.
(closed (js-wasm-table (f val) (self val) (what val) (x val) (i val) (v val)) val
  (case (int-of what)
    0 (int-word (table-new (js-integer x) (if (= i 0) -1 (js-integer i)) (int-of v) 0))
    1 (let (t (int-of x)) (from-wasm (table-got-at t i) (table-type t)))
    2 (let (t (int-of x)) (do (table-got-at t i) (store8 (entry-at (int-of i) t) 0 (word-for-wasm v (table-type t))) (val 0)))
    3 (int-word (table-count (int-of x)))
    (let (t (int-of x)) (do (store8 WORDS-PASSED 0 (word-for-wasm v (table-type t))) (store8 WORDS-PASSED 8 (int-of i)) (store8 WORDS-PASSED 16 t) (let (r (table-grow 0 0)) (if (= r LOW-32) (val 0) (int-word r)))))))
(def (table-got-at t (i val)) val (if (and (int? i) (u< (int-of i) (table-count t))) (loadv (entry-at (int-of i) t) 0) (val 0)))
(closed (js-wasm-global (f val) (self val) (what val) (x val) (v val) (changes val)) val
  (let (k (int-of what))
    (if (= k 0) (let (t (int-of x) v (js-for-wasm v t) g (global-new t (lua-truth changes))) (do (store8 g 0 (word-for-wasm v t)) (int-word (int g))))
      (let (g (pointer (int-of x)) t (load4 g 16))
        (if (= k 1) (from-wasm (loadv g 0) t) (= k 2) (let (v (js-for-wasm v t)) (do (store8 g 0 (word-for-wasm v t)) v)) (int-word (load4 g 20)))))))
(closed (js-wasm-function (f val) (self val) (n val)) val (wasm-function (int-of n)))
