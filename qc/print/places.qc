(use "core/write.qc")
;; A PLACE is a word register, a float register from FLOATS on, or a stack word at NATIVE + n or VALUES + n.
(def RESULT 0)
(def RDX 2)
(def RSP 4)
(def R15 15)      ; the first free word on the stack of values
(def NATIVE 0x10000)
(def VALUES 0x20000)

;; Four texts: the usual way, behind it the ways that call something where the others don't, then the rare ones, and last what is rare in those. Each
;; grows downwards.
(def TEXT-SIZE (<< 1 22))
(def CALLING 8)
(def COLD 16)
(def RAREST 24)
(room TEXT-AT 32)        ; where each begins now
(room LABEL-AT 32)       ; last label placed in each side
(room SIDE 8)            ; which one is written: 0, CALLING, COLD or RAREST
(room FRESH-BYTES 8)     ; the lowest words of the frame: `fresh` rows and the saved r15
(room LR-STEP 8)     ; bytes x4 is below entry x4 with x30 saved at [x4]; 0 = unsaved
(room R15-SHIFT 8)   ; bytes x15 is above entry x15; 0 = unshifted
(room LABEL-COUNT 8)
(room WAITING-COUNT 8)
(room JUMP-AT 32)     ; of each text
(room JUMPS 8)             ; how many have been printed
(room JUMP-TO 32)
(room MEMORY 32)
(def TEXTS ENTRIES)
;; Code grows down and its notes grow up. Meet halfway into a page,
;; leaving at least WORK-PAD bytes for notes after the last text.
(def LABELS (- (& (- (+ TEXTS TEXT-SIZE) WORK-PAD) (- 0 PAGE)) (>> PAGE 1)))
(def (text-end side) (+ LABELS (* side (/ TEXT-SIZE 8))))
(def (text-size side) (- (text-end side) (load8 (+ TEXT-AT side) 0)))
(def (texts-below side) (rec go (s 0 n 0) (if (= s side) n (go (+ s 8) (+ n (text-size s))))))
(def (text-with p) (<< (/ (- p TEXTS 1) TEXT-SIZE) 3))
(def (here-at) (load8 (+ TEXT-AT (load8 SIDE 0)) 0))
(def (advance-text n) (let (at (- (here-at) n)) (store8 (+ TEXT-AT (load8 SIDE 0)) 0 at) (store8 (+ JUMP-AT (load8 SIDE 0)) 0 0) at))

(def (place-base p) (if (< p VALUES) RSP R15))
(def (disp-of p)
  (if (< p VALUES)
    (- (load8 LR-STEP 0) (+ (load8 FRESH-BYTES 0) (* 8 (- (+ p 1) NATIVE))))
    (- (* 8 (- p VALUES)) (load8 R15-SHIFT 0))))

;; LABELS and what still waits for an address. A label is the place of an instruction in one of the two texts.
(def (label) (let (n (load8 LABEL-COUNT 0)) (store8 LABEL-COUNT 0 (+ n 1)) (store8 (+ LABELS (* 8 n)) 0 0) n))
(def (label-at l) (load8 (+ LABELS (* 8 l)) 0))
(def (label-here l) (flush-stack) (store8 (+ JUMP-AT (load8 SIDE 0)) 0 0) (store8 (+ LABEL-AT (load8 SIDE 0)) 0 (here-at)) (store8 (+ LABELS (* 8 l)) 0 (here-at)))
(def WAITING (+ LABELS TEXT-SIZE))
(def (wait-at i) (+ WAITING (* 32 i)))
(def (add-wait at kind to behind)
  (let (n (load8 WAITING-COUNT 0) w (wait-at n))
    (store8 w 0 at) (store8 w 8 kind) (store8 w 16 to) (store8 w 24 behind)
    (store8 WAITING-COUNT 0 (+ n 1)) w))
(def TO-LABEL 0)
(def TO-ADDRESS 1)
(def TO-FUNCTION 2)
(def TO-WORD 3)            ; a word with this value, laid behind the function's code
(def TO-WHOLE 4)           ; this value itself, which may be an address below a tag
(def TO-NEAR 5)            ; a label, whose distance fits into one byte
(def TO-FIXED 6)           ; an address used in place
(def TO-OFFSET 7)          ; an offset from behind the table, put into an access instruction
(def (small v) (= (>>> (<< v 56) 56) v))
;; A condition's number, or ALWAYS. JUMP-AT, JUMP-TO: the last jump of each text that is always taken, until something stands in front of it.
(def ALWAYS 16)
;; x if row r, (bits of x << 1) - 1 u< 0xffe0000000000000, asks whether the number x is neither nought nor NaN and nobody else reads what comes between, or -1.
;; One comparison with nought says that: it finds both alike.
(def (truth-asked op r i)
  (let (at (if (and (= op 38) (fixed (row-b r)) (= (constant-of (row-b r)) 0xffe0000000000000)) (sum-of (row-a r) i) -1) s (its-row at)
        at (if (and (>= at 0) (= (row-op s) 24) (fixed (row-b s)) (= (constant-of (row-b s)) -1)) (sum-of (row-a s) i) -1) s (its-row at)
        x (if (and (>= at 0) (= (row-op s) 33) (fixed (row-b s)) (= (constant-of (row-b s)) 1)) (row-a s) -1))
    (if (and (>= x 0) (= (its-kind x) NUM)) x -1)))
;; A branch to an unconditional jump can go straight to its destination.
(def (label-new)
  (flush-stack)
  (if (= (here-at) (load8 (+ JUMP-AT (load8 SIDE 0)) 0)) (load8 (+ JUMP-TO (load8 SIDE 0)) 0) (let (l (label)) (label-here l) l)))

;; THE MEMORY that the row at hand reads or writes: base + index << scale + disp, or with base NOWHERE the address disp, near the code.
(def NOWHERE 255)
(def (memory! base index scale disp) (do (store8 MEMORY 0 base) (store8 MEMORY 8 index) (store8 MEMORY 16 scale) (store8 MEMORY 24 disp)))

(room NOTED 16)            ; how many jumps of the usual text are noted, and of the one behind it: those stand from the other end on
(def (note-jump cc l end size)
  (let (n (load8 NOTED 0))
    (if (= (load8 SIDE 0) 0)
      (do (if (< n MOST-NOTES) (do (store8 (+ JUMP-NOTES (* 16 n)) 0 end) (store8 (+ JUMP-NOTES (* 16 n)) 8 (+ (* 2 l) (= cc ALWAYS) (<< size 32))))) (store8 NOTED 0 (+ n 1)))
      (= (load8 SIDE 0) CALLING)
        (let (m (load8 NOTED 8) at (+ JUMP-NOTES (* 16 (- MOST-NOTES m 1))))
          (do (if (< (+ n m) MOST-NOTES) (do (store8 at 0 end) (store8 at 8 (+ (* 2 l) (= cc ALWAYS) (<< size 32))))) (store8 NOTED 8 (+ m 1)))))))
(def (only-jump to) (and (= (here-at) (load8 (+ JUMP-AT (load8 SIDE 0)) 0)) (= to (+ (here-at) (jump-size)))))
;; Nothing waits for an address in the jump here any more. Something in another text may wait since.
(def (waits-no-more i)
  (if (< i 0) 0 (u< (- (load8 (wait-at i) 0) (here-at)) (jump-size))
    (do (rec go (i (+ i 1)) (if (< i (load8 WAITING-COUNT 0)) (do (copy8 (wait-at (- i 1)) (wait-at i) 4) (go (+ i 1))))) (store8 WAITING-COUNT 0 (- (load8 WAITING-COUNT 0) 1)))
    (waits-no-more (- i 1))))
(def (take-back-jump)
  (do (waits-no-more (- (load8 WAITING-COUNT 0) 1))
      (store8 (+ TEXT-AT (load8 SIDE 0)) 0 (+ (here-at) (jump-size)))
      (if (<= (load8 SIDE 0) CALLING) (let (at (+ NOTED (load8 SIDE 0))) (store8 at 0 (- (load8 at 0) 1))))
      (load8 (+ JUMP-TO (load8 SIDE 0)) 0)))
(def (pages n) (& (+ n (- PAGE 1)) (- 0 PAGE)))
(def (whole-around n) (& (+ n AROUND -1) (- 0 AROUND)))
;; Code made while a program runs has a part of the memory to itself, and each lies right behind the last: a page of its own for each would be half
;; empty, and all entries would lie at one place of their pages, where the machine takes one for another.
(given CODE-SIZE 8)
(given IMAGE-FLOOR 8)
(def (code-base) (+ (table) 0x30000000))
(def MOST-CODE (<< 1 28))
(def (code-fits end) (if (> end MOST-CODE) (wrong "too much code")))
(def (page-opened p)
  (do (if (& p (- PAGE 1)) (if (< (sys 10 (& p (- 0 PAGE)) PAGE 3) 0) (wrong "cannot open machine code"))) p))
(def (code-align) (let (p (code-space 0)) (code-space (- (pages p) p)) (code-space 0)))
(rare (publish from size)
  (let (start (& from (- 0 PAGE)) end (pages (+ from (if size size 1))))
    (if (and (= size 0) (= (& from (- PAGE 1)) 0)) 0
      (let (protected (sys 10 start (- end start) 5))
        (if (< protected 0) protected (flush-exec from size))))))
;; CODE THAT IS REPLACED. Those who call it go to its first instruction, which from now on sends them on. Nothing jumps back into these first bytes.
(rare (sent-on from to)
  (if (!= from to)
    (let (start (& from (- 0 PAGE)))
      (if (< (sys 10 start (- (pages (+ from REST-BYTES)) start) 3) 0) (wrong "cannot open machine code"))
      (jump-over from to)
      (if (< (publish from REST-BYTES) 0) (wrong "cannot publish machine code")))))
;; Functions that are computed in lanes: how many the function at hand has, and the number of the first. Each lies in its rarest text, at the label that
;; has its place among them.
(given LANED 16)
(def (lanes? n) (u< (- n (load8 LANED 0)) (load8 LANED 8)))
;; The table of such a function: eight numbers, eight results, and what doesn't fit into the registers, at most four words of
;; each.
(room LANE-NARROW 8)         ; 1: the one at hand computes numbers of 16 bits, and what it begins with lies where its results will
(def LANE-RESULTS 64)
(def MOST-RESULTS 8)
(def LANE-TABLE 320)
