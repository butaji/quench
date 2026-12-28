;; A PLACE is a number: 0..15 a register for words, 16..31 one for floats, NATIVE + n a word below rsp, VALUES + n a word on the stack of values.
(def RESULT 0)
(def RDX 2)
(def RSP 4)
(def R15 15)      ; the first free word on the stack of values
(def FLOATS 16)
(def NATIVE 0x10000)
(def VALUES 0x20000)

;; Four texts: the usual way, behind it the ways that call something where the others don't, then the rare ones, and last what is rare in those. Each
;; grows downwards.
(def TEXT-SIZE (<< 1 24))
(def CALLING 8)
(def COLD 16)
(def RAREST 24)
(room TEXTS (* 4 TEXT-SIZE))
(room TEXT-AT 32)        ; where each begins now
(room SIDE 8)            ; which one is written: 0, CALLING, COLD or RAREST
(def (text-end side) (+ TEXTS (* (+ side 8) (/ TEXT-SIZE 8))))
(def (text-size side) (- (text-end side) (load8 (+ TEXT-AT side) 0)))
(def (texts-below side) (rec go (s 0 n 0) (if (= s side) n (go (+ s 8) (+ n (text-size s))))))
(def (text-with p) (<< (/ (- p TEXTS 1) TEXT-SIZE) 3))
(def (here-at) (load8 (+ TEXT-AT (load8 SIDE 0)) 0))

(room FRESH-BYTES 8)     ; the lowest words of the frame: `fresh` rows and the saved r15
(def (place-base p) (if (< p VALUES) RSP R15))
(def (disp-of p) (if (< p VALUES) (- 0 (+ (load8 FRESH-BYTES 0) (* 8 (- (+ p 1) NATIVE)))) (* 8 (- p VALUES))))

;; LABELS and what still waits for an address. A label is the place of an instruction in one of the two texts.
(room LABELS (<< 1 20))
(room LABEL-COUNT 8)
(def (label) (let (n (load8 LABEL-COUNT 0)) (store8 LABEL-COUNT 0 (+ n 1)) (store8 (+ LABELS (* 8 n)) 0 0) n))
(def (label-at l) (load8 (+ LABELS (* 8 l)) 0))
(def (label-here l) (store8 JUMP-AT 0 0) (store8 (+ LABELS (* 8 l)) 0 (here-at)))
(room WAITING (<< 1 22))
(room WAITING-COUNT 8)
(def TO-LABEL 0)
(def TO-ADDRESS 1)
(def TO-FUNCTION 2)
(def TO-WORD 3)            ; a word with this value, laid behind the function's code
(def TO-WHOLE 4)           ; this value itself, which may be an address below a tag
(def TO-INDEX 6)           ; an indirect call through a function number
(def TO-FIXED 7)           ; an address used in place
(def TO-NEAR 5)            ; a label, whose distance fits into one byte
(def (small v) (= (>>> (<< v 56) 56) v))
;; A condition's number, or ALWAYS. JUMP-AT, JUMP-TO: the last jump that is always taken, until something stands in front of it.
(def ALWAYS 16)
(room JUMP-AT 8)
(room JUMPS 8)             ; how many have been printed
(room JUMP-TO 8)
;; A branch to an unconditional jump can go straight to its destination.
(def (label-new)
  (if (= (here-at) (load8 JUMP-AT 0)) (load8 JUMP-TO 0) (let (l (label)) (label-here l) l)))

;; THE MEMORY that the row at hand reads or writes: base + index << scale + disp, or with base NOWHERE the address disp, near the code.
(room MEMORY 32)
(def NOWHERE 255)
(def (memory! base index scale disp) (do (store8 MEMORY 0 base) (store8 MEMORY 8 index) (store8 MEMORY 16 scale) (store8 MEMORY 24 disp)))

(def (word-4 v) (= (>>> (<< v 32) 32) v))
