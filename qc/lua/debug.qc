;; DEBUG: reads what a text that tells has written down (told.qc). Of any other there is nothing to say.
(use "lua/threads.qc")
(use "lua/told.qc")
;; The function F is entered: its frame stands above that of who was there before.
(def (about-of (f val)) val
  (if (or (not (telling?)) (not (lua-function? f)) (< (size-of f) 24)) (val 0)
    (let (d (loadv f (- (size-of f) 8))) (if (and (object-word? d) (= (raw-kind d) K-VALS) (> (size-of d) 16)) d (val 0)))))
;; A list goes into a frame as the object that it is, for the collector.
(def (keep! (fr val) at (v val)) (store8 fr at (if (list? v) (val (& (int v) LOW-48)) v)))
(def (kept (fr val) at) val (let (r (loadv fr at)) (if (= (raw-kind r) K-LIST) (val (| (int r) (<< T-MANY TAG))) r)))
(closed (told-begins (f val) (rest val)) val
  (let (d (about-of f) fr (word-block K-VALS (+ FR-WORDS (about-count d D-SLOTS))))
    (do
      (store8 fr FR-ABOUT d) (store8 fr FR-SELF f) (store8 fr FR-PARENT (told-word T-FRAME)) (store8 fr FR-HOW (told-word T-LEFT)) (store8 fr FR-PLACE (int-word 0))
      (if (!= (int rest) (int f)) (keep! fr FR-REST rest))
      (told-word! T-LEFT 0) (told-word! T-FRAME fr)
      fr)))
;; It is at place P, and about to call CALLED, if that isn't the frame. At the first place its parameters are there: that is when the hook for its call comes.
(closed (tells-place (fr val) (p val) (called val)) val
  (let (old (loadv fr FR-PLACE))
    (do
      (told-word! T-FRAME fr)
      (if (told-mask) (library-over fr))
      (store8 fr FR-CALLED (val 0)) (store8 fr FR-PLACE p) (store8 fr FR-ARGS (val 0)) (store8 fr FR-GAVE (val 0)) (store8 fr FR-GUARDED (val 0))
      (if (and (told-mask) (= old (int-word 0))) (hooked (if (= (loadv fr FR-HOW) (int-word BY-TAIL)) "tail call" "call") (val 0) ON-CALL))
      (if (told-mask) (line-hook fr old p))
      (store8 fr FR-CALLED (if (= called fr) (val 0) called))
      called)))
;; What it is given, if that is the library: a function that tells has a frame for it. Behind the last one it begins.
(closed (told-arg (fr val) (v val)) val
  (do (if (of-c? (loadv fr FR-CALLED)) (keep! fr FR-ARGS (list-with (if (= (loadv fr FR-ARGS) 0) (list-room 0) (kept fr FR-ARGS)) v))) (val 0)))
;; All of it is there: now the library is called.
(closed (told-given (fr val)) val (do (if (told-mask) (if (of-c? (loadv fr FR-CALLED)) (hooked "call" (val 0) ON-CALL))) (val 0)))
(closed (told-results (fr val) (v val)) val
  (do (keep! fr FR-GAVE v) (if (told-mask) (library-over fr)) (store8 fr FR-CALLED (val 0)) (store8 fr FR-GAVE (val 0)) (val 0)))
(rare (library-over (fr val)) (if (of-c? (loadv fr FR-CALLED)) (do (hooked "return" (val 0) ON-RETURN) (store8 fr FR-CALLED (val 0)) 0)))
(closed (told-ends (fr val) (v val)) val
  (do (if (told-mask) (do (library-over fr) (keep! fr FR-GAVE v) (hooked "return" (val 0) ON-RETURN))) (told-word! T-FRAME (loadv fr FR-PARENT)) (val 0)))
;; The last it does is a call: a function that tells takes its place, any other stands on it.
(closed (told-tail (fr val) (x val)) val
  (do (if (!= (about-of (loadv fr FR-CALLED)) 0) (do (told-word! T-FRAME (loadv fr FR-PARENT)) (told-word! T-LEFT (int-word BY-TAIL)))) (val 0)))

;; HOOKS. Which function is called for which coroutine stands in the registry.
(def ON-CALL 1) (def ON-RETURN 2) (def ON-LINE 4) (def ON-COUNT 8)
(def (told-mask) (int-of (told-word T-MASK)))
(def HOOKS "_HOOKKEY")
(closed (registry) val
  (let (r (told-word T-REGISTRY))
    (do (if (= (raw-get r (str-text HOOKS)) 0)
          (let (weak (new-table) hooks (new-table))
            (do (set-named weak "__mode" (str-text "k")) (lib-setmetatable (val 0) hooks weak) (set-named r HOOKS hooks) (set-named r "_LOADED" (loadv ROOTS R-LOADED)))))
        r)))
(def (hooks) val (raw-get (registry) (str-text HOOKS)))
(def (this-thread) val (do (only-at-run) (threads-begin) (loadv (load8 THREAD 0) T-OBJECT)))
(rare (hooked event (line val) which)
  (let (mask (told-word T-MASK) fr (told-word T-FRAME) left (told-word T-LEFT) h (if (& (int-of mask) which) (raw-get (hooks) (this-thread)) (val 0)))
    (if (!= h 0)
      (do (told-word! T-MASK (int-word 0)) (told-word! T-ASIDE mask) (told-word! T-LEFT (int-word BY-HOOK))
          (lua-call-2 h (str-text event) line)
          (told-word! T-LEFT left) (told-word! T-FRAME fr) (hook-over) 0))))
;; While a hook runs none is called, and what they are for stands by; what the hook itself asks for comes after it too.
(rare (hook-over) (do (told-word! T-MASK (told-word T-ASIDE)) (told-word! T-ASIDE (val 0))))
(rare (line-hook (fr val) (old val) (p val))
  (let (d (loadv fr FR-ABOUT) line (about-at d D-LINES (int-of p)))
    (do
      (if (& (told-mask) ON-COUNT)
        (let (n (+ (int-of (told-word T-SINCE)) 1)) (do (told-word! T-SINCE (int-word (% n (int-of (told-word T-COUNT))))) (if (= n (int-of (told-word T-COUNT))) (hooked "count" (val 0) ON-COUNT)))))
      (if (or (<= (int-of p) (int-of old)) (= old (int-word 0)) (!= line (about-at d D-LINES (int-of old)))) (hooked "line" (if (= line (int-word -1)) (val 0) line) ON-LINE)) 0)))

;; LEVELS: the frames, and between two of them the function of the library that one called and that called the other. One is given as a list: the frame, and 1 if it
;; is the one that the frame called. ASKED, who asks, is at 0.
(def (of-c? (f val)) (and (lua-function? f) (= (about-of f) 0)))
;; Nil if there are not so many; of N below 0 how many there are.
(closed (level-from (top val) (asked val) n) val
  (let (c (and (!= top 0) (of-c? (loadv top FR-CALLED))) own (and (!= asked 0) (not (and c (= (loadv top FR-CALLED) asked)))))
    (if (and own (= n 0)) (list-2 (val 0) asked)
      (rec go (fr top c c n (- n own))
        (if (= fr 0) (if (< n 0) (int-word (- -1 n)) (val 0))
          (= n 0) (list-2 fr (int-word c))
          c (go fr 0 (- n 1))
          (let (up (loadv fr FR-PARENT)) (go up (and (!= up 0) (!= (loadv fr FR-HOW) (int-word BY-TAIL)) (of-c? (loadv up FR-CALLED))) (- n 1 (and (> n 1) (= (loadv fr FR-HOW) (int-word BY-HANDLER)))))))))))

(def (level-frame (l val)) val (list-at l 0))
(def (level-c? (l val)) (!= (list-at l 1) (int-word 0)))
(def (level-function (l val)) val (if (= (level-frame l) 0) (list-at l 1) (loadv (level-frame l) (if (level-c? l) FR-CALLED FR-SELF))))
(def (frame-line (fr val)) val (let (v (about-at (loadv fr FR-ABOUT) D-LINES (int-of (loadv fr FR-PLACE)))) (if (= v 0) (int-word -1) v)))
;; What the function at a level is called by who called it: kind and name in one, or nil.
(closed (level-name (l val)) val
  (let (fr (level-frame l) by (if (= fr 0) fr (level-c? l) fr (loadv fr FR-PARENT)) how (if (or (= fr 0) (level-c? l)) 0 (int-of-or-0 (loadv fr FR-HOW))))
    (if (= how BY-HOOK) (str-text "hook '?'") (= how BY-COLLECTOR) (str-text "metamethod '__gc'")
      (or (= by 0) how) (val 0)
      (let (r (row-placed by) n (if r (name-called r) (val 0)))
        (if (and (!= n 0) (call-row? (row-does r)) (or (says? (kind-part n) "constant") (not (or (level-c? l) (= (loadv by FR-CALLED) (loadv fr FR-SELF)))))) (val 0) n)))))
(def (int-of-or-0 (v val)) (if (int? v) (int-of v) 0))
(def (told-op op)
  (case op lua-index "index" lua-set-index "newindex" lua-add "add" lua-sub "sub" lua-mul "mul" lua-div "div" lua-mod "mod" lua-pow "pow" lua-idiv "idiv" lua-band "band" lua-bor "bor"
    lua-bxor "bxor" lua-shl "shl" lua-shr "shr" lua-unm "unm" lua-bnot "bnot" lua-concat "concat" lua-len "len" lua-eq "eq" lua-ne "eq" lua-lt "lt" lua-le "le" lua-close-vars "close" "?"))
(def (name-from (s val)) (rec go (i 0) (if (= (str-byte s i) 39) i (go (+ i 1)))))
(def (kind-part (s val)) val (str-part s 0 (- (name-from s) 1)))
(def (name-part (s val)) val (let (i (+ (name-from s) 1)) (str-part s i (- (str-len s) i 1))))

;; WHERE: what stands in front of a message, nil if there is nothing to say. Who calls a function that is called by nobody that tells has no place.
(closed (where (asked val) n operation) val
  (if (not (telling?)) (val 0)
    (let (l (level-from (told-word T-FRAME) asked n))
      (if (or (= l 0) (= (level-frame l) 0)) (val 0) (level-c? l) (val 0)
        (let (fr (level-frame l)) (if (and (not operation) (= (frame-line fr) (int-word -1))) (val 0) (str-join (loadv (loadv fr FR-ABOUT) D-SHOWN) (str-join (str-text ":") (str-join (shown (frame-line fr)) (str-text ": "))))))))))
;; Something is wrong in an operation, or in a function of the library that stands at this place: but `pcall` stands there for what it calls, and no operation has
;; a place inside the library.
(rare (with-place (what val) operation) val
  (if (not (telling?)) what
    (let (fr (told-word T-FRAME) c (and (!= fr 0) (of-c? (loadv fr FR-CALLED))))
      (if (or (= fr 0) (and c (or operation (calls-c? fr)))) what (let (at (where (val 0) c operation)) (if (= at 0) what (str-join at what)))))))
;; WHAT AN OPERAND IS CALLED is worked out when it is at fault, from the steps in front of the one that failed: nobody else pays for it. OTHER: the first
;; operand, the second, or what is called. UNNAMED: it is called by nobody knows whom; only a text that tells can say that.
(def CALLED 2) (def UNNAMED 3)
(rare (operand-name other) val
  (let (r (if (or JS (not (block-on B-TOLD))) (pointer 0) (telling?) (told-row-at (told-word T-FRAME)) (= other UNNAMED) (pointer 0) (fault-row))
        n (if (not r) (val 0) (< other CALLED) (name-in (walked-fn r) r (if other (row-b r) (row-a r))) (name-called r)))
    (if (= n 0) (str-text "") (str-join (str-text " (") (str-join n (str-text ")"))))))
;; AT-NAME, in FAULT-AT: that is the place of the name by which the step behind it asks.
(def AT-NAME 4)
(def (fault-row)
  (let (at (load8 FAULT-AT 0) at (if (u< (- at 1) (int (table))) (+ at (int (table))) at)) (if (& at AT-NAME) (named-row (pointer (- at AT-NAME))) (pointer at))))
;; The row at whose place frame FR is, or 0 if it has called the library, which then is at fault.
(def (told-row-at (fr val)) (if (or (= fr 0) (of-c? (loadv fr FR-CALLED))) (pointer 0) (row-placed fr)))
(closed (row-placed (fr val))
  (let (f (fn (number-of (loadv fr FR-SELF))) p (do (told-word! T-ASKED (loadv fr FR-ABOUT)) (int-of (loadv fr FR-PLACE))))
    (if (= p 0) (pointer 0)
      (rec go (r (steps-of f) n 0)
        (let (next (step-after r) op (row-does r))
          (if (and (= op tells-place) (= n p)) (rec on (r next) (case (row-does r) (told-arg told-given told-tail) (on (+ r ROW)) r))
            (go next (if (= op O-NUMBER) (- (pool-place r) (<< 1 31)) (= op O-CONST) (int-of-or-0 (loadv (target-of f r) 0)) 0))))))))
;; The functions that have steps, from the last one on: 0 behind the first. A finished program brought others, without rows, that lie in front of all it has read.
(closed (walked-below n)
  (let (n (- n 1))
    (if (< n (max FIRST-OWN (load8 FIRST-LUA 0))) 0
      (> (int (fn-rows (fn n))) (table)) (if (steps-of (fn n)) n (walked-below n))
      (or (keeps-rows) (& (load1 (number-state n) 0) NUMBER-FREE)) (walked-below n) 0)))
;; The one among whose steps R is.
(closed (walked-fn r)
  (rec go (n (walked-below (made)) best (pointer 0))
    (if (not n) best
      (let (at (steps-of (fn n))) (go (walked-below n) (if (and (<= at r) (or (not best) (> at (steps-of best)))) (fn n) best))))))
;; Code that is made while the program runs knows the row, not the step: that one stands behind as many others.
(closed (step-for-row r)
  (rec go (n (walked-below (made)))
    (if (not n) r
      (let (f (fn n) rows (fn-rows f))
        (if (u< (- r rows) (* ROW (fn-count f))) (if (= rows (steps-of f)) r (rec to (q rows s (steps-of f)) (if (>= q r) s (to (+ q ROW) (if (nothing-row q) s (+ s ROW))))))
          (go (walked-below n)))))))
(def (step-after r) (+ r (if (= (row-does r) O-CALL) (* ROW (+ 1 (arg-rows (row-b r)))) ROW)))
;; The row behind the one that puts name SITE somewhere, or 0.
(closed (named-row site)
  (rec go (n (walked-below (made)))
    (if (not n) (pointer 0)
      (let (f (fn n) at (steps-of f) end (if (= at (fn-rows f)) (fn-constants f) (+ at (* ROW (fn-count f))))
            r (rec in (r at) (if (>= r end) (pointer 0) (and (= (target-of f r) site) (!= (row-text f r) 0)) (+ r ROW) (in (step-after r)))))
        (if r r (go (walked-below n)))))))
(def (target-of f r) (+ f (<< (pool-place r) 3)))
;; The row that gave register D what it holds at row TO, or 0: nobody did, or one that other ways go around. A way that doesn't come to TO is passed over.
(closed (held-from f to d)
  (rec go (r (steps-of f) last (pointer 0) around (pointer 0))
    (if (>= r to) last
      (let (op (row-does r) p (if (jumps? op) (target-of f r) (pointer 0)))
        (go (if (and (= op O-IF) (<= p to) (ends-apart? f (- p ROW) p to)) p (step-after r))
            (if (or (not (writes op)) (!= (row-d r) d) (= op tells-place)) last (< r around) (pointer 0) r)
            (if (and (<= p to) (> p around)) p around))))))
(def (jumps? op) (u< (- op O-IF) 6))
(def (ends-apart? f r p to)
  (let (op (if (& (row-op r) 7) O-END (row-does r)))      ; the row of an argument bears no mark
    (or (= op O-RET) (and (jumps? op) (or (> (target-of f r) to) (< (target-of f r) p))))))
;; `global 'x'`, `local 'x'`, `field 'x'`, `upvalue 'x'` or `constant 'x'`, or nil. Names of locals and upvalues have only texts that tell.
(closed (name-in f to d) val
  (let (r (held-from f to d) op (if r (row-does r) O-END))
    (case op
      (O-CONST O-SITE) (kind-and-name "constant" (row-text f r))
      O-MOVE (name-in f r (row-a r))
      (lua-index lua-index-at)
        (let (k (held-from f r (row-b r)) k (if k (row-text f k) (val 0)) t (name-in f r (row-a r)))
          (kind-and-name (if (and (!= t 0) (or (says? t "upvalue '_ENV'") (says? t "local '_ENV'"))) "global" "field") (if (= k 0) (str-text "?") k)))
      O-LOADV
        (let (d (if (telling?) (about-fn f) (val 0)) c (if (= (row-a r) 0) r (held-from f r (row-a r))))
          (if (and (= (row-a r) 0) (= (row-b r) (user-globals f))) (str-text "upvalue '_ENV'")
            (= d 0) d
            (or (not c) (!= (row-does c) O-LOADV)) (kind-and-name "local" (about-at d D-LOCALS (+ (* 4 (word-of-cell f r (row-a r))) L-NAME)))
            (= (row-a c) 0) (kind-and-name "upvalue" (about-at d D-UPS (- (>> (row-b c) 3) 1)))
            (name-in f r (row-d r))))      ; it only comes back from the frame
      (val 0))))
(def (kind-and-name kind (name val)) val (if (= name 0) name (str-join (str-text kind) (str-join (str-text " '") (str-join name (str-text "'"))))))
(def (call-row? op) (or (= op O-CALL) (u< (- op lua-one-0) 4)))
;; What row R calls. It is a method if that from which it comes is the first it is given.
(closed (name-called r) val
  (let (op (row-does r) f (walked-fn r) at (if (= op O-CALL) (+ r ROW) r) d (if (= op O-CALL) (row-d at) (row-a at)) s (held-from f r d))
    (if (not (call-row? op)) (called-by-op op)
      (let (n (name-in f r d)) (if (and s (!= n 0) (case (row-does s) (lua-index lua-index-at) 1 0) (= (row-a s) (if (= op O-CALL) (row-a at) (row-b at)))) (kind-and-name "method" (name-part n)) n)))))
;; What is told of F: it is the one of the frame that was asked last, which may be of another coroutine, or stands further up.
(def (about-fn f) val (let (d (told-word T-ASKED)) (if (and (!= d 0) (= (loadv d D-FN) (int-word (number-of-fn f)))) d (about-above (told-word T-FRAME) (int-word (number-of-fn f))))))
(def (about-above (fr val) (n val)) val (if (= fr 0) fr (let (d (loadv fr FR-ABOUT)) (if (= (loadv d D-FN) n) d (about-above (loadv fr FR-PARENT) n)))))
;; Which word of the frame leads to the cell in register D at row TO.
(closed (word-of-cell f to d)
  (rec go (r (steps-of f) fr 0 n 0)
    (if (>= r to) n
      (let (op (row-does r)) (go (step-after r) (if (= op told-begins) (row-d r) fr) (if (and (= op O-STORE8) (= (row-d r) d) (= (row-a r) fr)) (- (>> (row-b r) 3) FR-WORDS) n))))))
;; The text that row R puts somewhere, or nil.
(def (row-text f r) val (let (v (if (case (row-does r) (O-CONST O-SITE) 1 0) (loadv (target-of f r) 0) (val 0))) (if (str? v) v (val 0))))
(def (called-by-op op) val
  (if (= op lua-each) (str-text "for iterator 'for iterator'") (str-join (str-text "metamethod '") (str-join (str-text (told-op op)) (str-text "'")))))

;; A function of the library as its modules name it, or nil.
(closed (library-name (f val)) val
  (let (mods (loadv ROOTS R-LOADED))
    (if (= mods 0) mods
      (rec go (k (val 0))
        (let (e (lua-next mods k) k (lua-pick e 0) t (lua-pick e 1))
          (if (= k 0) k
            (let (n (if (and (table? t) (str? k)) (rec in (i (val 0)) (let (e (lua-next t i) i (lua-pick e 0)) (if (or (= i 0) (and (= (lua-pick e 1) f) (str? i))) i (in i)))) (val 0)))
              (if (= n 0) (go k) (says? k "_G") n (str-join k (str-join (str-text ".") n))))))))))
(def (lua-next (t val) (k val)) val (lib-next (val 0) t k))

;; What function I of the library is called where it is wrong in an argument, and how many of its arguments nobody wrote there: NAME is its own.
(rare (called-name name) val
  (let (fr (if (telling?) (told-word T-FRAME) (val 0)) f (if (= fr 0) fr (loadv fr FR-CALLED)))
    (if (or (= f 0) (not (of-c? f))) (str-text name)
      (calls-c? fr) (let (g (library-name (loadv fr FR-GUARDED))) (if (= g 0) (str-text name) g))
      (let (n (level-name (list-2 fr (int-word 1)))) (if (= n 0) (let (g (library-name f)) (if (= g 0) (str-text name) g)) (name-part n))))))
(rare (by-method?)
  (let (fr (if (telling?) (told-word T-FRAME) (val 0)))
    (and (!= fr 0) (of-c? (loadv fr FR-CALLED)) (let (n (level-name (list-2 fr (int-word 1)))) (and (!= n 0) (= (str-byte n 0) 'm') (= (str-byte n 2) 't') (= (str-byte n 3) 'h'))))))
;; Has the library got argument I, which it found to be nil? Only a text that tells knows it; of any other a nil that somebody gave is far more likely. What `pcall`
;; calls gets what stands behind itself, or behind the handler.
(rare (was-given? i)
  (let (fr (if (telling?) (told-word T-FRAME) (val 0)))
    (or (= fr 0) (not (of-c? (loadv fr FR-CALLED)))
        (<= (+ i (if (calls-c? fr) (+ 1 (= (number-of (loadv fr FR-CALLED)) lib-xpcall)) 0)) (let (l (kept fr FR-ARGS)) (if (= l 0) 0 (list-count l)))))))
;; Is this one of the library that has called another of it, which then is the one at fault?
(def (calls-c? (fr val)) (of-c? (loadv fr FR-GUARDED)))

;; The arguments: a thread may stand before them.
(def (other-thread? (l val)) (= (raw-kind (lua-pick l 0)) K-THREAD))
(def (top-of (l val)) val (if (and (other-thread? l) (!= (block-of (lua-pick l 0)) (load8 THREAD 0))) (loadv (loadv (lua-pick l 0) T-TOLD) T-FRAME) (told-word T-FRAME)))
(def (levels-of (f val) (l val) n) val
  (let (co (other-thread? l) own (and co (= (block-of (lua-pick l 0)) (load8 THREAD 0))))
    (level-from (top-of l) (if (or own (not co)) f (val 0)) n)))
(def (level-given (f val) (l val) n) val (if (or (not (telling?)) (< n 0)) (val 0) (levels-of f l n)))

(apart (lib-traceback (f val) (l val)) val
  (let (co (other-thread? l) m (lua-pick l co) n (lua-pick l (+ co 1)) n (if (= n 0) (- 1 co) (need-int (+ co 2) "traceback" n)))
    (if (and (!= m 0) (not (str? m)) (not (number? m))) m
      (let (out (if (= m 0) (text-buffer) (append-all (append-all (text-buffer) (text-of m)) (str-text "\n"))) out (append-all out (str-text "stack traceback:")))
        (if (not (telling?)) (text-done (append-all out (str-text "\n\t[C]: in ?")))
          (let (base (main-asked? l) total (+ (int-of (levels-of f l -1)) base) skip (if (> (- total n) 22) (- total n 21) 0))
            (rec go (i n out out)
              (let (v (if (< i (- total base)) (level-given f l i) (val 0)))
                (if (and skip (= i (+ n 10))) (go (+ i skip) (append-all (append-all (append-all out (str-text "\n\t...\t(skipping ")) (int-text (- skip 1))) (str-text " levels)")))
                  (= v 0) (text-done (if (and base (< n total)) (append-all out (str-text "\n\t[C]: in ?")) out))
                  (go (+ i 1) (append-all out (level-text v))))))))))))
(def (main-asked? (l val)) (or (= (load8 THREAD 0) 0) (= (block-of (thread-of l)) MAIN-THREAD)))      ; that one the system has called
(rare (level-text (v val)) val
  (let (fr (level-frame v) c (or (= fr 0) (level-c? v)) d (if c (val 0) (loadv fr FR-ABOUT)) g (library-name (level-function v)) n (level-name v)
        at (if c (str-text "[C]: in ") (str-join (loadv d D-SHOWN) (str-join (str-text ":") (str-join (shown (frame-line fr)) (str-text ": in ")))))
        who (if (!= g 0) (str-join (str-text "function '") (str-join g (str-text "'"))) (!= n 0) (if (says? (kind-part n) "global") (str-join (str-text "function '") (str-join (name-part n) (str-text "'"))) n)
              c (str-text "?") (= (loadv d D-FIRST) (int-word 0)) (str-text "main chunk")
              (str-join (str-text "function <") (str-join (loadv d D-SHOWN) (str-join (str-text ":") (str-join (shown (loadv d D-FIRST)) (str-text ">")))))))
    (str-join (str-text "\n\t") (str-join at (str-join who (if (and (not c) (= (loadv fr FR-HOW) (int-word BY-TAIL))) (str-text "\n\t(...tail calls...)") (str-text "")))))))

(def (asks-for? (what val) c) (rec go (i 0) (and (< i (str-len what)) (or (= (str-byte what i) c) (go (+ i 1))))))
(apart (lib-getinfo (f val) (l val)) val
  (let (co (other-thread? l) x (lua-pick l co) what (lua-pick l (+ co 1)) what (if (= what 0) (str-text "flnSrutL") (need-text (+ co 2) "getinfo" what))
        bad (or (asks-for? what '>') (rec go (i 0) (and (< i (str-len what)) (or (not (asks-for? (str-text "SlnrutLf") (str-byte what i))) (go (+ i 1))))))
        v (if (lua-function? x) (val 0) (level-given f l (need-int (+ co 1) "getinfo" x))) g (if (lua-function? x) x (= v 0) v (level-function v)))
    (if bad (wrong-argument (+ co 2) "getinfo" (str-text "invalid option"))
      (= g 0) (val 0)
      (let (t (new-table) d (about-of g) c (= d 0) fr (if (or c (= v 0)) (val 0) (level-frame v)) n (if (= v 0) v (level-name v)))
        (do
          (if (asks-for? what 'S')
            (do (set-named t "source" (if c (str-text "=[C]") (loadv d D-SOURCE))) (set-named t "short_src" (if c (str-text "[C]") (loadv d D-SHOWN)))
                (set-named t "linedefined" (if c (int-word -1) (loadv d D-FIRST))) (set-named t "lastlinedefined" (if c (int-word -1) (loadv d D-LAST)))
                (set-named t "what" (str-text (if c "C" (= (loadv d D-FIRST) (int-word 0)) "main" "Lua")))))
          (if (asks-for? what 'l') (set-named t "currentline" (if (= fr 0) (int-word -1) (frame-line fr))))
          (if (asks-for? what 'u')
            (do (set-named t "nups" (int-word (if c (c-upvalues g) (held-count g)))) (set-named t "nparams" (if c (int-word 0) (loadv d D-PARAMS))) (set-named t "isvararg" (if c (val TRUE) (loadv d D-DOTS)))))
          (if (asks-for? what 'n') (do (set-named t "namewhat" (if (= n 0) (str-text "") (kind-part n))) (if (!= n 0) (set-named t "name" (name-part n)))))
          (if (asks-for? what 't') (set-named t "istailcall" (val (if (and (!= fr 0) (= (loadv fr FR-HOW) (int-word BY-TAIL))) TRUE FALSE))))
          (if (asks-for? what 'r') (let (v (if (= (told-word T-ASIDE) 0) (val 0) v) gave (if (= v 0) v (kept (level-frame v) FR-GAVE)) many (if (= v 0) 0 (!= gave 0) (count-in gave) (level-c? v) (count-in (args-of v)) (int-of (loadv d D-PARAMS))))
              (do (set-named t "ftransfer" (int-word (if (= v 0) 0 (= gave 0) 1 (+ (own-slots v) 1)))) (set-named t "ntransfer" (int-word many)))))
          (if (asks-for? what 'f') (set-named t "func" g))
          (if (and (asks-for? what 'L') (not c))
            (let (lines (new-table))
              (do (rec go (i 1) (if (<= i (about-count d D-PLACES)) (do (line-on lines (about-at d D-LINES i)) (go (+ i 1))))) (if (!= (loadv d D-FIRST) (int-word 0)) (if (!= (about-at d D-LINES 1) (int-word -1)) (line-on lines (loadv d D-LAST)))) (set-named t "activelines" lines))))
          t)))))

(def (line-on (lines val) (line val)) (if (!= line (int-word -1)) (do (raw-set lines line (val TRUE)) 0)))

;; WHAT A CLOSURE HOLDS. Number I of F, as a place in it, or 0.
(def (held-count (f val)) (- (>> (size-of f) 3) 2 (!= (about-of f) 0)))
(def (c-upvalues (f val)) (- (>> (size-of f) 3) 2))
(def (held-at (f val) i) (if (u< (- i 1) (held-count f)) (+ 8 (* 8 i)) 0))
(def (cell-in (f val) at) (let (c (loadv f at)) (and (object-word? c) (= (raw-kind c) K-VALS))))
(def (held-value (f val) at) val (if (cell-in f at) (loadv (loadv f at) 8) (loadv f at)))
(def (hold! (f val) at (v val)) (if (cell-in f at) (store8 (loadv f at) 8 v) (store8 f at v)))
(def (held-name (f val) i) val (let (d (about-of f)) (if (= d 0) (str-text "") (about-at d D-UPS i))))
;; Which variable it is: the cell that all share who hold it. Only the _ENV of the whole text has none.
(apart (lib-upvalueid (f val) (g val) (n val)) val
  (let (i (need-int 2 "upvalueid" n) at (held-at (need-function 1 "upvalueid" g) i)) (if (not at) (val 0) (cell-in g at) (loadv g at) (!= (about-of g) 0) (about-at (about-of g) D-LIST 1) g)))
(rare (need-held i name (f val) n) (let (at (held-at (need-function i name f) n)) (if at at (int (wrong-argument (+ i 1) name (str-text "invalid upvalue index"))))))
(def (need-function i name (f val)) val (if (lua-function? f) f (bad-argument i name f "function")))
(apart (lib-upvaluejoin (f val) (g val) (n val) (h val) (m val)) val
  (let (i (need-int 2 "upvaluejoin" n) k (need-int 4 "upvaluejoin" m) at (need-held 1 "upvaluejoin" g i) from (need-held 3 "upvaluejoin" h k))
    (if (= (about-of g) 0) (wrong-argument 1 "upvaluejoin" (str-text "Lua function expected")) (= (about-of h) 0) (wrong-argument 3 "upvaluejoin" (str-text "Lua function expected"))
      (do (store8 g at (loadv h from)) (lua-nothing)))))
(apart (lib-getupvalue (f val) (g val) (n val)) val
  (let (i (need-int 2 "getupvalue" n) at (held-at (need-function 1 "getupvalue" g) i)) (if at (list-2 (held-name g i) (held-value g at)) (lua-nothing))))
(apart (lib-setupvalue (f val) (l val)) val
  (let (g (lua-pick l 0) i (need-int 2 "setupvalue" (lua-pick l 1)) v (has-given l 2 "setupvalue") at (held-at (need-function 1 "setupvalue" g) i))
    (if (not at) (lua-nothing) (do (hold! g at v) (held-name g i)))))

;; LOCALS. The slot of number N of those that live at the place of the frame FR, or of its parameters if that is 0.
(closed (local-slot (d val) (fr val) n)
  (let (p (if (= fr 0) 0 (int-of (loadv fr FR-PLACE))) l (loadv d D-LOCALS) many (about-count d D-SLOTS))
    (rec go (s 1 n n)
      (if (> s many) 0
        (let (from (int-of (raw-get l (int-word (+ (* 4 s) L-FROM)))) to (int-of-or-0 (raw-get l (int-word (+ (* 4 s) L-TO)))) on (if (= fr 0) (= from 0) (and (< from p) (<= p to))))
          (if (and on (= n 1)) s (go (+ s 1) (- n on))))))))
(def (slot-name (d val) s) val (raw-get (loadv d D-LOCALS) (int-word (+ (* 4 s) L-NAME))))
;; Behind what it has of its own stands what it gives back; the library has what it was given. Which word of which object is number N at level V, and its name? A list, or nil.
(def (args-of (v val)) val (let (l (kept (level-frame v) FR-ARGS)) (if (= l 0) (list-room 0) l)))
(def (own-slots (v val)) (if (level-c? v) (count-in (args-of v)) (about-count (loadv (level-frame v) FR-ABOUT) D-SLOTS)))
(def (in-list (l val) i (name val)) val (if (and (list? l) (u< i (list-count l))) (list-3 (val (address l)) (int-word (+ 16 (* 8 i))) name) (val 0)))
(def LEAST-FRAME 2)      ; so many registers has every function, and who stops it sees them
(closed (local-place (v val) n) val
  (let (fr (level-frame v) own (if (= fr 0) 0 (own-slots v)))
    (if (= fr 0) (val 0)
      (> n own) (let (gave (kept fr FR-GAVE) i (- n own 1)) (if (= gave 0) gave (list? gave) (in-list gave i (temporary v)) i (val 0) (list-3 fr (int-word FR-GAVE) (temporary v))))
      (level-c? v) (if (< n 0) (val 0) (in-list (args-of v) (- n 1) (temporary v)))
      (< n 0) (let (rest (kept fr FR-REST)) (if (list? rest) (in-list rest (- -1 n) (str-text "(vararg)")) (and (= n -1) (!= (loadv fr FR-REST) 0)) (list-3 fr (int-word FR-REST) (str-text "(vararg)")) (val 0)))
      (let (d (loadv fr FR-ABOUT) s (local-slot d fr n))
        (if s (list-3 (loadv fr (local-word s)) (int-word 8) (slot-name d s))
          (and (u< (- n 1) LEAST-FRAME) (= (loadv fr FR-CALLED) 0)) (list-3 (val (address (list-1 (val 0)))) (int-word 16) (temporary v)) (val 0))))))
(def (temporary (v val)) val (str-text (if (level-c? v) "(C temporary)" "(temporary)")))
;; Level 0 is who asks: that stands in the last frame, as all of the library does.
(def (level-asked name (f val) (l val)) val
  (let (co (other-thread? l) n (need-int (+ co 1) name (lua-pick l co)) v (level-given f l n))
    (if (= v 0) (wrong-argument (+ co 1) name (str-text "level out of range")) (and (= (level-frame v) 0) (not co)) (list-2 (told-word T-FRAME) (int-word 1)) v)))
(apart (lib-getlocal (f val) (l val)) val
  (let (co (other-thread? l) x (lua-pick l co) n (need-int (+ co 2) "getlocal" (lua-pick l (+ co 1))))
    (if (lua-function? x) (let (d (about-of x) s (if (or (= d 0) (> n (about-count d D-PARAMS)) (= (about-at d D-LINES 1) (int-word -1))) 0 (local-slot d (val 0) n))) (if s (slot-name d s) (val 0)))
      (let (w (local-place (level-asked "getlocal" f l) n)) (if (= w 0) w (list-2 (list-at w 2) (loadv (list-at w 0) (int-of (list-at w 1)))))))))
(apart (lib-setlocal (f val) (l val)) val
  (let (co (other-thread? l) v (level-asked "setlocal" f l) n (need-int (+ co 2) "setlocal" (lua-pick l (+ co 1))) x (has-given l (+ co 2) "setlocal") w (local-place v n))
    (if (= w 0) w (do (store8 (list-at w 0) (int-of (list-at w 1)) x) (list-at w 2)))))

;; What is told of thread CO, who asks for his own or for that of another.
(def (told-for (l val)) val (if (other-thread? l) (if (= (block-of (lua-pick l 0)) (load8 THREAD 0)) (loadv ROOTS R-TOLD) (loadv (lua-pick l 0) T-TOLD)) (loadv ROOTS R-TOLD)))
(def (thread-of (l val)) val (if (other-thread? l) (lua-pick l 0) (this-thread)))
(apart (lib-sethook (f val) (l val)) val
  (let (co (other-thread? l) h (lua-pick l co) mask (lua-pick l (+ co 1)) n (lua-pick l (+ co 2)) n (if (= n 0) 0 (need-int (+ co 3) "sethook" n)))
    (if (not (telling?)) (lua-nothing)
      (let (m (if (= mask 0) (str-text "") (need-text (+ co 2) "sethook" mask)) bits (if (= h 0) 0 (| (* ON-CALL (asks-for? m 'c')) (* ON-RETURN (asks-for? m 'r')) (* ON-LINE (asks-for? m 'l')) (* ON-COUNT (> n 0)))) to (told-for l))
        (do (raw-set (hooks) (thread-of l) (if bits h (val 0))) (store8 to (if (= (loadv to T-ASIDE) 0) T-MASK T-ASIDE) (int-word bits)) (store8 to T-COUNT (int-word n)) (store8 to T-SINCE (int-word 0)) (lua-nothing))))))
(apart (lib-gethook (f val) (l val)) val
  (let (h (if (telling?) (raw-get (hooks) (thread-of l)) (val 0)))
    (if (= h 0) h
      (let (m (hook-mask l)) (list-3 h (str-join (str-text (if (& m ON-CALL) "c" "")) (str-join (str-text (if (& m ON-RETURN) "r" "")) (str-text (if (& m ON-LINE) "l" "")))) (loadv (told-for l) T-COUNT))))))
(def (hook-mask (l val)) (let (to (told-for l) m (loadv to T-ASIDE)) (int-of (if (= m 0) (loadv to T-MASK) m))))
(apart (lib-getregistry (f val)) val (if (telling?) (registry) (new-table)))
;; No object of this library has room for values of its own.
(apart (lib-getuservalue (f val)) val (val 0))
(apart (lib-setuservalue (f val) (u val)) val (if (file? u) (val 0) (bad-argument 1 "setuservalue" u "userdata")))
;; Runs the lines that come in, each alone, up to one that says so.
(apart (lib-debug (f val)) val
  (do (write-text 2 (str-text "lua_debug> "))
      (let (line (lua-first (lib-io-read f (lua-nothing))))
        (if (or (= line 0) (says? line "cont")) (lua-nothing)
          (let (l (lib-load f (list-2 line (str-text "=(debug command)"))) r (if (= (lua-first l) 0) l (lib-pcall f (list-1 (lua-first l)))))
            (do (if (not (lua-truth (lua-first r))) (write-text 2 (str-join (shown (lua-pick r 1)) (letter 10)))) (lib-debug f)))))))
