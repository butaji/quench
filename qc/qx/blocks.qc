;; Image policy, the same for every machine and system: what was measured on one of them stands in on/. QX binds these constants when it builds the tools and the runtime.
;; Pack short members first so large specializations do not spread them over more pages. Defer blocks with any of these flags.
(def FIRST-NOTES MEMBER) (def FIRST-LINES 6)
(def DEFER-FLAGS INWARD)

;; Hard ceilings count discarded work too. No trial may recover from these.
(def VISIT-BUDGET (<< 1 23))
(use "core/write.qc")
(def ROW-BUDGET (<< 1 17))
(def REGISTER-BUDGET 0xf000)
(def OP-BYTES 1024)
(def BLOCK-BUDGET (<< 1 21))
(def RELOCATION-BUDGET (<< 1 16))
(closed (over-budget why id used limit)
  (if (load8 TOO-LARGE 0) (call (load8 TOO-LARGE 0)))
  (let (buf (frame 8))
    (rec field (i 0)
      (let (x (if (= i 0) id (= i 1) used limit))
        (store1 buf 63 (if (= i 2) 10 32))
        (rec digits (n x at 62)
          (store1 (+ buf at) 0 (+ '0' (% n 10)))
          (if (>= n 10) (digits (/ n 10) (- at 1))
            (sys 1 2 (+ buf at) (- 64 at))))
        (if (< i 2) (field (+ i 1)))))
    (wrong why)))

;; Maximum work left by opening a block, in rows.
(def MOST-OPEN 28)
(def MOST-ANSWERED 16)     ; one that stayed a call while its questions had no answer: so much may be left of it with them
(def ROWS-ANSWERED 30)
(def MOST-PASSED 34)       ; remove a multi-argument call whose input facts are unchanged
(def MOST-ASKING 80)       ; a question to the language or a call outside loops
(def MOST-ENTERED 400)     ; a bound function or step
(def MOST-FOR-NUMBER 20)   ; recursive specialization on a number
(def MOST-LOOP-ROWS 500)   ; work spent unfolding a known loop
(def MOST-ROUND-ROWS 2048) ; rows that one round of it leaves, before those go that nobody reads. At 1024 pair-forces takes 1.6 times as long; a round of Havlak that leaves 3000 is only 20 KB more.
(def MOST-SPLIT 5000)      ; rows in a general loop before making a guarded copy. At 2000 Mandelbrot takes twice as long.
(def MOST-ROUND 64)        ; a round whose number isn't known; with 80 the largest compile of Queens takes 170 KB more
(def MOST-LEAF 18)         ; user rows of a function that calls nobody: open it costs no more than to call it, so it needs no room among the next
(def MOST-ROWS 1024)       ; count every emitted row from the first bound call, including constants and arguments

;; Row limits while the caller waits for code.
(def MOST-STRAIGHT 36)
(def MOST-FREQUENT 36)
(def (leaf-rows looping) (if looping MOST-FREQUENT MOST-STRAIGHT))
(def (bound-rows looping) (if looping MOST-FREQUENT 18))
(def (frequent-rows own around) (if (>= own around) MOST-FREQUENT (max 8 (/ (* MOST-FREQUENT own) around))))

;; Version limits and the minimum score for compiling a block.
(def MOST-VERSIONS 64)  ; versions per function
(def MOST-WAYS 6)  ; rounds of propagation
;; Another search has to fit at the last price. For version growth,
;; reserve one walk, then charge growth against all source and specialized bodies.
;; Before the first versions, reserve for a doubled walk and its follow-up.
(def SEARCH-BUDGET (<< 1 27))
(def (another-search? k before spent added bodies)
  (let (price (- spent before) spare (- (- SEARCH-BUDGET spent) price))
    (and (< k MOST-WAYS) (>= spare 0)
         (if bodies (<= (* price bodies) (* spare added)) (<= (<< price 1) spare)))))
(def MOST-NUMBERED 32)  ; versions bound to a number
;; A score is entries plus loop rounds. Mix walks about 120 rows for each row of a function, in Lua and JavaScript alike (22 programs measured), and walking
;; one costs as much as an entry or a round of a larger function gains, which goes only one way through it. A small one is gone through as a whole: there
;; price and gain grow together, and the score is the same for all sizes.
(def WORTH 16000)
(def WALKED-PER-ROW 120)
(def LOOP-FUEL 2048)  ; rounds until a running loop is looked at
(def ROUNDS-OF-LOOP 8192) ; how often a loop's rows run before code is made for them: that takes as long as some thousand runs of them
(def RUN-PER-VISIT 200)    ; and once more, if that code was left: so many rows for each that mix walked for it

(def (entry-cost rows) (max WORTH (* WALKED-PER-ROW rows)))
(def (numbered-score rows) (* 200 rows))
(def (numbered-work rows) (* 1000 rows))
(def LEFT-BEFORE 4)   ; how often the code of a loop may be left
;; Lookup speculation is priced in visits across all projections. A missed loop guard
;; can lose many rounds. A body cheaper than its entry threshold can widen early.
(def MOST-GUESSED 128000)
(def SETTLE-AT (>> MOST-GUESSED 2))

;; Heap blocks, in bytes. The collector still covers survivors and the pending request.
(def INITIAL (<< 1 14))
(def THREAD-WORTH 8192)   ; charge per live thread
(def SPARE (<< 1 20))      ; reserved at the end of a space
(def SPACE-SIZE (<< 1 26)) ; initial virtual reservation per space

;; Leave space for the tail of a copy in either half of the first block.
(def HALF-SPACE (>> INITIAL 1))
(def FIRST-BUDGET (- HALF-SPACE 64))
;; When little survives a full window, the bytes reclaimed estimate the next batch.
;; Keep that distance exact. Page rounding can put the next collection inside a live batch.
(def (heap-budget live threads want made freed)
  (let (all (+ live (* THREAD-WORTH threads))
        ;; If everything survived, allow another live set, capped at twice the usual headroom.
        ;; Otherwise allow up to half the live set (capped at 4x headroom) so multi-MB live sets do not thrash.
        cap (max HEADROOM (min (>> all 1) (<< HEADROOM 2)))
        extra (if (and want made (= freed 0)) (min all (<< HEADROOM 1)) (min (<< all LIVE-AHEAD) cap))
        ;; A majority survived and the live set exceeds the window. Discount at most
        ;; half the extra live set so a short burst buys less than sustained growth.
        growing (and want (> made HEADROOM) (> live made) (>= freed 0) (< (<< freed 1) made))
        ;; If next to nothing died, the heap is being filled: what each collection copies then is copied for nothing.
        growth (if growing (- (+ live (if (< (<< freed 3) made) (* FILLING (>> live 1)))) (min (>> live 1) GROWTH-DISCOUNT)) 0)
        need (max (+ live (max growth want)) (+ all extra)))
    (if (and want (> made HEADROOM) (<= (<< (+ all want) 2) freed) (<= freed (+ made HEADROOM)))
      ;; freed - made is the fall in live bytes. Repeat the interval if another
      ;; such fall would save a page without passing the end of the batch.
      (let (fall (- freed made)) (if (and (>= fall PAGE) (< fall live)) made freed))
      (max (if (< need (>> HALF-SPACE 2)) FIRST-BUDGET (pages (max need INITIAL)))
           (kept-window made)))))
;; What a collection costs whatever is alive buys room: the more of them there have been, the longer it is to the next, up to MOST: WINDOW, or four times the budget if that is more, and half of WINDOW
;; as long as no machine code of the program runs, its rows lie unread: the interpreter does twice the work for each object, so a collection weighs half.
(def EARNED 4096)
(def (window-of budget collections most) (if (<= budget FIRST-BUDGET) budget (max budget (pages (min most (* EARNED collections))))))
(def SPACE-UNIT (<< 1 20))

;; A negative question names one bit. QX assumes an open program can start threads and register closers.
(def B-NUMBERS-OUT -32768) ; such a table's slots may stand in an object of their own
(def B-ROUND -16384) ; reclaim a whole round. Form questions reserve -1 for unknown.
(def B-COMPACT -2)  ; layout number in the header
(def B-THREADS -4)  ; scan coroutine roots
(def B-REGION -8)   ; reclaim part of a round
(def B-CLOSE -16)  ; unwind open resources
(def B-LISTED -32)   ; slim table with a list pointer
(def B-SUFFIX -64)   ; compact table with plain trailing words
(def B-PLAIN-LIST -128) ; only the layout and list pointers need scanning
(def B-NUMBERS -256) ; table with unboxed numeric slots
(def B-CLEAR-COMPACT -512) ; some compact slot needs an initial zero
(def B-SCAN-COMPACT -1024) ; some compact slot can hold a pointer
(def B-BOOL-LIST -2048) ; byte-packed boolean list
(def B-WITHIN -4096) ; embedded list after a single field or metatable
(def B-SAVED-LIST -8192) ; a closure holds a tagged list from partial evaluation
(def B-BASIC -65536) ; numbers, nil, functions and the like may have metatables
(def B-WEAK -131072) ; the program asks something of the collector (rt/weak.qc)
(def B-TOLD -262144) ; its functions tell where they are (lua/told.qc)
(def OF-ROW (* 2 B-TOLD)) ; reserved single-bit selector for the row question
(def B-CLASSES (* 2 OF-ROW)) ; runtime class tracking is active (off in AOT)
(def B-WALKS (* 2 B-CLASSES)) ; the interpreter of WebAssembly may be needed: modules are read while the program runs (wasm/steps.qc)
(def B-AFAR (* 2 B-WALKS)) ; a compact table may get a number as a key from who writes to one of many (rt/table.qc)
(def B-FAR (* 2 B-AFAR)) ; a slim table with a list may get keys that its layout holds the values of (rt/table.qc, FAR-SLOTS)
(def CHOSEN (+ B-COMPACT B-LISTED))
(def (selected? blocks key) (!= (& blocks (- 0 key)) 0))
(def (default-blocks key) (or (= key B-SAVED-LIST) (= key B-NUMBERS) (= key B-THREADS) (= key B-CLOSE) (= key B-BASIC) (= key B-WEAK) (= key B-TOLD) (= key B-CLASSES) (= key B-WALKS)))
(def (finished-blocks key) (and (!= key B-CLASSES) (!= key B-WALKS) (default-blocks key)))   ; of a finished program of which nothing is proven
