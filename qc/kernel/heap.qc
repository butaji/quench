; heap.qc: the heap's policy, after layout.qc in every program's prelude. The VM core allocates by bump
; between the state's cursor and limit (writing the header layout.qc declares); when a bump does not
; fit, the core calls heap-refill with the bytes it needs and retries. Refill hands out the next hole:
; a run of lines the last collection left unmarked, or fresh blocks past the frontier. Once the bytes
; handed out since the last collection reach the budget (the bytes the last collection walked: live
; objects and roots, so collecting costs a constant per byte allocated), it collects first: marks from the roots (the
; register and frame stacks, the state's refill closure and the globals range), every object it reaches and the lines the
; object covers, then gives every block with no live line back to the system. Nothing here allocates.
(gc-st (fn (i) (%peek (%add (%state) (%shl i 3)))))
(gc-set (fn (i v) (%poke (%add (%state) (%shl i 3)) v)))
(gc-line (fn (a) (%add (gc-st S-LINES) (%shr (%sub a (gc-st S-HEAP-LO)) LINE-SHIFT))))
(gc-live? (fn (a) (%eq (%peek8 (gc-line a)) (gc-st S-EPOCH))))
(gc-up (fn (n b) (%and (%add n (%sub b 1)) (%neg b))))
(heap-refill
 (fn (n)
   (let ((busy (gc-set S-IN-REFILL 1))
         (due (if (%lt (gc-st S-SPENT) (gc-st S-BUDGET)) 0 (gc-collect)))
         (ok (gc-find n (gc-st S-SCAN))))
     (gc-set S-IN-REFILL (if ok 0 2)))))
; the first hole at or after line address at that holds n bytes; past the frontier, fresh blocks
(gc-find
 (fn (n at)
   (let ((fr (gc-st S-FRONTIER)))
     (if (%lt at fr)
         (if (gc-live? at) (gc-find n (%add at LINE-BYTES))
             (let ((end (gc-hole-end at fr)))
               (if (%le n (%sub end at)) (gc-take at end)
                   (if (%eq end fr) (gc-grow n at) (gc-find n end)))))
         (gc-grow n fr)))))
(gc-hole-end (fn (a fr) (if (%lt a fr) (if (gc-live? a) a (gc-hole-end (%add a LINE-BYTES) fr)) fr)))
(gc-take
 (fn (a end)
   (let ((c (gc-set S-CURSOR a)) (l (gc-set S-LIMIT end)) (s (gc-set S-SCAN end)))
     (gc-set S-SPENT (%add (gc-st S-SPENT) (%sub end a))))))
; the hole from a grows past the frontier to the block boundary after n bytes; 0 when the reserve is spent
(gc-grow
 (fn (n a)
   (let ((end (gc-up (%add a n) BLOCK-BYTES)))
     (if (%lt (gc-st S-HEAP-HI) end) 0
         (let ((f (gc-set S-FRONTIER end))) (gc-take a end))))))
(gc-collect
 (fn ()
   (let ((lo (gc-st S-HEAP-LO)) (fr (gc-st S-FRONTIER)) (lines (gc-st S-LINES))
         (e0 (%add (gc-st S-EPOCH) 1))
         (e (if (%lt EPOCH-MAX e0) (gc-clear (gc-line lo) (gc-line fr)) e0))
         (se (gc-set S-EPOCH e))
         (ms (gc-st S-MARKS))
         (t1 (gc-words (gc-st S-REGS-LO) (%sub (gc-st S-REGS-TOP) 8) ms lo fr lines e))
         (t2 (gc-words (gc-st S-FRAMES-LO) (%sub (gc-st S-FRAMES-TOP) 8) t1 lo fr lines e))
         (t3 (gc-words (%add (%state) (%shl S-REFILL 3)) (%add (%state) (%shl S-OVERFLOW 3)) t2 lo fr lines e))
         (t4 (gc-words (gc-st S-GLOBALS-LO) (%sub (gc-st S-GLOBALS-HI) 8) t3 lo fr lines e))
         (dr (gc-drain t4 ms lo fr lines e))
         (live (gc-release lo fr (gc-line lo) e 0))
         (sl (gc-set S-LIVE live))
         (work (%add live (%add (%sub (gc-st S-REGS-TOP) (gc-st S-REGS-LO)) (%sub (gc-st S-FRAMES-TOP) (gc-st S-FRAMES-LO)))))
         (sb (gc-set S-BUDGET (if (%lt work MIN-BUDGET) MIN-BUDGET work)))
         (ss (gc-set S-SPENT 0))
         (sc (gc-set S-SCAN lo)))
     (gc-set S-GCS (%add 1 (gc-st S-GCS))))))
; past the last epoch the line map starts over: every line unmarked, the epoch 1
(gc-clear (fn (l end) (if (%lt l end) (let ((z (%poke8 l 0))) (gc-clear (%add l 1) end)) 1)))
; marking: the words p..last (addresses), each a value; a pointer into [lo, fr) not yet of epoch e is
; marked, with its lines, and pushed on the mark stack (object addresses as ints) when it has words to
; scan. Each step returns the mark stack's new top.
(gc-words
 (fn (p last top lo fr lines e)
   (if (%le p last)
       (let ((w (%peek p)))
         (gc-words (%add p 8) last
                   (if (%ptr? w) (let ((a (%addr w))) (if (%lt a lo) top (if (%lt a fr) (gc-mark a top lo lines e) top))) top)
                   lo fr lines e))
       top)))
(gc-mark
 (fn (a top lo lines e)
   (let ((h (%peek a)))
     (if (%eq (%shr h HDR-MARK-SHIFT) e) top
         (let ((m (%poke a (%or (%and h HDR-LOW-MASK) (%shl e HDR-MARK-SHIFT))))
               (size (%and (%shr h HDR-SIZE-SHIFT) HDR-SIZE-MASK))
               (l0 (%add lines (%shr (%sub a lo) LINE-SHIFT)))
               (ls (gc-lines l0 (%add lines (%shr (%sub (%add a (%shl size 3)) lo) LINE-SHIFT)) e)))
           (if (%lt K-SCANNED-MAX (%and h 255)) top
               (if (%eq size 0) top (let ((p (%poke top a))) (%add top 8)))))))))
(gc-lines (fn (l last e) (if (%le l last) (let ((m (%poke8 l e))) (gc-lines (%add l 1) last e)) 0)))
(gc-drain
 (fn (top base lo fr lines e)
   (if (%lt base top)
       (let ((t (%sub top 8)) (a (%peek t)))
         (gc-drain (gc-words (%add a 8) (%add a (%shl (%and (%shr (%peek a) HDR-SIZE-SHIFT) HDR-SIZE-MASK) 3)) t lo fr lines e) base lo fr lines e))
       0)))
; every block below the frontier with no line of epoch e goes back to the system; returns the live
; bytes (the lines of epoch e) plus acc
(gc-release
 (fn (b fr l e acc)
   (if (%lt b fr)
       (let ((n (gc-count l (%add l LINES-PER-BLOCK) e 0))
             (r (if (%eq n 0) (%madvise b BLOCK-BYTES) 0)))
         (gc-release (%add b BLOCK-BYTES) fr (%add l LINES-PER-BLOCK) e (%add acc (%shl n LINE-SHIFT))))
       acc)))
(gc-count (fn (l end e n) (if (%lt l end) (gc-count (%add l 1) end e (if (%eq (%peek8 l) e) (%add n 1) n)) n)))
(heap-boot (gc-set S-REFILL heap-refill))
; f, a closure of no operand, runs at a stack overflow (it should escape, as a language error does)
(on-overflow (fn (f) (gc-set S-OVERFLOW f)))
