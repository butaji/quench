;; LUA'S RULES: what stands behind its operations. This, ops.qc and the library are the only places that know them.
;; calls with 2 .. 6 arguments and with a list of them, right behind those of ops.qc: a call's number is that of lua-call-0 + 2 * arguments
;; Is F a function of the program that is known here, of KIND? Then it is opened with its list, and what becomes of each value is seen.
(def (known-here? (f val) kind) (and (= (kind-of f) kind) (= (facts-say F-CALLEE f (val 7)) 1)))
(def (opened-with-list n (f val) (a val) (b val) (c val) (d val) (e val) (g val)) val (one-given (enters f (given-list n a b c d e g) 0 0 0 0 0)))
(kin (lua-one-2 (f val) (a val) (b val)) val
  (let (k (kind-of f))
    (if (takes-words? f) (one-given (enters f a b 0 0 0 0))
      (and (not JS) (= k K-LISTED) (= (number-of f) lib-assert)) (if (lua-truth a) a (fail b))
      (and JS (= k K-LISTED) (= (number-of f) js-push) (table? a) (or (> (length-at a) 0) (= (facts-say F-CALLEE f (val js-push)) 1))) (if (> (length-at a) 0) (push-at a b (length-at a)) (js-push-on f a b))
      (known-here? f K-LISTED) (opened-with-list 2 f a b 0 0 0 0) (one-other-2 f a b))))
;; What a function gives in JavaScript is one value in any case. Only statements call so, and take none: there a match makes no array.
(kin (lua-call-2 (f val) (a val) (b val)) val
  (if (and JS (= (facts-say F-CALLEE f (val 6)) 1)) (statement-2 f a b)
    (and JS (= (kind-of f) K-FN) (= (number-of f) js-re-exec)) (js-re-test f a b)
    JS (lua-one-2 f a b)
    (takes-words? f) (enters f a b 0 0 0 0) (= f 0) (no-function f) (listed-2 f a b)))
(kin (lua-one-3 (f val) (a val) (b val) (c val)) val (if (takes-words? f) (if (and (not JS) (= (facts-say F-CALLEE (val (number-of f)) (val 3)) 1)) (lib-find-first a b c (val 0)) (one-given (enters f a b c 0 0 0))) (known-here? f K-LISTED) (opened-with-list 3 f a b c 0 0 0) (one-other-3 f a b c)))
(kin (lua-call-3 (f val) (a val) (b val) (c val)) val
  (if (and JS (= (facts-say F-CALLEE f (val js-str-replace)) 1)) (js-str-replace-void f a b c)
    JS (lua-one-3 f a b c)
    (takes-words? f) (enters f a b c 0 0 0) (= f 0) (no-function f) (listed-3 f a b c)))
(kin (lua-one-4 (f val) (a val) (b val) (c val) (d val)) val (if (takes-words? f) (if (and (not JS) (= (facts-say F-CALLEE (val (number-of f)) (val 3)) 1)) (lib-find-first a b c d) (one-given (enters f a b c d 0 0))) (known-here? f K-LISTED) (opened-with-list 4 f a b c d 0 0) (one-other-4 f a b c d)))
(kin (lua-call-4 (f val) (a val) (b val) (c val) (d val)) val
  (if JS (lua-one-4 f a b c d) (if (takes-words? f) (enters f a b c d 0 0) (= f 0) (no-function f) (listed-4 f a b c d))))
(kin (lua-one-5 (f val) (a val) (b val) (c val) (d val) (e val)) val (if (takes-words? f) (one-given (enters f a b c d e 0)) (known-here? f K-LISTED) (opened-with-list 5 f a b c d e 0) (one-other-5 f a b c d e)))
(kin (lua-call-5 (f val) (a val) (b val) (c val) (d val) (e val)) val
  (if JS (lua-one-5 f a b c d e) (if (takes-words? f) (enters f a b c d e 0) (= f 0) (no-function f) (listed-5 f a b c d e))))
(kin (lua-one-6 (f val) (a val) (b val) (c val) (d val) (e val) (g val)) val (if (takes-words? f) (one-given (enters f a b c d e g)) (known-here? f K-LISTED) (opened-with-list 6 f a b c d e g) (one-other-6 (called-here f) a b c d e g)))
(kin (lua-call-6 (f val) (a val) (b val) (c val) (d val) (e val) (g val)) val
  (if JS (lua-one-6 f a b c d e g) (if (takes-words? f) (enters f a b c d e g) (= f 0) (none-called f (row-here)) (listed-6 f a b c d e g))))
(kin (lua-one-list (f val) (l val)) val (if (known-here? f K-FN) (one-given (words-given f l)) (known-here? f K-LISTED) (one-given (enters f l 0 0 0 0 0)) (lua-first (list-args (called-here f) l))))
(kin (lua-call-list (f val) (l val)) val (list-args (called-here f) l))
;; F, which the row at hand calls. Code that mix makes for a known row doesn't ask: it would cost each call.
(def (called-here (f val)) val (if (and (not JS) (form-asked OF-ROW (val 1)) (= f 0)) (none-called f (row-here)) f))
(def CALL-LIST 7)
(use "core/run.qc")
(use "core/itself.qc")
(use "rt/table.qc")
(use "lua/number.qc")

;; words the runtime needs, among the roots
(def R-NOTHING (+ R-LUA 16))
(def R-GLOBALS (+ R-LUA 24))
(def R-STRINGS (+ R-LUA 32))       ; the metatable of all-results strings
(def R-INDEX (+ R-LUA 40)) (def INDEX-HOME 1)
;; From R-INDEX on names stand that nobody writes once a program runs, so a finished program knows them.
(def R-LEN (+ R-LUA 56))     ; `__len`, in JavaScript `length`
(def R-EQ (+ R-LUA 64))      ; `__eq`, in JavaScript `prototype`
(def R-NEXT (+ R-LUA 72)) (def R-ARRAY-PROTO R-NEXT)     ; Lua has `next`, JavaScript has arrays
(def R-OVERFLOW (+ R-LUA 80))       ; what is thrown where the stack ends
(def R-MAIN (+ R-LUA 88))
(def R-FILES (+ R-LUA 96))        ; the metatable of files, and the two that io.read and io.write use
(def R-REGEXP-PROTO R-FILES)        ; JavaScript has patterns
(def R-OBJECT-PROTO (+ R-LUA 104)) (def R-FUNCTION-PROTO (+ R-LUA 112))
(def R-LOADED (+ R-LUA 120)) (def R-PATTERNS R-LOADED)     ; Lua has modules, JavaScript has patterns that were read
(def R-OPEN (+ R-LUA 128))
(def R-ARG (+ R-LUA 136))
(def R-NAMES (+ R-LUA 144))
;; JavaScript's patterns: how they and their answers are laid out, and the programs of patterns that never move.
(def R-RE-LAYOUT (+ R-METHODS 8)) (def R-RE-ARR-LAYOUT (+ R-METHODS 16)) (def R-OWN-PATTERNS (+ R-METHODS 24))
(def R-BASIC (+ R-METHODS 8))       ; in Lua, the metatables of values that are no objects (`basic-kind`)
(def R-TYPES (+ R-METHODS 32))
(def R-TYPE-NIL R-TYPES) (def R-TYPE-BOOL (+ R-TYPES 8)) (def R-TYPE-NUM (+ R-TYPES 16)) (def R-TYPE-STR (+ R-TYPES 24))
(def R-TYPE-TABLE (+ R-TYPES 32)) (def R-TYPE-FN (+ R-TYPES 40)) (def R-TYPE-USER (+ R-TYPES 48)) (def R-TYPE-THREAD (+ R-TYPES 56))
(def R-ERROR-PROTO (+ R-NO-MEMORY 8)) (def R-REFERENCE-PROTO (+ R-NO-MEMORY 16))
(def R-BINDINGS (+ R-NO-MEMORY 24))
(def R-SYNTAX-PROTO (+ R-NO-MEMORY 32)) (def R-EVAL (+ R-NO-MEMORY 40)) (def R-EVALUATING (+ R-NO-MEMORY 48))
(def R-TYPE-ERROR-PROTO (+ R-NO-MEMORY 56)) (def R-ARRAY-ITEMS (+ R-NO-MEMORY 64))
(def R-HIDDEN (+ R-NO-MEMORY 72)) (def R-MAKER (+ R-NO-MEMORY 80))   ; the names of what hides fields and of what made an object
(def R-FRESH-THIS (+ R-NO-MEMORY 88))   ; what `new` or `super` hands to the class that it calls
(def R-PROMISE-PROTO (+ R-NO-MEMORY 96)) (def R-GENERATOR-PROTO (+ R-NO-MEMORY 104)) (def R-LATER-PROTO (+ R-NO-MEMORY 112))
(def R-JOBS (+ R-NO-MEMORY 120)) (def R-JOBS-LAST (+ R-NO-MEMORY 128)) (def R-RUNNER (+ R-NO-MEMORY 136)) (def R-UNHEARD (+ R-NO-MEMORY 144))
(def R-TIMERS (+ R-NO-MEMORY 152)) (def R-TIMER-COUNT (+ R-NO-MEMORY 160)) (def R-GIVEN-BACK (+ R-NO-MEMORY 168)) (def R-ITEMS-PROTO (+ R-NO-MEMORY 176))
(def R-FUNCTION-OBJECT (+ R-NO-MEMORY 184))
(def R-NUMBERS (+ R-NO-MEMORY 192)) (def R-BOOLS (+ R-NO-MEMORY 200))   ; what numbers and booleans have, as R-STRINGS is for texts
(def R-RANGE-PROTO (+ R-NO-MEMORY 208))
(def R-GIVEN-PROTO (+ R-NO-MEMORY 216))   ; what every object `arguments` has beyond all others
(def R-SURE (+ R-NO-MEMORY 224))   ; a bit for each name that a constructor gives its object in any case (js/items.qc)
(def R-LAST-TEXT (+ R-NO-MEMORY 232))   ; of a regular expression's last match: in which text, by which program, from where
(def R-LAST-PROG (+ R-NO-MEMORY 240))
(def R-LAST-AT (+ R-NO-MEMORY 248))
(def R-BIGS (+ R-NO-MEMORY 264))   ; what big numbers have
(def R-CALLED (+ R-NO-MEMORY 256))   ; the names of functions (js/called.qc)
(def R-SEEN-TEXT (+ R-NO-MEMORY 272)) (def R-SEEN (+ R-NO-MEMORY 280))   ; the last wide text that patterns read, and what they saw (js/letters.qc)
(def R-SPOKEN (+ R-NO-MEMORY 288))   ; where the texts of functions stand (js/called.qc)
(def R-PROXY-KEY (+ R-NO-MEMORY 296))   ; the key that a proxy was asked for last (js/proxy.qc)
(def (fixed-roots) (+ R-NO-MEMORY (if JS 304 8)))

(def (number? (v val)) (or (int? v) (float? v) (boxed? v)))
(quiet (js-float (v val)) num (if JS (to-num (js-number-plain v)) 0.0))
(rare (js-float-asked (v val)) num (if JS (js-float (js-plain v)) 0.0))
(def (as-float (v val)) num (if JS (if (float? v) (num-of v) (int? v) (float (int-of v)) (= (facts-say F-NO-OBJECT v v) 1) (js-float v) (js-float-asked v)) (num-of v)))
(def (to-num (v val)) num (if (float? v) (num-of v) (float (int-of v))))

;; AN ERROR goes to the handler first, while all that led to it still stands, and so do the handler's own errors, until it makes none. What it gives is thrown.
(room UNYIELDING 8)                 ; how many functions of the library wait for one that they called, and can't be left and come back to
(def (waits-for (r val)) val (do (store8 UNYIELDING 0 (- (load8 UNYIELDING 0) 1)) r))
(def (waits-on) (store8 UNYIELDING 0 (+ (load8 UNYIELDING 0) 1)))
(room GUARDS 8)                ; how many calls that catch errors stand in one another
(def MOST-GUARDS 200)
(room HANDLING 8)              ; how many of its calls are going on
(def MOST-HANDLED 10)
(def IN-HANDLER "error in error handling")
(room HANDLES 8)               ; the number of `handled` while there is a handler
(closed (handled (what val)) val
  (let (h (loadv ROOTS R-HANDLER) n (load8 HANDLING 0))
    (if (> n MOST-HANDLED) (str-text IN-HANDLER) (do (store8 HANDLING 0 (+ n 1)) (lua-first (lua-call-1 h what))))))
(rare (thrown (what val)) val (val (throw (list-2 (val FALSE) what))))
(rare (fail (what val)) val (thrown (let (h (load8 HANDLES 0)) (if h (val (call h what)) what))))
;; An error of this program's place, which goes in front if it is told. In JavaScript all that goes wrong is an object: a TypeError, where nobody says what else.
(rare (complain (what val)) val (if JS (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) what)) (fail (with-place what 0))))
;; The same of an operation.
(rare (misdone text) val (misfit text (str-text "") ""))
(rare (framed text (a val) more) val (str-join (str-text text) (str-join a (str-text more))))
(rare (misfit text (a val) more) val (let (what (framed text a more)) (if JS (complain what) (fail (with-place what 1)))))
(rare (fails text) val (complain (str-text text)))
(rare (says text (a val) more) val (complain (framed text a more)))
;; A symbol is a text that begins with a byte that no other text has: it is a key like any other, and two are one if they say the same.
(def (js-symbol-text? (k val)) (and (= (str-byte k 0) 255) (!= (str-len k) 0) (not (wide-text? k))))
(def (big? (v val)) (and JS (= (kind-of v) K-BIG)))
(def (type-name (v val)) val
  (if (= v 0) (loadv ROOTS R-TYPE-NIL)
    (and JS (= v JS-NULL)) (loadv ROOTS R-TYPE-TABLE)
    (= (tag-of v) T-BOOL) (loadv ROOTS R-TYPE-BOOL)
    (number? v) (loadv ROOTS R-TYPE-NUM)
    (case (kind-of v)
      K-STR (if (and JS (js-symbol-text? v)) (loadv ROOTS R-TYPE-USER) (loadv ROOTS R-TYPE-STR))
      K-TABLE (if (and (not JS) (= (meta-of v) (loadv ROOTS R-FILES))) (loadv ROOTS R-TYPE-USER) (loadv ROOTS R-TYPE-TABLE))
      (K-THREAD K-BIG) (loadv ROOTS R-TYPE-THREAD) K-MADE (loadv ROOTS R-TYPE-TABLE) K-VALS (loadv ROOTS R-TYPE-USER)
      (loadv ROOTS R-TYPE-FN))))
(def (js-type-code (v val))
  (if (not (str? v)) -1
    (rec go (i 0) (if (= i ANSWERED-CODE) -1 (str-same v (loadv ROOTS (+ R-TYPES (<< i 3)))) i (go (+ i 1))))))
(def ANSWERED-CODE 8)   ; the block of a field that somebody answers for (js/accessors.qc)
(def (js-is-type (x val) (k val))
  (case (int-of k)
    0 (= x 0)
    1 (= (tag-of x) T-BOOL)
    2 (number? x)
    3 (and (str? x) (not (js-symbol-text? x)))
    4 (or (= x JS-NULL) (table? x))
    6 (and (str? x) (js-symbol-text? x))
    7 (big? x)
    ANSWERED-CODE (= (kind-of x) K-VALS)
    (and (not (js-nullish? x)) (!= (tag-of x) T-BOOL) (not (number? x))
         (let (kd (kind-of x)) (and (!= kd K-STR) (!= kd K-TABLE) (!= kd K-THREAD) (!= kd K-VALS) (!= kd K-BIG))))))
(room FAULT-AT 8)            ; the row whose operation wasn't the usual one, 0 if no row does it: whoever goes on to what may say what its operand is called writes it
(def (at-row! row) (store8 FAULT-AT 0 row))
(def (told?) (and (not JS) (block-on B-TOLD)))
(def (at-this-row) (if (told?) (at-row! (row-here))))
;; For who is left to the interpreter when it is called (lua/leave.qc): it takes the row with it, as what is written in front of a call stays in the code that leaves.
(def (this-row) (if (told?) (row-here) 0))
(def (from-row! row) (if (told?) (at-row! row)))
;; What an object is called where it is wrong: as its metatable says under __name.
(rare (kind-name (v val)) val (let (n (if JS (val 0) (meta-method v "__name"))) (if (and (!= n 0) (str? n)) n (= (raw-kind v) K-VALS) (str-text "light userdata") (type-name v))))
(rare (blames text (v val) more other) val (misfit text (if JS (kind-name v) (str-join (kind-name v) (str-join (str-text more) (operand-name other)))) (if JS more "")))

;; LISTS: none or several values as one word, an object with the tag T-MANY: header, count, values
(def K-LIST 17)
(def (list? (v val)) (if (or (number-or-plain? v) (= (facts-say F-ONE v v) 1)) 0 (= (tag-of v) T-MANY)))
(def (one? (v val)) (not (list? v)))
;; Its kind is said, so that a function that gives a list or something else is known to.
(def (list-sized n count prefix) val
  (let (bytes (+ 16 (<< n 3)) l (allocate K-LIST 2 bytes (+ 16 (<< prefix 3))))
    (store8 l 8 count) (known-as K-LIST (val (| (int (address l)) (<< T-MANY TAG))))))
(def (list-room n) val (list-sized n 0 0))
(def (fixed-list n) val (list-sized n n 0))
;; Write all values before any allocation can expose them to the collector.
(def (fresh-list n) val (list-sized n n n))
(def (list-count (l val)) (load8 (address l) 8))
(def (list-at (l val) i) val (loadv (+ (address l) (<< i 3)) 16))
;; A list stands with its tag, so rows that hold its plain address lose it when something is allocated: what a list takes has its word before (`at-hand`).
(def (list-add (l val) (v val)) val (let (v (at-hand v) n (list-count l)) (list-counts (list-put l n v) (+ n 1))))
(def (list-put (l val) i (v val)) val (do (store8 (+ (address l) (<< i 3)) 16 v) l))
(def (list-counts (l val) n) val (do (store8 (address l) 8 n) l))
(def (count-in (x val)) (if (list? x) (list-count x) 1))
(closed (part-to (r val) (x val) from) val
  (let (n (- (count-in x) from) at (list-count r))
    (if (<= n 0) r (one? x) (list-add r x)
      (do (copy (+ (address r) (<< at 3) 16) (+ (address x) (<< from 3) 16) (<< n 3)) (list-counts r (+ at n))))))
(closed (list-with (l val) (x val)) val (part-to (part-to (list-room (+ (list-count l) (count-in x))) l 0) x 0))
;; A fresh list shows what lay there before, so nothing may be allocated until it is full: all that it takes has its word first (`at-hand`).
(def (list-1 (a val)) val (let (a (at-hand a)) (list-put (fresh-list 1) 0 a)))
(def (list-2 (a val) (b val)) val (let (a (at-hand a) b (at-hand b)) (list-put (list-put (fresh-list 2) 0 a) 1 b)))
(def (list-3 (a val) (b val) (c val)) val (let (a (at-hand a) b (at-hand b) c (at-hand c)) (list-put (list-put (list-put (fresh-list 3) 0 a) 1 b) 2 c)))
;; N given values as one list, for a function that takes them so.
(def (given-list n (a val) (b val) (c val) (d val) (e val) (g val)) val
  (let (a (at-hand a) b (at-hand b) c (at-hand c) d (at-hand d) e (at-hand e) g (at-hand g) l (fresh-list n)) (rec go (k 0) (if (= k n) l (do (list-put l k (case k 0 a 1 b 2 c 3 d 4 e g)) (go (+ k 1)))))))

;; FUNCTIONS: header, number in the program's table + identity * 2^32, upvalues. K-LISTED ones take their arguments as one list.
(def (number-of (f val)) (load4 f 8))
;; a function gets itself and always six words more: what isn't given is nil
;; A call that stays one, so that the function's number stays seen as what the caller needs.
;; The word before the rows holds the aligned step address. Bit zero requests fusion on entry.
;; Avoid a new page for single steps when fusion is cheap. Estimate three words per row for the plan, live sets and pointers.
(def (step-word f) (load8 (- (fn-rows f) 8) 0))
(def (steps-of f) (pointer (& (step-word f) 0xfffffffffffe)))
;; Working out which steps join costs some 2,000 instructions a row, and a joined one saves about 15: the word counts the entries above the address, from below 0 up, until that pays.
(def ONE-ENTRY (<< 1 48)) (def ENTRIES-PER-PLAN 64) (def UNPLANNED (| (<< (- 0 ENTRIES-PER-PLAN) 48) 1))
(def (walks? body) (= (fn-code body) (load8 WALK-CODE 0)))
;; Only steps written in place get lua-walk. Other entries still need the separate step address.
;; The way that already knows its body walks skips the walk test. Body stands third, where the steps take it.
(def (walked-rows (f val) (a val) body (c val) (d val) (e val) (g val) (b val)) val
  (let (at (frame-begun (vals) f a b c d e g)) (walk-frame (fn-rows body) at body)))
(def (walked-with (f val) (a val) (b val) (c val) (d val) (e val) (g val) body) val
  (let (at (frame-begun (vals) f a b c d e g)) (walk-frame (if (walks? body) (fn-rows body) (steps-of body)) at body)))
;; The other registers begin with what frames that are done left there: nobody reads one before it is written, and a collection ends what is left over (rt/heap.qc).
(def (frame-begun at (f val) (a val) (b val) (c val) (d val) (e val) (g val))
  (do (frame-prefix at f a b c) (store8 at 32 d) (store8 at 40 e) (store8 at 48 g) at))
;; Both arities include the closure. A short caller may still owe nils to a wider callee.
(def PREFIX-WORDS 4)
(def (frame-prefix at (f val) (a val) (b val) (c val))
  (do (store8 at 0 f) (store8 at 8 a) (store8 at 16 b) (store8 at 24 c) at))
;; A row holds an eighth of how far behind the code of the first step, in the program's table, that of its own is noted: an address takes that times eight for nothing.
(def (step-mark k) (<< k 3))
(room STEPS-AT 8)          ; written where rows get their steps: a program without them needs none
(def (steps-at) (load8 STEPS-AT 0))
(def (step-behind to mark) (>> (- (+ to (<< mark 3)) CODE-WORD (table)) 6))
(def (step-to (pc place) to) (step-behind to (row-op pc)))
(def (first-step (pc place) at (f place)) (run-steps pc at f (steps-at)))
(closed (walk-frame steps at body) val
  (do (top-at (frame-end at body))
    (let (v (first-step steps at body)) (if (!= v GONE-ON) (val v) (walk-later)))))
;; The same in the step that calls, which can't own the stack: it puts the top back itself.
(late (walked-here steps at body p) val
  (do (top-moves (nth at (load2 p 28)))   ; not many: that was asked when it was noted
    (let (v (call (step-behind (steps-at) (load2 p 30)) steps at body (steps-at))) (do (top-moves at) (if (!= v GONE-ON) (val v) (walk-later))))))
(def (frame-end at body)
  (let (n (fn-registers body)) (do (if (> n MOST-LEFT) (do (seldom n) (clear-bytes (+ at 56) (- (<< n 3) 56)))) (nth at n))))
;; A last call (core/run.qc) of what is walked takes over the frame AT, unless only the first result counts.
;; What the call at PC went to last time, if F is that again: known by a guessed branch, so all that is read through it (its steps, their operands, how far
;; the frame goes) waits for nothing. That it is a function that is walked was asked when it was noted. A collection moves objects and ends it (rt/heap.qc).
;; These give what register D held before: nothing is written. Asked of the operation, not of the values: a compare at run time is guessed wrong as often as a branch.
;; i++ of JavaScript that an index takes at once: a step goes on only with a whole number, so the index asks for none.
(def (counts? op) (and JS (= op lua-sub)))
(def (counts-whole? (x val) (y val)) (and (ints? x y) (small? (count-made x y))))
(def (count-made (x val) (y val)) val (int-word (- (int-of x) (int-of y))))
(def (has-forms? op) (u< (- op lua-add) (- (+ lua-bnot 1) lua-add)))
;; The operation that does what OP does where nothing has to be found out, and gives 1 where its value stands at `usual-place`, else 0. A long step goes on only then: what it asked of the object
;; holds to its end.
(def (usual-of op) (if (= op lua-index-at) index-usual 0))
(def (index-usual (t val) site)
  (let (word (load8 site 8)) (and (object-word? t) (= (load8 t 8) word) (same-says-in? word))))
(def (usual-place (t val) site) (site-slot (int t) site))
(rare (found-again (pc place) at (f place)) val (op-at pc lua-index-at (reg-of at (row-a pc)) (val (row-at f (pool-place (- pc ROW)))) (val 0)))
;; A fraction takes the place of a fraction: what the layout says of that place holds as before.
(def (put-like (o val) site (v val)) val
  (let (base (met-base o (load8 site 8))) (if base (do (store8 (site-slot base site) 0 v) v) (lua-set-at o site v))))
(def (chains? op) (case op (lua-add lua-sub lua-mul lua-div) 1 0))
(def (chain-starts? op (x val) (y val)) (and (chains? op) (not (int? x))))
(def (in-chain op (x num) (y num)) num (case op lua-add (f+ x y) lua-sub (f- x y) lua-mul (f* x y) (f/ x y)))
(def (one-of-chain op (x val) (y val)) val (case op lua-add (lua-add x y) lua-sub (lua-sub x y) lua-mul (lua-mul x y) (lua-div x y)))
;; What a chain failed at asks the frame again, so that nothing has to be kept for it.
(ahead (done-alone (pc place) at op from (last val))
  (store8 (reg-slot at (row-d pc)) 0 (one-of-chain op (if (= from FED-A) last (reg-of at (row-a pc))) (if (= from FED-B) last (reg-of at (row-b pc))))))
(def (num-in (v val)) num (num-of v))
(def (chain-ends? (x num)) (f<= x x))
(def (chain-val (x num)) val (num-val x))
;; Does it only turn a truth around?
(def (turns? op) (and JS (= op lua-flip)))
(def (gives-last? op) (or (= op lua-set-index) (= op lua-field)))
(def (remembers? op) (u< (- op lua-one-0) 12))
(def SHORT-CALL 0) (def WIDE-CALL 1) (def FOR-NOTHING 2)
;; In JavaScript only a statement calls for all results, and takes none: what nobody hears needn't be made.
(def (notes-kind op n) (if (> n PREFIX-WORDS) WIDE-CALL (and JS (& (- op lua-one-0) 1)) FOR-NOTHING SHORT-CALL))
;; Places may share their notes, but only with others that call F in the same way.
(def (noted-as (f val) kind) (+ (int f) kind))
(def (for-nothing g) (if JS (case g js-re-exec js-re-test js-str-replace js-str-replace-void g) g))
(def (site-notes (pc place)) (+ SOON (<< (& (row-noted pc) (* 8 (- CALL-SITES 1))) 2)))
(def (called-at (pc place) op (f val) (a val) (b val) (c val) (d val) (e val)) val
  (let (n (fn-params (fn op)) a (if (> n 1) a (val 0)) b (if (> n 2) b (val 0)) kind (notes-kind op n) short (!= kind WIDE-CALL) p (site-notes pc))
    (do
      (if (!= (load8 p 0) (noted-as f kind)) (called-first p f kind (row-here)))
      (let (body (load8 p 8) to (load8 p 16))
        (if body (walked-here to (if short (frame-prefix (vals) f a b c) (frame-begun (vals) f a b c d e (val 0))) body p)
            (do (seldom to) (if (and (not JS) (not to) (= f 0)) (none-called f (row-here)) (val (call (if to (int to) op) f a b c d e (val 0))))))))))
;; A row that meets a key which is no whole number is noted too: the first code that is made of it has that way. (In JavaScript asking costs the steps more than it gave.)
(def (op-at (pc place) op (x val) (y val) (z val)) val
  (do (if (and (not JS) (or (= op lua-index) (= op lua-set-index)) (not (int? y)) (load8 COUNTS 0)) (name-in-row pc op))
      (if (= op lua-index) (let (v (lua-index x y)) (if v v (nil-in-row pc x y))) (val (call op x y z)))))
;; With a chain of two or more behind it, a whole number times a fraction is worth its own way.
(def (own-before-chain? op) (and JS (= op lua-mul)))
(def (before-chain (x val) (y val)) val (times IN-A-STEP x y))
(def (result-for op (v val)) val (if (& (- op lua-one-0) 1) v (lua-first v)))
;; Notes what F leads to: rows to walk, a function to call, or 0 where only the call itself finds out. Calls that write a SHORT frame
;; walk only what gets all its parameters so. In-place steps are final. Keep the entry operation beside the link to avoid a dependent load.
;; Where functions get hot, only a call that may decide something takes the door (lua-enter). The calls before it are noted like all that is walked, but
;; begin with a step that counts them (lua/heat.qc): this is its mark, and 0 where nothing gets hot.
(room COUNTS 8)
(def (notes-of (f val)) (rec go (i (load8 SOON-NOTED 0)) (if i (let (p (+ SOON (- i 1))) (do (if (= (& (load8 p 0) -4) (int f)) (store8 p 0 (int p))) (go (- (load4 p 24) 1)))))))
(rare (called-first p (f val) kind row)
  (if (and (not JS) (not (lua-function? f))) (none-called f row))
  (let (g (if (= (kind-of f) K-FN) (number-of f) 0) body (fn g)
        fits (and g (<= (fn-registers body) MOST-LEFT) (or (= kind WIDE-CALL) (<= (fn-params body) PREFIX-WORDS))) door (and g (= (fn-code body) (code-of lua-enter)))
        counts (and fits door (load8 COUNTS 0) (uncounted? g)) walked (and fits (or counts (walks? body))))
    (do (store8 p 0 (if (and door (not counts)) p (noted-as f kind)))   ; on its first way in it is not noted yet: no value is P
        (store8 p 8 (if walked body 0)) (store8 p 16 (if counts (int (steps-of body)) walked (int (fn-rows body)) (= kind FOR-NOTHING) (for-nothing g) g))
        (if walked (do (store2 p 28 (fn-registers body)) (store2 p 30 (if counts (load8 COUNTS 0) (row-op (fn-rows body))))))
        ;; Link a site only once, even when its callee changes. Zero means unlinked, one ends the list.
        (if (not (load4 p 24)) (do (store4 p 24 (+ (load8 SOON-NOTED 0) 1)) (store8 SOON-NOTED 0 (+ (- p SOON) 1)))))))
;; In JavaScript every call counts only the first, so it can wait for the caller of the caller.
(def (takes-over? op (f val))
  (and (or JS (object-word? f) (int (none-called f (row-here)))) (or JS (& (- op lua-one-0) 1)) (remembers? op) (= (kind-of f) K-FN)
       (let (n (number-of f) body (fn n))
         (or (walks? body) (and (= (fn-code body) (load8 ENTER-CODE 0)) (or (only-counts? body) (only-counted? f)))))))
(late (taken-over at (f val) (a val) (b val) (c val) (d val) (e val) (g val))
  (let (body (fn (number-of f)))
    (do (top-moves (frame-end (frame-begun at f a b c d e g) body)) (first-step (steps-of body) at body))))
(rare (walk-later) val
  (val (call (load8 LATER 0) (loadv LATER 8) (loadv LATER 16) (loadv LATER 24) (loadv LATER 32) (loadv LATER 40) (loadv LATER 48) (loadv LATER 56) (loadv LATER 64))))
(room ENTER-CODE 8)         ; that of lua-enter where calls are counted, else 0
(room WALK-CODE 8)          ; that of lua-walk, or 0 before the first walk: in a finished program always
(rare (code-of n) (fn-code (fn n)))
;; A finished program knows if it can only be one of two: one test tells them apart, and both are called as they are.
;; Facts may know a version of the function that is made for this call. One that the interpreter walks gets its values where it reads them.
(def SMALL-30 (<< 1 30))
(def LO-U30 (- 0 HALF))
(def LO-30 (- (- 0 SMALL-30) HALF))
(def HI-30 (- (- SMALL-30 1) HALF))
;; The entry profile, captured variables and a specialized direct call
;; have different encodings. They test the same concrete predicates.
(def (small-30? (x val) low) (u< (- (int x) low) (+ 1 (- HI-30 low))))
(def (matches-table? (x val) bare layout)
  (and (object-word? x)
       (if bare (bare-table? x) (> layout 0) 1 (= (load1 x 0) K-TABLE))
       (or (= layout 0) (= (load8 x 8) layout))))
(def (matches-function? (x val) id)
  (and (object-word? x) (= (load1 x 0) K-FN) (= (load4 x 8) id)))
(def (fits-param? target i (x val))
  (let (r (facts-say F-FITS (val (+ (<< target 8) i)) x))
    (if (= r 1) 1
      (= r -1) (small-30? x LO-U30)
      (= r 2) (small-30? x LO-30)
      (= r 3) (small? x)
      (= r 4) (float? x)
      (> r 4) (or (and (= (& r 1) 1) (= x 0))
                  (matches-table? x (& r 2) (& r -4)))
      0)))
;; One that calls itself has versions for the numbers near its end (lua/compiler.qc).
(def (kth k (a val) (b val) (c val) (d val) (e val) (g val)) val (case k 1 a 2 b 3 c 4 d 5 e 6 g (val 0)))
(def (direct-call target (f val) (a val) (b val) (c val) (d val) (e val) (g val)) val
  (let (f (told F-CALLED f (val target)) id (facts-say F-ALIAS (val target) a))
    (told F-GIVES (if (and (> id 0) (fits-param? target 0 f) (fits-param? target 1 a) (fits-param? target 2 b) (fits-param? target 3 c) (fits-param? target 4 d) (fits-param? target 5 e) (fits-param? target 6 g))
      (let (k (facts-say F-ENDS-WITH (val target) (val 0)))
        (if (= k 0) (val (call id f a b c d e g)) (toward-end (| id (<< target 16) (<< k 32)) f a b c d e g)))
      (val (call target f a b c d e g))) (val target))))
;; ID: its code for all numbers, the function << 16, the argument << 32.
(room CAME-NEAR 8)          ; counts that (lua/compiler.qc)
(def (toward-end id (f val) (a val) (b val) (c val) (d val) (e val) (g val)) val
  (let (k (>> id 32) at (+ (<< (& (>> id 16) 0xffff) 3) k) x (kth k a b c d e g) known (facts-say F-NUMBERED (val at) x))
    (if (> known 0) (val (call known f a b c d e g))
      (let (near (val (facts-say F-NEAR-END (val at) x)) v (if (= near (val 0)) 0 (facts-say F-NUMBERED (val at) near)))
        (if (and (> v 0) (= x near)) (val (call v f a b c d e g))
          (do (if (and (= v 0) (!= near (val 0)) (= x near)) (call (load8 CAME-NEAR 0) (>> at 3))) (val (call (& id 0xffff) f a b c d e g))))))))
(late (enters (f val) (a val) (b val) (c val) (d val) (e val) (g val)) val
  (let (n (number-of f) body (fn n) version (facts-say F-VERSION (val 0) (val 0)))
    (if (facts-say F-WALKS (val 0) (val 0)) (if (walks? body) (walked-rows f a body c d e g b) (and (= (fn-code body) (load8 ENTER-CODE 0)) (only-counts? body)) (walk-frame (steps-of body) (frame-begun (vals) f a b c d e g) body) (enters-other f a b c d e g n))
      (!= version -1) (direct-call version f a b c d e g)
      (let (seen (facts-say F-CALLEE f (val 0)) other (facts-say F-CALLEE f (val 1))
            third (facts-say F-CALLEE f (val 4)) fourth (facts-say F-CALLEE f (val 5))
            exact (= (facts-say F-CLASSED (val 0) (val 0)) 0))
        (if (= n seen) (direct-call seen f a b c d e g)
          (and (!= other -1) (or (and exact (= third -1)) (= n other))) (direct-call other f a b c d e g)
          (and (!= third -1) (or (and exact (= fourth -1)) (= n third))) (direct-call third f a b c d e g)
          (and (!= fourth -1) (or exact (= n fourth))) (direct-call fourth f a b c d e g)
          (!= seen -1) (enters-other f a b c d e g n)
          ;; None of the functions that it can be takes more than so many values, F among them.
          (case (facts-say F-CALLEE f (val 2)) 1 (val (call n f)) 2 (val (call n f a)) 3 (val (call n f a b)) 4 (val (call n f a b c)) 5 (val (call n f a b c d))
            (direct-call n f a b c d e g)))))))
(rare (enters-other (f val) (a val) (b val) (c val) (d val) (e val) (g val) n) val (val (call n f a b c d e g)))
(def (lua-function? (v val)) (is-function (kind-of v)))
;; the door from machine code into the interpreter: the code of each Lua function that has none of its own yet. What a build may do is counted here: it
;; keeps the rows, so no function has lua-walk then and every call comes through this door.
(use "lua/heat.qc")
(def (lua-enter (f val) (a val) (b val) (c val) (d val) (e val) (g val)) val
  (let (n (number-of f) body (fn n) steps (step-word body))
    (counted)
    (if (only-counts? body) (walk-frame (steps-of body) (frame-begun (vals) f a b c d e g) body)
      (do
        (if (< steps 0) (store8 (- (fn-rows body) 8) 0 (+ steps ONE-ENTRY))
            (or (not steps) (& steps 1))
          (let (fast (and (<= steps 1) (let (bytes (* ROW (fn-count body)))
                  (or (>= (* 3 bytes) WORK-PAD) (<= bytes (& (- 0 (row-room 0)) (- PAGE 1)))))))
            (steps-made body fast (steps-of body))
            (if (and (not fast) (not (keeps-rows)))
              (do (store8 WALK-CODE 0 (code-of lua-walk)) (store8 body 24 (load8 WALK-CODE 0))))))
        (let (j (load8 JIT 0))
          (if (and j (indexed-function? n) (call j n f a b c d e g))
            (val (call (alias-of n) f a b c d e g))
            (walked-with f a b c d e g body)))))))
(apart (first-enter (f val) (a val) (b val) (c val) (d val) (e val) (g val)) val   ; of one whose body waits (js/unread.qc)
  (do (if JS (read-now (number-of f))) (notes-of f) (val (call (number-of f) f a b c d e g))))
;; Code that is replaced sends its callers on to this: they gave only the K values that it takes.
(def (few-given k (f val) (a val) (b val) (c val) (d val) (e val) (g val)) val
  (val (call (number-of f) f (if (> k 1) a (val 0)) (if (> k 2) b (val 0)) (if (> k 3) c (val 0)) (if (> k 4) d (val 0)) (if (> k 5) e (val 0)) (if (> k 6) g (val 0)))))
(family FEW-GIVEN few-given 8)
;; The same where nothing is compiled while the program runs.
(def (lua-walk (f val) (a val) (b val) (c val) (d val) (e val) (g val)) val (walked-with f a b c d e g (fn (number-of f))))

(rare (no-function (f val)) val (if JS (complain (framed "" (js-text f 0) " is not a function")) (blames "attempt to call a " f " value" UNNAMED)))
;; ROW calls F, which is no function: that is wrong unless its metatable says what to do.
(rare (none-called (f val) row) val (do (if (or (= f 0) (= (meta-method f "__call") 0)) (do (at-row! row) (blames "attempt to call a " f " value" CALLED))) (val 0)))
(rare (listed-1 (f val) (a val)) val (list-args f (list-1 a)))
(rare (listed-2 (f val) (a val) (b val)) val (list-args f (list-2 a b)))
(rare (listed-3 (f val) (a val) (b val) (c val)) val (list-args f (list-3 a b c)))
(rare (listed-4 (f val) (a val) (b val) (c val) (d val)) val (list-args f (given-list 4 a b c d 0 0)))
(rare (listed-0 (f val)) val (list-args f (lua-nothing)))
(rare (listed-5 (f val) (a val) (b val) (c val) (d val) (e val)) val (list-args f (given-list 5 a b c d e 0)))
(rare (listed-6 (f val) (a val) (b val) (c val) (d val) (e val) (g val)) val (list-args f (given-list 6 a b c d e g)))
(rare (one-other-0 (f val)) val (lua-first (if (= f 0) (no-function f) (listed-0 f))))
(rare (one-other-1 (f val) (a val)) val (lua-first (if (= f 0) (no-function f) (listed-1 f a))))
;; A statement that calls nobody knows whom: all such share the questions which kind of function it is.
(rare (statement-2 (f val) (a val) (b val)) val (if (and (= (kind-of f) K-FN) (= (number-of f) js-re-exec)) (js-re-test f a b) (lua-one-2 f a b)))
(rare (one-other-2 (f val) (a val) (b val)) val (if (and JS (= (kind-of f) K-LISTED) (= (number-of f) js-push)) (js-push-on f a b) (lua-first (if (= f 0) (no-function f) (listed-2 f a b)))))
(rare (one-other-3 (f val) (a val) (b val) (c val)) val (lua-first (if (= f 0) (no-function f) (listed-3 f a b c))))
(rare (one-other-4 (f val) (a val) (b val) (c val) (d val)) val (lua-first (if (= f 0) (no-function f) (listed-4 f a b c d))))
(rare (one-other-5 (f val) (a val) (b val) (c val) (d val) (e val)) val (lua-first (if (= f 0) (no-function f) (listed-5 f a b c d e))))
(rare (one-other-6 (f val) (a val) (b val) (c val) (d val) (e val) (g val)) val (lua-first (if (= f 0) (no-function f) (listed-6 f a b c d e g))))
(def (words-given (f val) (l val)) val (enters f (lua-pick l 0) (lua-pick l 1) (lua-pick l 2) (lua-pick l 3) (lua-pick l 4) (lua-pick l 5)))
;; Never opened in a finished program: what is known of the list's values stays with the call.
(rare (list-args (f val) (l val)) val
  (case (kind-of f)
    K-LISTED (enters f l 0 0 0 0 0)
    K-FN (words-given f l)
    (let (m (meta-method f "__call"))
      (if (= m 0) (no-function f)
        (list-args m (list-with (list-1 f) l))))))

;; Only `debug.setmetatable` gives these values metatables, one for each kind.
(def (basic-kind (v val)) (if (= v 0) 1 (= (tag-of v) T-BOOL) 2 (number? v) 3 (lua-function? v) 4 5))
(rare (meta-of-basic (v val)) val (let (all (loadv ROOTS R-BASIC)) (if (= all 0) all (raw-get all (int-word (basic-kind v))))))
(def (basic-meta (v val)) val (if (block-on B-BASIC) (meta-of-basic v) (val 0)))
;; Each root is read by its own row: a finished program keeps those that its rows name.
(def (js-plain-proto (v val)) val (if (number? v) (loadv ROOTS R-NUMBERS) (= (tag-of v) T-BOOL) (loadv ROOTS R-BOOLS) (big? v) (loadv ROOTS R-BIGS) (loadv ROOTS R-STRINGS)))
(def (meta (v val)) val (if (and (not JS) (number? v)) (basic-meta v) JS (if (or (js-nullish? v) (table? v)) (val 0) (js-plain-proto v)) (= (kind-of v) K-TABLE) (meta-in v) (= (kind-of v) K-STR) (loadv ROOTS R-STRINGS) (basic-meta v)))
;; QC texts are padded to a whole word. Probe before allocating, just as for source names.
(closed (name-of t) val (let (p (+ t 8) n (load8 t 0)) (identifier p n 1 (+ p (align8 n)))))
;; Is that the name, which may not be 0? Names are texts padded with zeros, so their words say it, and nothing is looked up.
(def (name-is? (x val) t)
  (let (n (load8 t 0)) (and (= (load8 x BYTES) (load8 t 8)) (= (str-len x) n) (or (<= n 8) (= (load8 x (+ BYTES 8)) (load8 t 16))))))
;; To look under that name any string will do. Facts may know already which one the program has.
(def (name-like t) val (let (k (facts-say F-NAME (val t) (val t))) (if (= k -1) (str-text t) (val k))))
(closed (named (x val)) val (intern-name x 1))
(rare (add-name (x val)) val
  (let (x (lasting x) l (loadv ROOTS R-NAMES) n (keys-count l)
        l (if (= n (block-room (keys-of l))) (layout-copy l n (* 2 n) 1) l))
    (store8 ROOTS R-NAMES l) (key-put l n x) (store4 l 8 (+ n 1)) (if (not JS) (if (collector-named x) (files-die x))) x))
;; Only in a program that asks for it is a file closed when it dies. X is the name `__gc`.
(def (files-die (x val)) (let (m (loadv ROOTS R-FILES)) (if (= m 0) 0 (do (raw-set m x (raw-get m (name-of "__close"))) 0))))
(def (meta-method (v val) t) val (let (m (if JS (val 0) (meta v))) (if (= m 0) m (under m (name-like t)))))   ; JavaScript has no such methods
(def (method-named (v val) (k val)) val (let (m (if JS (val 0) (meta v))) (if (= m 0) m (under m k))))
(def (either-method (a val) (b val) t) val (let (m (meta-method a t)) (if (= m 0) (meta-method b t) m)))

;; ARITHMETIC. Small whole numbers and floats go first, all else through `arith`.
;; Open: every operation of a program knows K, and only a name that is known finds the method there (`name-like`).
(def (op-name k)
  (case k A-ADD "__add" A-SUB "__sub" A-MUL "__mul" A-MOD "__mod" A-IDIV "__idiv" A-DIV "__div" A-POW "__pow"
    A-BAND "__band" A-BOR "__bor" A-BXOR "__bxor" A-SHL "__shl" A-SHR "__shr" A-UNM "__unm" "__bnot"))
(closed (op-verb k) val (let (m (str-text (op-name k))) (str-part m 2 (- (str-len m) 2))))
(def (power-of-two? b) (and (> b 0) (= (& b (- b 1)) 0)))
;; Both round down. By a number above 0 nothing is asked about the numbers, as that would be a guess each time: with s the sign of a, 0 or -1, a ^ s is a or -1 - a,
;; which is never below 0, and so are its quotient and its rest.
(def (mod-of a b)
  (if (power-of-two? b) (& a (- b 1))
    (> b 0) (let (s (>>> a 63)) (+ (^ (% (^ a s) b) s) (& b s)))
    (let (r (% a b)) (if (> r 0) (+ r b) r))))
(def (idiv-of a b)
  (if (power-of-two? b) (>>> a (ctz b))
    (> b 0) (let (s (>>> a 63)) (^ (/ (^ a s) b) s))
    (let (q (/ a b)) (if (and (!= (* q b) a) (> a 0)) (- q 1) q))))
(def (shifted a n) (if (<= n -64) 0 (< n 0) (>> a (- 0 n)) (< n 64) (<< a n) 0))
;; Where a sum goes into the next one a few rounds make it longer than any word. One of two such has to fit; what is added to one that is short gets there too late to matter.
(def (js-long-sum k a b) val
  (let (r (int-op k a b)) (if (small? (int-word r)) (int-word r) (num-val (num-op k (float a) (float b))))))
(def (arithmetic k (a val) (b val)) val
  (if (and JS (or (= k A-MUL) (= k A-UNM)) (ints? a b)) (js-times 1 (int-of a) (if (= k A-MUL) (int-of b) -1))
    (and JS (ints? a b) (= (facts-say F-LONG a b) 1)) (js-long-sum k (int-of a) (int-of b))
    (ints? a b) (int-val (int-op k (int-of a) (int-of b)))
    (and (not JS) (unseen? a b)) (let (x (num-op k (num-of a) (num-of b))) (if (f<= x x) (num-val x) (arith-here k a b)))
    (or JS (and (float? a) (float? b))) (num-val (num-op k (as-float a) (as-float b)))
    (arith-here k a b)))
(def (bitwise k (a val) (b val)) val
  (if JS (js-bits k a b) (ints? a b) (int-val (bits-op k (int-of a) (int-of b))) (arith-here k a b)))
(def (arith-here k (a val) (b val)) val (arith k a b (this-row)))
(ahead (arith k (a val) (b val) row) val
  (let (bits (or (u< (- k A-BAND) 5) (= k A-BNOT)) x (if (and bits (str? a)) 0 (as-number a)) y (if (and bits (str? b)) 0 (as-number b)))
    (if (or (= x 0) (= y 0)) (do (from-row! row) (arith-meta k a b x bits))
      bits (do (from-row! row) (int-val (bits-op k (as-int x 0) (as-int y 1))))
      (and (!= k A-DIV) (!= k A-POW) (not (float? x)) (not (float? y))) (int-val (int-op k (int-of x) (int-of y)))
      (num-val (num-op k (to-num x) (to-num y))))))
(def (bits-op k a b) (case k A-BAND (& a b) A-BOR (| a b) A-BXOR (^ a b) A-SHL (shifted a b) A-SHR (shifted a (- 0 b)) (^ a -1)))
(def (int-op k a b)
  (case k A-ADD (+ a b) A-SUB (- a b) A-MUL (* a b) A-UNM (- 0 a)
    (if (= b 0) (int (misdone (if (= k A-MOD) "attempt to perform 'n%0'" "attempt to divide by zero")))
      (= b -1) (if (= k A-MOD) 0 (- 0 a))
      (= k A-MOD) (mod-of a b)
      (idiv-of a b))))
(def (num-op k (a num) (b num)) num
  (case k A-ADD (f+ a b) A-SUB (f- a b) A-MUL (f* a b) A-MOD (float-mod a b) A-IDIV (floor (f/ a b)) A-DIV (f/ a b) A-POW (power-of a b) (fneg a)))
(closed (float-mod (a num) (b num)) num
  (let (r (rest-of a b)) (if (and (not (f= r 0.0)) (!= (f< r 0.0) (f< b 0.0))) (f+ r b) r)))
(def (rest-of (a num) (b num)) num
  (if (or (not (f= b b)) (f= b 0.0) (odd-num a)) (num F-NAN)
    (odd-num b) a
    (let (x (magnitude a) y (magnitude b))
      (if (f< x y) a
        (and (f< x (num 0x4330000000000000)) (f= x (floor x)) (f= y (floor y)))
          (let (r (f- x (f* y (floor (f/ x y)))) r (if (f< r 0.0) (f+ r y) r))
            (if (< (int a) 0) (fneg r) r))
        (and (= (& (int b) 0xfffffffffffff) 0) (> (int y) 0x000fffffffffffff))
          (let (q (f/ x y)
                r (if (f<= (num 0x4330000000000000) q) 0.0 (f- x (f* y (floor q)))))
            (if (< (int a) 0) (fneg r) r))
        (float-rest a b)))))
;; exact, as C's fmod: takes off the largest b * 2^n that fits, again and again
(rare (float-rest (a num) (b num)) num
  (let (minus (f< a 0.0) x (magnitude a) y (magnitude b)
        r (rec go (x x)
            (if (f< x y) x
              (go (f- x (rec big (n (- (& (>> (int x) 52) 2047) (& (>> (int y) 52) 2047))) (let (z (f* y (two-to n))) (if (f<= z x) z (big (- n 1))))))))))
    (if (or minus (and (f= r 0.0) (< (int a) 0))) (fneg r) r)))
(closed (two-to n) num (if (> n 1023) (f* (num (<< 2046 52)) (two-to (- n 1023))) (< n -1022) (f* (num (<< 1 52)) (two-to (+ n 1022))) (num (<< (+ n 1023) 52))))
(def (magnitude (x num)) num (num (& (int x) HIGHEST)))
;; POWERS, EXPONENTIAL AND LOGARITHM after fdlibm (Sun Microsystems 1993, free to use with this notice): less than one unit in the last place off. Every operation
;; stands where it stands there, as its order decides the last digit.
(def (head-of-num (x num)) num (num (& (int x) 0xffffffff00000000)))
(closed (power-of (a num) (b num)) num
  (let (n (trunc b) whole (f= (floor b) b))
    (if (and whole (u< n 65)) (if (= n 2) (f* a a)
                                  (not (or (< n 2) (f= a (floor a)))) (power-near a b)      ; only what is whole all the way is exact in steps
                                  (let (x (power-by-steps a n)) (if (or (< n 2) (f< (magnitude x) (num 0x4340000000000000))) x (power-near a b))))
      (f= b -1.0) (f/ 1.0 a)
      (and (f= b 0.5) (f< 0.0 a)) (fsqrt a)
      (not (f= a a)) a
      (not (f= b b)) b
      (odd-num b) (let (m (magnitude a)) (if (f= m 1.0) (if JS (num F-NAN) 1.0) (= (f< 1.0 m) (f< 0.0 b)) (num F-INF) 0.0))
      (< (int a) 0) (let (x (power-of (magnitude a) b)) (if whole (if (odd-whole? b) (fneg x) x) (or (f= a 0.0) (odd-num a)) x (num F-NAN)))
      (or (f= a 0.0) (odd-num a)) (if (= (f= a 0.0) (f< 0.0 b)) 0.0 (num F-INF))
      (f= a 1.0) a
      (power-near a b))))
(def (odd-whole? (b num)) (and (f< (magnitude b) (num 0x4340000000000000)) (& (trunc b) 1)))
(def (power-by-steps (a num) n) num (rec go (n n x a r 1.0) (if (= n 0) r (go (>> n 1) (f* x x) (if (& n 1) (f* r x) r)))))
;; |a| ^ b with the sign of a if b is odd. The logarithm to the base 2 in two parts, times b, then 2 to the power of it.
(closed (power-near (a num) (b num)) num
  (let (x (magnitude a) tiny (< (int x) (<< 1 52)) x (if tiny (f* x (num 0x4350000000000000)) x) bits (int x) j (& (>> bits 32) 0xfffff) k (and (> j 0x3988e) (< j 0xbb67a)) up (>= j 0xbb67a)
        n (+ (- (>> bits 52) 1023) up (if tiny -54 0)) m (num (| (& bits (- (<< 1 52) 1)) (<< (- 1023 up) 52))) base (if k 1.5 1.0)
        u (f- m base) v (f/ 1.0 (f+ m base)) q (f* u v) qh (head-of-num q)
        th (num (<< (+ (| (>> (>> (int m) 32) 1) 0x20000000) 0x80000 (<< k 18)) 32)) tl (f- m (f- th base)) ql (f* v (f- (f- u (f* qh th)) (f* qh tl)))
        z (f* q q) r (f+ (f* (f* z z) (f+ (num 0x3fe3333333333303) (f* z (f+ (num 0x3fdb6db6db6fabff) (f* z (f+ (num 0x3fd55555518f264d) (f* z (f+ (num 0x3fd17460a91d4101) (f* z (f+ (num 0x3fcd864a93c9db65) (f* z (num 0x3fca7e284a454eef)))))))))))) (f* ql (f+ qh q))) z (f* qh qh) th (head-of-num (f+ (f+ 3.0 z) r)) tl (f- r (f- (f- th 3.0) z))
        u (f* qh th) v (f+ (f* ql th) (f* tl q)) ph (head-of-num (f+ u v)) pl (f- v (f- ph u))
        zh (f* (num 0x3feec709e0000000) ph) zl (f+ (f+ (f* (num 0xbe3e2fe0145b01f5) ph) (f* pl (num 0x3feec709dc3a03fd))) (if k (num 0x3e4cfdeb43cfd006) 0.0)) more (if k (num 0x3fe2b80340000000) 0.0) e (float n)
        t1 (head-of-num (f+ (f+ (f+ zh zl) more) e)) t2 (f- zl (f- (f- (f- t1 e) more) zh))
        bh (head-of-num b) pl (f+ (f* (f- b bh) t1) (f* b t2)) ph (f* bh t1) z (f+ pl ph)
        r (if (f<= 1024.0 z) (if (or (f< 1024.0 z) (f< (f- z ph) (f+ pl (num 0x3c971547652b82fe)))) (num F-INF) (two-power ph pl z))
              (f<= z -1075.0) (if (or (f< z -1075.0) (f<= pl (f- z ph))) 0.0 (two-power ph pl z))
              (two-power ph pl z)))
    (if (and (< (int a) 0) (odd-whole? b)) (fneg r) r)))
(def (two-power (h num) (l num) (z num)) num
  (let (n (if (f< (magnitude z) 0.5) 0 (f< z 0.0) (- 0 (trunc (floor (f- 0.5 z)))) (trunc (floor (f+ z 0.5)))) h (f- h (float n)) t (head-of-num (f+ l h)) u (f* t (num 0x3fe62e4300000000)) v (f+ (f* (f- l (f- t h)) (num 0x3fe62e42fefa39ef)) (f* t (num 0xbe205c610ca86c39)))
        z (f+ u v) w (f- v (f- z u)) t (f* z z) c (f- z (f* t (f+ (num 0x3fc555555555553e) (f* t (f+ (num 0xbf66c16c16bebd93) (f* t (f+ (num 0x3f11566aaf25de2c) (f* t (f+ (num 0xbebbbd41c5d26bf1) (f* t (num 0x3e66376972bea4d0))))))))))) r (f- (f/ (f* z c) (f- c 2.0)) (f+ w (f* z w)))
        s (f+ 1.0 z) y (f+ s (f- (f+ (f- 1.0 s) z) r)))
    (if (> n 1023) (f* (f* y 2.0) (two-to (- n 1))) (f* y (two-to n)))))
(closed (log-of (x num)) num
  (if (odd-num x) x
    (let (tiny (< (int x) (<< 1 52)) x (if tiny (f* x (num 0x4350000000000000)) x) bits (int x) h (& (>> bits 32) 0xfffff) up (>> (+ h 0x95f64) 20)
          e (float (+ (- (>> bits 52) 1023) up (if tiny -54 0))) f (f- (num (| (& bits (- (<< 1 52) 1)) (<< (- 1023 up) 52))) 1.0))
      (if (< (& (+ h 2) 0xfffff) 3)
        (let (r (f* (f* f f) (f- 0.5 (f* (num 0x3fd5555555555555) f)))) (if (f= e 0.0) (f- f r) (f- (f* e (num 0x3fe62e42fee00000)) (f- (f- r (f* e (num 0x3dea39ef35793c76))) f))))
        (let (s (f/ f (f+ 2.0 f)) z (f* s s) w (f* z z) r (f+ (f* z (f+ (num 0x3fe5555555555593) (f* w (f+ (num 0x3fd2492494229359) (f* w (f+ (num 0x3fc7466496cb03de) (f* w (num 0x3fc2f112df3e5244)))))))) (f* w (f+ (num 0x3fd999999997fa04) (f* w (f+ (num 0x3fcc71c51d8e78af) (f* w (num 0x3fc39a09d078c69f))))))))
          (if (> (| (- h 0x6147a) (- 0x6b851 h)) 0)
            (let (half (f* (f* 0.5 f) f)) (if (f= e 0.0) (f- f (f- half (f* s (f+ half r)))) (f- (f* e (num 0x3fe62e42fee00000)) (f- (f- half (f+ (f* s (f+ half r)) (f* e (num 0x3dea39ef35793c76)))) f))))
            (if (f= e 0.0) (f- f (f* s (f- f r))) (f- (f* e (num 0x3fe62e42fee00000)) (f- (f- (f* s (f- f r)) (f* e (num 0x3dea39ef35793c76))) f)))))))))
(closed (exp-of (x num)) num
  (if (f< (num 0x40862e42fefa39ef) x) (num F-INF) (f< x (num 0xc0874910d52d3051)) 0.0 (or (not (f= x x)) (f= x 0.0)) (f+ x 1.0) (f= x 1.0) (num 0x4005bf0a8b145769)
    (let (size (magnitude x) n (if (f<= size (num 0x3fd62e42fefa39ef)) 0 (f< size (num 0x3ff0a2b23f3bab73)) (if (f< x 0.0) -1 1) (trunc (f+ (f* x (num 0x3ff71547652b82fe)) (if (f< x 0.0) -0.5 0.5))))
          h (f- x (f* (float n) (num 0x3fe62e42fee00000))) l (f* (float n) (num 0x3dea39ef35793c76)) x (f- h l) t (f* x x) c (f- x (f* t (f+ (num 0x3fc555555555553e) (f* t (f+ (num 0xbf66c16c16bebd93) (f* t (f+ (num 0x3f11566aaf25de2c) (f* t (f+ (num 0xbebbbd41c5d26bf1) (f* t (num 0x3e66376972bea4d0))))))))))))
      (if (= n 0) (f- 1.0 (f- (f/ (f* x c) (f- c 2.0)) x)) (f* (f- 1.0 (f- (f- l (f/ (f* x c) (f- 2.0 c))) h)) (two-to n))))))

;; a number, or a string that reads like one; else nil
;; A number goes through its form, which costs nothing: so whoever gets it knows that it is one, even where nothing else is known of it.
(def (as-number (v val)) val (if (int? v) (int-val (int-of v)) (float? v) (num-val (num-of v)) (boxed? v) v (str? v) (text-number v) (val 0)))
(rare (text-number (s val)) val
  (let (n (str-len s) b (+ (int s) BYTES) from (rec go (i 0) (if (and (< i n) (white (str-byte s i))) (go (+ i 1)) i))
        to (rec go (i n) (if (and (> i from) (white (str-byte s (- i 1)))) (go (- i 1)) i)))
    (if (= to from) (val 0) (number-in (+ b from) (+ b to)))))
(def (white c) (or (= c 32) (u< (- c 9) 5)))
;; A fraction as a word if it is whole and short enough for one, in JavaScript not if it is -0.
(def (short-form (x num)) val
  (if JS (let (n (trunc x)) (if (and (small? (int-word n)) (f= (float n) x) (not (= (int x) LOWEST))) (int-word n) (num-val x)))
    (let (v (num-val x) w (whole-of v)) (if (= w 0) v w))))
;; Both conversions must agree. Truncation can saturate at HIGHEST, which rounds up to 2^63 as a float.
(def (same-integer (x num) n) (and (= (trunc x) n) (!= n HIGHEST) (f= (float n) x)))
(ahead (whole-of (v val)) val
  (if (whole? v) v
    (float? v) (let (x (num-of v) n (trunc x)) (if (same-integer x n) (whole-val n) (val 0)))
    (val 0)))
(def (as-int (v val) other) (let (w (whole-of v)) (if (= w 0) (int (no-whole other)) (int-of w))))
(rare (no-whole other) val (misfit "number" (if JS (str-text "") (operand-name other)) " has no integer representation"))
(rare (arith-fails k (a val) (b val) (x val) bits) val
  (if bits (blames "attempt to perform bitwise operation on a " (if (number? a) b a) " value" (number? a))
    (or (str? a) (str? b))  ; a string that is no number: lua's string metamethods say which operation and both types
      (complain (str-join (framed "attempt to " (op-verb k) " a '") (str-join (type-name a) (framed "' with a '" (type-name b) "'"))))
    (blames "attempt to perform arithmetic on a " (if (= x 0) a b) " value" (!= x 0))))
;; Not `rare`: facts that no table has a method for this leave only the error, so what an operation gives stays known to be a number.
(rare (meta-call-2 (m val) (a val) (b val)) val (lua-first (lua-call-2 m a b)))
;; Open: closed, nobody would know any more that adding two numbers gives a number.
(def (arith-meta k (a val) (b val) (x val) bits) val
  (let (m (either-method a b (op-name k)))
    (if (!= m 0) (meta-call-2 m a b) (arith-fails k a b x bits))))

;; COMPARING
;; Arithmetic makes no other words that are no number than these two.
(def (nan-word? (a val)) (= (<< (int a) 1) 0xfff2000000000000))
(def (raw-equal (a val) (b val))
  (if (= a b) (not (nan-word? a))
    (and (str? b) (str? a)) (str-same a b)
    (and (number? a) (number? b))
      (if (float? a) (if (float? b) (f= (num-of a) (num-of b)) (small? b) (f= (num-of a) (float (int48 b))) (same-integer (num-of a) (int-of b)))
        (float? b) (if (small? a) (f= (float (int48 a)) (num-of b)) (same-integer (num-of b) (int-of a)))
        (= (int-of a) (int-of b)))
    (and (big? a) (big? b)) (big-alike? a b)
    0))
(rare (less-fails (a val) (b val)) val
  (let (s (kind-name a) t (kind-name b))
    (if (str-same s t) (misfit "attempt to compare two " s " values") (misfit "attempt to compare " (str-join s (str-join (str-text " with ") t)) ""))))
;; In JS what is no number is NaN: never less.
(quiet (less-mixed (a val) (b val) or-same) (if JS (let (x (js-float a) y (js-float b)) (if or-same (f<= x y) (f< x y))) 0))
(def (less-text (a val) (b val) or-same) (if or-same (not (str-less b a)) (str-less a b)))
;; An object is asked first, in a way of its own: that may call the program, which the way of numbers must not seem to do. It doesn't come back to
;; lua-lt: what calls itself is never opened.
(rare (less-asked (a val) (b val) or-same)
  (if (not JS) 0 (or (js-object? a) (js-object? b)) (let (x (js-plain a) y (js-plain b)) (if (and (str? x) (str? y)) (less-text x y or-same) (less-mixed x y or-same)))
    (less-mixed a b or-same)))
(def (less (a val) (b val) name)
  (let (or-same (= (load1 name 11) 'e'))
    (if (and (number? a) (number? b))
        (if (float? b) (int-num (int-of a) (num-of b) or-same) (float? a) (num-int (num-of a) (int-of b) or-same)
          or-same (<= (int-of a) (int-of b)) (< (int-of a) (int-of b)))
      (and (str? a) (str? b)) (less-text a b or-same)
      (and JS (or (= a 0) (= b 0))) 0
      (and JS (big-among? a b)) (js-big-less a b or-same)
      JS (if (js-no-objects? a b) (less-mixed a b or-same) (less-asked a b or-same))
      (let (m (either-method a b name))
        (if (!= m 0) (lua-truth (meta-call-2 m a b))
          (int (less-fails a b)))))))
;; i < x, i <= x
(closed (int-num i (x num) or-same)
  (if (or JS (u< (+ i HALF) (* 2 HALF))) (if or-same (f<= (float i) x) (f< (float i) x))
    (if (not (f= x x)) 0 (f<= (num 0x43e0000000000000) x) 1 (f< x (num 0xc3e0000000000000)) 0
      or-same (<= i (trunc (floor x)))
      (< i (let (y (floor x)) (+ (trunc y) (not (f= y x))))))))
(closed (num-int (x num) i or-same)
  (if (or JS (u< (+ i HALF) (* 2 HALF))) (if or-same (f<= x (float i)) (f< x (float i)))
    (if (not (f= x x)) 0 (f<= (num 0x43e0000000000000) x) 0 (f< x (num 0xc3e0000000000000)) 1
      or-same (<= (let (y (floor x)) (+ (trunc y) (not (f= y x)))) i)
      (< (trunc (floor x)) i))))

;; TABLES
(def (key-of (k val)) val (if (float? k) (float-key k) (and JS (if (str? k) (or (digit-text? k) (view? k)) (not (or (int? k) (boxed? k))))) (js-key k) k))
(rare (float-key (k val)) val (let (w (whole-of k)) (if (!= w 0) w JS (named (js-text k 0)) k)))
;; An empty first bucket rules out the string, even when a metatable supplies the answer.
(def (surely-without? (t val) (k val)) (and (str? k) (not (walked-afar? t)) (not (perhaps-in? (layout-of t) k))))
(def (looked-up (t val) (k val)) val
  (if (surely-without? t k) (val 0)
    (let (key (key-of k)) (if (int? key) (integer-far t key) (slot-get (hash-slot t key))))))
(rare (index-away (t val) (k val)) val (let (v (looked-up t k)) (if v v (index-missed t k))))
;; From table to table, where no fact says how the way goes on. It may lead back to where it was.
(def MOST-TABLES 2000)
(rare (index-chain (t val) (k val)) val
  (rec go (t t n MOST-TABLES)
    (let (v (if (surely-without? t k) (val 0) (looked-up t k)))
      (if v v (and JS (hidden-at? t k)) v
        (let (h (index-of-meta (meta-of t)))
          (if (= h 0) h (not (table? h)) (index-with t k h) (= n 0) (misdone "'__index' chain too long; possible loop") (go h (- n 1))))))))
(rare (index-behind-meta (t val) (k val)) val (index-missed t k))   ; as one call, where it costs too much to open it
;; Open: what a method call finds behind the object itself is the most useful fact of a finished program.
(ahead (index-missed (t val) (k val)) val
  (let (row (facts-say F-BEHIND k t) m (if (= row -1) (meta-in t) (val 0)))
      (if (!= row -1)
        ;; All three answers first: what follows the first way is opened before the second way is, and asks for others.
        (let (id (facts-say F-BEHIND (val 0) t) one (facts-say F-BEHIND (val 1) t) other (facts-say F-BEHIND (val 2) t))
          (if id (val (if (= (load2 t 6) id) one other))
            (told F-BEHELD (loadv (+ row (<< (load2 t 6) 3)) 0) t))) (= m 0) (val 0)
        (let (has (facts-say F-HAS-INDEX k t))
          (if (or (= has 0) (and JS (!= (facts-say F-HIDES k t) 0) (hidden-at? t k))) (val 0)
            (= has 2) (index-behind-meta t k)
            (let (one (facts-say F-META-METHOD k m))
              (if (!= one -1) (val one)
                (let (h (if JS m (under m (told 3 (loadv ROOTS R-INDEX) m))))
                  (if (= h 0) h (table? h) (if (= (facts-say F-PLACE k h) -1) (index-chain h k) (lua-index h k)) (index-with t k h))))))))))
;; T has no k: H, the __index of its metatable, says where to go on
(rare (index-with (t val) (k val) (h val)) val (if (lua-function? h) (meta-call-2 h t k) (lua-index h k)))
(rare (no-index (t val) other) val (blames "attempt to index a " t " value" other))
;; Nothing has a field K: that is wrong, and JavaScript says what it was for.
(rare (no-field (t val) (k val) writes) val
  (if JS (complain (str-join (framed (if writes "Cannot set properties of " "Cannot read properties of ") (js-text t 0) (if writes " (setting '" " (reading '")) (str-join (js-text k 1) (str-text "')")))) (no-index t 0)))
;; What is no table: nil fails at once, so what comes behind knows that t was none.
;; Facts may know that it is a text or a function, and what it has under k.
(closed (beyond-index (t val) (k val)) val
  (if (and (no-base? t) (or JS (not (block-on B-BASIC)))) (no-field t k 0)
    (let (one (facts-say F-STR-METHOD k t))
      (if (!= one -1) (val one)
        (and JS (str? t) (str? k))
          (if (= k (js-length)) (int-word (units t))
            (not (digit-text? k))
              (let (v (field-get (loadv ROOTS R-STRINGS) k)) (if (!= v 0) v (index-other t k)))
            (index-other t k))
        (index-other t k)))))
(rare (index-other (t val) (k val)) val
  (if (and JS (lua-function? t)) (lua-index (js-home t) k)
    (and JS (str? t) (or (int? k) (= k (js-length)))) (if (not (int? k)) (int-word (units t)) (u< (int-of k) (units t)) (unit-text (unit-in t (int-of k))) (val 0))
    (and JS (str? t) (if (str? k) (digit-text? k) (and (float? k) (int? (key-of k))))) (index-other t (if (str? k) (js-key k) (key-of k)))
    (and JS (= (raw-kind t) K-MADE)) (val 0)   ; what WebAssembly made shows nothing of itself
    (let (h (index-of-meta (meta t))) (if h (index-with t k h) (no-index t 0)))))
(def (set-index-named (t val) (k val) (w val) known) val
  (if (as-number? known) (do (number-put t known w) w)
    (let (v (at-hand w))
      (do (if (and (> known 0) (or JS (= (facts-say F-EQ-OR-META k t) 0) (no-meta? t) (loadv (slot-at t known) 0)))
            (put-slot t known v)
            (set-field t k v))
          v))))
;; Element I isn't there, or there is no room. Only the metatable of a table that is watched has a say.
(rare (set-beyond (t val) i (k val) (v val))
  (if (list-says? t WATCHED) (do (set-field t k v) 0) (list-beyond t i k v)))
(rare (set-field (t val) (k val) (v val)) val
  (let (key (key-of k) slot (if (int? key) 0 (field-slot t key)))
    (if (keeps-own? t key slot) (raw-put t key v slot) (set-further t k v))))
;; Name or number k goes into t itself: something stands there, or no metatable asks for it.
(def (keeps-own? (t val) (k val) slot)
  (if (and slot (load8 slot 0)) 1
    (let (m (meta-of t))
      (or (no-newindex? m) (and (int? k) (!= (integer-far t k) 0)) (= (field-get m (loadv ROOTS R-NEWINDEX)) 0)))))
;; whatever its metatable says; SLOT: where name k stands in it, or 0
(def (raw-put (t val) (k val) (v val) slot) val
  (if (or (= k 0) (nan-word? k)) (misfit "table index is " (str-text (if (= k 0) "nil" "NaN")) "")
    (do (if (and (not JS) slot (= k (loadv ROOTS R-INDEX)) (load8 slot 0)) (index-changed))
        ;; A JS array gets longer with its list.
        (if (int? k) (let (t (for-list t) list (list-of t)) (set-in t k v list (load4 list 8) (not JS))) (field-set t k v slot))
        (if (and (not JS) (= k (loadv ROOTS R-NEWINDEX))) (newindex-comes t)) v)))
(rare (set-further (t val) (k val) (v val)) val
  (if JS (if (lua-function? t) (let (key (key-of k)) (if (not (js-fixed-length? t key)) (raw-set (js-home t) key v)) v) (js-nullish? t) (no-field t k 1) v)   ; who isn't strict writes to a text for nothing
    (rec go (t t n MOST-TABLES)
      (let (m (meta t) h (if (= m 0) m (field-get m (loadv ROOTS R-NEWINDEX))))
        (if (= h 0) (no-index t (if (= n MOST-TABLES) 0 UNNAMED))
          (lua-function? h) (do (lua-call-3 h t k v) v)
          (= n 0) (misdone "'__newindex' chain too long; possible loop")
          (or (not (table? h)) (let (k (key-of k)) (keeps-own? h k (if (int? k) 0 (field-slot h k))))) (lua-set-index h k v)
          (go h (- n 1)))))))
(closed (lua-append (t val) (k val) (l val)) val
  (let (n (count-in l) from (int48 k) had (count-of t) next (and (list? l) (= from (+ had 1)) (not (keys-ahead? (list-of t)))))
    (do
      (if (and next (not (roomy? (list-of t) (+ had n)))) (list-set t (block-grown K-ARRAY t (list-of t) (+ had n 1))))
      (let (list (if next (list-of t) (val 0)))
        (rec go (i 0 fast next)
          (if (< i n)
            (let (v (if fast (list-at l i) (lua-pick l i)))
              (if (and fast (!= v 0)) (do (list-end-in list (+ had i) v) (go (+ i 1) 1))
                (do (raw-set t (int-word (+ from i)) v) (go (+ i 1) 0))))
            l))))))

;; TEXT
(closed (text-of (v val)) val (if (str? v) (flat v) (whole? v) (int-text (int-of v)) (float? v) (num-text (num-of v)) (val 0)))

;; COUNTING LOOPS. First and next return the index or nil. Integer loops stop at the last reachable index before adding.
(def (loop-ints? (a val) (c val)) (and (whole? a) (whole? c)))
(closed (loop-number (v val) text) val
  (let (n (as-number v)) (if (= n 0) (misfit text (kind-name v) ")") n)))
;; a whole initial value and step make a loop of integers (its limit taken as an integer); else all three are floats
(def (lua-for-first (b val) (c val) (a val)) val
  (if (and (int? a) (int? b) (int? c))
    (let (step- (int48 c))
      (if (= step- 0) (fails "'for' step is zero")
        (if (if (> step- 0) (<= (int-of a) (int-of b)) (>= (int-of a) (int-of b))) a (val 0))))
    (for-first-other b c a)))
;; Table t stands where else the step does, which is 1, as is where it begins: this loop puts something under each number from 1 on, and nobody
;; sees t before it ends (`filling-loop`). So its list has
;; all its elements from the start.
(def MOST-FILLED (<< 1 20))
(def (lua-fill (b val) (t val) (v val)) val
  (if (and (int? b) (u< (- (int48 b) 1) MOST-FILLED) (!= v 0) (!= v (int-word 1)))
    (let (n (int48 b) bytes (+ 16 (<< n 3)) l (allocate K-ARRAY 2 bytes bytes))
      (store8 l 8 n)
      (rec go (i 1) (if (<= i n) (do (store8 (+ (int l) (<< i 3)) 8 v) (go (+ i 1)))))
      (if (facts-say F-WALKS (val 0) (val 0))
        (let (f (load8 FUEL 0)) (if (< f -2) (store8 FUEL 0 (min -2 (+ f n))))))
      (list-set t l) (val 0))
    (first-filling b t (int-word 1))))
(def (first-filling (b val) (t val) (a val)) val
  (if (not (int? b)) (for-first-other b (int-word 1) a)
    (let (n (int-of b))
      (if (< n 1) (val 0)
        (> n MOST-FILLED) (fills-far a)
        (let (l (new-list-at HEAP n)) (do (list-set t l) (store4 l 8 n) a))))))
;; Open, not rare: a finished program learns here what its loop counters are (Havlak would execute 65 % more instructions).
(def (for-first-other (b val) (c val) (a val)) val
  (if (loop-ints? a c)
    (let (step- (int-of c))
      (if (= step- 0) (fails "'for' step is zero")
        (let (b (loop-number b "bad 'for' limit (number expected, got ") i (int-of a) up (> step- 0))
          ;; Up needs i <= b, down rejects i < b. They differ for an unordered limit.
          (if (if (float? b) (= (int-num i (num-of b) up) up)
                up (<= i (int-of b)) (>= i (int-of b))) a (val 0)))))
    (let (b (loop-number b "bad 'for' limit (number expected, got ") c (loop-number c "bad 'for' step (number expected, got ") a (loop-number a "bad 'for' initial value (number expected, got "))
      (let (x (to-num a) z (to-num c) y (to-num b))
        (if (f= z 0.0) (fails "'for' step is zero")
          (if (f< 0.0 z) (f< y x) (f< x y)) (val 0) (num-val x))))))
;; The first counter already has the loop type. With unit stride an integer limit is the last counter.
(def (lua-for-last (a val) (c val) (raw val)) val
  (if (and (int? a) (int? raw) (or (= c (int-word 1)) (= c (int-word -1)))) raw
    (float? a) (num-val (to-num (as-number raw)))
    (last-whole a c (as-number raw))))
(def (lua-for-next (last val) (c val) (i val)) val
  ;; A small counter cannot equal a boxed last value. The next counter may still need a box.
  ;; Only two small integers keep all sixteen tag bits set under AND.
  (if (and (small? i) (= (facts-say F-PLAIN i i) -1)) (if (!= i last) (if (small? (val (& (int last) (int c)))) (val (+ (int i) (int48 c))) (for-next-big c i)) (do (seldom i) (val 0)))
    ;; cold only where the test above is asked: compiled code knows its answer, and there this is the way of all rounds
    (do (if (= (facts-say F-PLAIN i i) -1) (seldom i) 0)
      ;; whole first: the first question is what a loop's rounds will wish of the counter
      (if (if (int? i) 0 (float? i))
        (let (z (to-num (as-number c)) x (f+ (num-of i) z) y (num-of last))
          (if (if (f< 0.0 z) (f<= x y) (f<= y x)) (num-val x) (val 0)))
        ;; the same as whether they are equal, but it also says where I ends
        (if (if (> (int-of c) 0) (>= (int-of i) (int-of last)) (<= (int-of i) (int-of last))) (val 0) (int-val (+ (int-of i) (int-of c))))))))

;; one round of a loop over f, s, c
(closed (lua-each (f val) (s val) (c val)) val
  (if (and (= f (loadv ROOTS R-NEXT)) (table? s)) (next-pair s c) (lua-call-2 f s c)))
(closed (next-pair (t val) (k val)) val
  (let (i (place-after t (key-of k)))
    (if (< i 0) (misdone "invalid key to 'next'")
      (let (p (next-place t i)) (if (< p 0) (val 0) (list-2 (place-key t p) (place-value t p)))))))
;; What the loops above use only now and then stands behind them: a step names one of the first operations.
(rare (fills-far (a val)) val a)
(def (limit-of (b val) up)
  (if (whole? b) (int-of b)
    (let (x (num-of b)) (if (f<= (num 0x43e0000000000000) x) HIGHEST (not (f< (num 0xc3e0000000000000) x)) LOWEST up (trunc (floor x)) (- 0 (trunc (floor (f- 0.0 x))))))))
(rare (last-whole (a val) (c val) (b val)) val
  (let (i (int-of a) step- (int-of c) end (limit-of b (> step- 0)))
    (int-val
      (if (or (= step- 1) (= step- -1)) end
        (> step- 0) (+ i (* step- (unsigned-over (- end i) step-)))
        (- i (* (- 0 step-) (unsigned-over (- i end) (- 0 step-))))))))
(closed (unsigned-over n d) (if (>= n 0) (if (< d 0) 0 (/ n d)) (< d 0) (= (u< n d) 0) (let (q (<< (/ (>> n 1) d) 1)) (+ q (= (u< (- n (* q d)) d) 0)))))
(rare (for-next-big (c val) (i val)) val (int-val (+ (int-of i) (int-of c))))

;; TO BE CLOSED. Each variable <close> is on the list R-OPEN from its declaration on, the last one first: header, its depth, its value, the one
;; below. A block closes as many as it opened; pcall and the main program close down to the depth they started with, and pass the error.
(def (open-depth) (let (top (loadv ROOTS R-OPEN)) (if (= top 0) 0 (load8 top 8))))
(closed (closed-one (err val)) val
  (let (top (loadv ROOTS R-OPEN) v (loadv top 16))
    (do (store8 ROOTS R-OPEN (loadv top 24)) (if (lua-truth v) (lua-call-2 (meta-method v "__close") v err)) TRUE)))
;; FINALIZERS are called where a program is about to make something, and never in the middle of what the library or the collector does: what is made then has
;; seen no foreign code, so all that is known of it stays.
(def (finalizers-first) (if (may-finalize?) (if (load8 DUE 0) (due-called))))
(def (may-finalize?) (if JS 0 (block-on B-WEAK) (facts-say F-ASKED (val 1) (val 1)) 0))
(rare (due-called) (finalized))
;; A program that waits for the collector does make V, even if nobody looks at it.
(def (then-made (v val)) val (do (if (may-finalize?) (store8 DUE 16 (int v))) v))
;; A finalizer runs without hooks. Keep changes made by debug.sethook, even when the finalizer raises.
(closed (finalizer-call (h val) (v val)) val
  (let (tell (telling?) mute (and tell (= (told-word T-ASIDE) 0)))
    (do (if mute (do (told-word! T-ASIDE (told-word T-MASK)) (told-word! T-MASK (int-word 0))))
        (if tell (told-word! T-LEFT (int-word BY-COLLECTOR)))
        (let (r (guarded (val 0) (list-2 h v)))
          (do (if mute (hook-over)) r)))))
(closed (finalized)
  (if (and (load8 DUE 0) (not (load8 DUE 8)))
    (do (store8 DUE 8 1)
        (rec go ()
          (let (due (gc-word A-DUE) n (count-of due))
            (if n
              (let (v (at (list-of due) n) h (do (at-set (list-of due) n (val 0)) (store4 (list-of due) 8 (- n 1)) (meta-method v "__gc")))
                (do (if (lua-function? h)
                      (let (r (finalizer-call h v))
                        (if (= (lua-pick r 0) FALSE) (warned (str-join (str-text "error in __gc (") (str-join (shown (lua-pick r 1)) (str-text ")")))))))
                    (go))))))
        (store8 DUE 0 0) (store8 DUE 8 0))))
;; The program ends: all that has one is due, but what the finalizers make from here on isn't. One of them may end the program too: the others come all the same.
(closed (all-finalized)
  (if (and (asks-collector?) (!= (gc-word A-DUE) 0))
    (let (kept (gc-word A-KEPT) n (if (or (= kept 0) (load8 DUE 24)) 0 (count-of kept)))
      (do (store8 DUE 24 1) (store8 DUE 8 0)
          (rec go (i 1) (if (<= i n) (do (list-push (gc-word A-DUE) (at (list-of kept) i)) (go (+ i 1)))))
          (store8 DUE 0 1) (finalized)))))
;; An error while closing takes the place of the one before.
(closed (unwound depth (err val)) val
  (if (or (not (block-on B-CLOSE)) (<= (open-depth) depth)) err
    (let (fr (if (telling?) (told-word T-FRAME) (val 0)) r (catch closed-one err)) (if (telling?) (told-word! T-FRAME fr)) (unwound depth (if (= r TRUE) err (caught-error r))))))
;; The error in R. Where the stack ended there was no room for the handler, so it comes only now; where that happened in the handler, it has no second chance.
(closed (caught-error (r val)) val
  (let (inside (load8 HANDLING 0))
    (do (store8 HANDLING 0 0)
        (if (trapped? r) (val (call (load8 TRAP-ERROR 0) r)) (!= r (loadv ROOTS R-OVERFLOW)) (lua-pick r 1)
          (or inside (load8 NO-ROOM 0)) (str-text IN-HANDLER)
          (let (what (if JS (range-error "Maximum call stack size exceeded") (with-place (lua-pick r 1) 1)))
            (if (= (loadv ROOTS R-HANDLER) 0) what (let (r (do (store8 NO-ROOM 0 1) (catch fail what))) (do (store8 NO-ROOM 0 0) (caught-error r)))))))))
(given TRAP-ERROR 8)   ; what makes an error of a text that was thrown as it is; 0: nobody throws one
(def (trapped? (r val)) (and JS (load8 TRAP-ERROR 0) (= (int r) (load8 TRAPPED 0))))
;; What RUN gives for X, a list, or false and the error.
(def (caught-list run (x val)) val
  (let (top (load8 FRAMES-TOP 0) frames (load8 REF-FRAMES 0) r (catch run x))
    (do (frames-top! top) (ref-frames! frames)
        (if (or (= r (loadv ROOTS R-OVERFLOW)) (trapped? r)) (list-2 (val FALSE) (caught-error r)) r))))
(room NO-ROOM 8)       ; 1 while a handler is told that the stack has ended: it ends only once
(def (handler-set (h val) n) (do (store8 ROOTS R-HANDLER h) (store8 HANDLES 0 (if (= h 0) 0 handled)) (store8 HANDLING 0 n)))
