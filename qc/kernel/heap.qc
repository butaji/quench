(K-WEAK 129)
(heap-changes (quote ((heap-weak! b) (heap-behead! b) (heap-inner! b) (gc-zero l) (gc-fill l) (gc-mark-new a lines top) (gc-trace lines top) (gc-lines l) (gc-wait-init fr) (gc-wait fr ka) (gc-wake a) (gc-fired fr) (gc-weak-pairs a) (gc-put! c))))
(K-WAIT 8)
(gc-raw (fn (p) (let ((a (%poke8 (%add p 6) 0))) (%poke8 (%add p 7) 0))))
(gc-blank? (fn (w) (if (%ptr? w) (%eq (%addr w) 0) 0)))
(heap-weak! (fn (b) (let ((a (%addr b)) (h (%word a)) (x (%poke a (%or (%sub h (%and h 255)) K-WEAK)))) b)))
(heap-behead!
 (fn (b k)
   (let ((a (%addr b)) (n (%add a (%shl k 3))) (x (%poke n (%sub (%word a) (%shl k HDR-SIZE-SHIFT))))
          (s (%alloc 1)) (f (%store s 0 b)) (p (%add (%addr s) WORD-BYTES)) (y (%poke p n)) (z (gc-raw p)))
     (%load s 0))))
(heap-inner!
 (fn (b k)
   (let ((a (%addr b)) (p (%add a (%shl (%add k 1) 3))) (y (%poke p a)) (z (gc-raw p))) b)))
(gc-at (fn (i) (%add (%state) (%shl i 3))))
(gc-st (fn (i) (%word (gc-at i))))
(gc-set (fn (i v) (%poke (gc-at i) v)))
(gc-set-at (fn (i a) (let ((x (gc-set i a))) (gc-raw (gc-at i)))))
(gc-fins (fn () (%peek (gc-at S-FIN-READY))))
(gc-new-fins (fn () (%peek (gc-at S-FIN-NEW))))
(gc-hook (fn () (%peek (gc-at S-HOOK))))
(gc-on-probe (fn () (%peek (gc-at S-PROBE))))
(gc-no-room (fn () (%peek (gc-at S-NOMEM))))
(gc-watch (fn () (%peek (gc-at S-WATCH))))
(gc-types (quote ((sig gc-hook (-> () (or float (-> () int)))) (sig gc-on-probe (-> () (or float (-> () int)))) (sig gc-watch (-> () (or float (-> () int)))) (sig gc-no-room (-> () (or float (-> (int) int)))))))
(gc-line (fn (a) (%add (gc-st S-LINES) (%shr (%sub a (gc-st S-HEAP-LO)) LINE-SHIFT))))
(gc-up (fn (n b) (%and (%add n (%sub b 1)) (%sub 0 b))))
(heap-refill
 (fn (n)
   (let ((busy (gc-set S-IN-REFILL 1)) (left (gc-leave (gc-st S-CURSOR) (gc-st S-LIMIT))))
     (if (%lt (gc-st S-SPENT) (gc-st S-LOOK)) (gc-room n 0) (gc-room n (gc-due))))))
;; Compiled code asks for N bytes that do not fit.
(heap-made
 (fn (n)
   (let ((big (if (%lt (%shl HDR-SIZE-MASK 3) n) (os-die (%symcat (quote "an object is past the largest size, ") (%sys-text n))) 0)) (r (if (%eq (gc-st S-IN-REFILL) 0) (heap-refill n) 0)) (z (seg-room-shut)) (at (gc-st S-CURSOR)) (end (%add at n)))
     (if (%le end (gc-st S-LIMIT))
         (let ((c (gc-set-at S-CURSOR end)) (m (gc-set S-ALLOCATED (%add (gc-st S-ALLOCATED) (%shr n 3)))) (h (%poke at (%or (%shl (%sub (%shr n 3) 1) HDR-SIZE-SHIFT) K-BLOCK)))) at)
         (let ((busy (gc-st S-IN-REFILL))) (if (%eq busy 0) (heap-made n) (os-dies (if (%eq busy 1) (quote "the collector allocated") (quote "the heap reserve is spent")))))))))
(gc-room
 (fn (n due)
   (let ((lo (gc-st S-HEAP-LO)) (ls (gc-st S-LINES)) (scan (gc-st S-SCAN)) (fr (gc-st S-FRONTIER)) (le (%add ls (%shr (%sub fr lo) LINE-SHIFT)))
         (ok (if (%lt scan fr) (gc-find n (%add ls (%shr (%sub scan lo) LINE-SHIFT)) lo ls le) (gc-end n lo ls le))))
     (if ok (let ((r (gc-set S-IN-REFILL 0))) (gc-ready due)) (gc-short n)))))
(gc-due
 (fn ()
   (let ((full (if (%lt (gc-st S-SPENT) (gc-st S-BUDGET)) 0 (if (%eq (gc-st S-QUIET) 0) (gc-exact) 0)))
         (next (%add (gc-st S-SPENT) LOOK-BYTES)) (most (gc-st S-BUDGET)) (s (gc-set S-LOOK (if (%lt most next) most next)))) 1)))
;; What a finalizer can see is exact: when a young collection finds dead objects that have one, everything is collected first. Those found earlier may wait long: JS calls them when it is idle.
(gc-exact (fn () (if (%eq (gc-collect) 0) (let ((a (gc-set S-MINORS 0)) (d (gc-collect))) 1) 1)))
;; No room: everything is collected, and the search starts at the first line again.
(gc-short
 (fn (n)
   (if (%eq (gc-st S-QUIET) 0)
       (let ((a (gc-set S-MINORS 0)) (c (gc-collect)) (ls (gc-st S-LINES)))
         (if (gc-find n ls (gc-st S-HEAP-LO) ls (gc-line (gc-st S-FRONTIER))) (let ((r (gc-set S-IN-REFILL 0))) (gc-ready 1)) (gc-spent n)))
       (gc-spent n))))
(gc-ready (fn (due) (if (%eq due 0) (if (%null? (gc-fins)) 0 (gc-run (gc-hook))) (let ((p (gc-probed)) (w (gc-run (gc-watch)))) (gc-run (gc-hook))))))
(gc-probed (fn () (if (%eq (gc-st S-PROBED) 1) (let ((x (gc-set S-PROBED 2))) (gc-run (gc-on-probe))) 0)))
(gc-run (fn (h) (if (%ptr? h) (h) 0)))
;; The room at hand went back to the scan when the search began, so it counts as full: else its lines are given out twice.
(gc-spent
 (fn (n)
   (let ((h (gc-no-room)) (full (gc-set-at S-CURSOR (gc-st S-LIMIT))))
     (if (%ptr? h) (let ((a (gc-set S-IN-REFILL 0)) (b (gc-set S-QUIET 0))) (h n))
         (gc-set S-IN-REFILL 2)))))
(gc-lines-full (fn (e) (%mul e 1103823438081)))
(gc-used-end (fn (l full) (if (%eq (%word l) full) (gc-used-end (%add l 6) full) (if (%lt 0 (%peek8 l)) (gc-used-end (%add l 1) full) l))))
;; A gap under twelve lines is passed over: opening it costs more than the room it gives. A word shows six lines at once; the search
;; goes on behind the last used one of the twelve, so no line of a full stretch is looked at alone.
(gc-hole (fn (l) (let ((v (%word (%add l 6)))) (if (%eq v 0) (let ((w (%word l))) (if (%eq w 0) l (gc-hole (%add l (gc-past w))))) (gc-hole (%add l (%add 6 (gc-past v))))))))
;; A heap that already has room for what lives and for what it may still take looks a second time before it grows, for the gaps that were passed over: free runs of six to eleven lines. A longer
;; run may hold what was allocated since the collection, whose lines have no mark yet; so may what follows S-START, and what lies before S-BIG's new place.
(gc-end
 (fn (n lo ls le)
   (if (if (%eq (gc-st S-SLIT) 0) (%lt (%add (gc-st S-LIVE) (gc-st S-BUDGET)) (%shl (%sub le ls) LINE-SHIFT)) #f)
       (let ((s (gc-set S-SLIT 1)) (b (gc-set S-BIG (gc-st S-FRONTIER)))) (gc-find n (if (%lt lo (gc-st S-START)) (gc-free-end (gc-line (gc-st S-START)) le) ls) lo ls le))
       (let ((s (gc-set S-SLIT 2))) (gc-grow n (gc-st S-FRONTIER))))))
;; The gaps of six to eleven lines: a smaller one costs more than it gives on any look.
(gc-slit
 (fn (l le)
   (if (%lt l le)
       (let ((w (%word l)))
         (if (%eq w 0) (let ((e (gc-free-end l le))) (if (if (%lt e le) (%lt e (%add l 12)) #f) l (gc-slit e le)))
             (gc-slit (%add l (gc-past w)) le)))
       le)))
(gc-past (fn (w) (if (%lt 0xffffffffff w) 6 (if (%lt 0xffffffff w) 5 (if (%lt 0xffffff w) 4 (if (%lt 0xffff w) 3 (if (%lt 0xff w) 2 1)))))))
;; Long gaps are walked 48 lines at once, their rest six lines and then one at a time.
(gc-free-end
 (fn (l le)
   (if (%lt (%add l 47) le)
       (if (%eq (%or (%or (%or (%word l) (%word (%add l 6))) (%or (%word (%add l 12)) (%word (%add l 18)))) (%or (%or (%word (%add l 24)) (%word (%add l 30))) (%or (%word (%add l 36)) (%word (%add l 42))))) 0)
           (gc-free-end (%add l 48) le) (gc-free-six l le))
       (gc-free-six l le))))
(gc-free-six (fn (l le) (if (%lt (%add l 5) le) (let ((w (%word l))) (if (%eq w 0) (gc-free-six (%add l 6) le) (%add l (gc-first w)))) (gc-free-next l le))))
(gc-first (fn (w) (if (%eq (%and w 0xffffff) 0) (if (%eq (%and w 0xffffffff) 0) (if (%eq (%and w 0xffffffffff) 0) 5 4) 3) (if (%eq (%and w 0xffff) 0) 2 (if (%eq (%and w 0xff) 0) 1 0)))))
(gc-free-next (fn (l le) (if (%lt l le) (if (%lt 0 (%peek8 l)) l (gc-free-next (%add l 1) le)) le)))
(gc-find ;; looks no further into a hole than the room that is left: a taken hole counts as spent
 (fn (n from lo ls le)
   (let ((l (if (%eq (gc-st S-SLIT) 1) (gc-slit from le) (gc-hole from))))
     (if (%lt l le)
         (let ((most (%add l (%shr (gc-up (gc-larger n (gc-larger GROW-BYTES (%sub (gc-st S-BUDGET) (gc-st S-SPENT)))) LINE-BYTES) LINE-SHIFT)))
               (e (gc-free-end (%add l 1) (gc-smaller most le))) (a (%add lo (%shl (%sub l ls) LINE-SHIFT))) (room (%shl (%sub e l) LINE-SHIFT)) (own (if (%eq e le) (gc-tail room) room)))
           (if (%le n own) (gc-take a (%add a room))
               (if (%eq e le) (gc-grow (%add n (%sub room own)) a)
                   (let ((s (gc-set S-SCAN a)) (b (%add ls (%shr (%sub (gc-st S-BIG) lo) LINE-SHIFT)))) (gc-find-big n (if (%lt b e) e b) lo ls le)))))
         (gc-end n lo ls le)))))
;; A gap under twelve lines at the frontier looks long, as the lines behind it are free: it is given out only together with new room,
;; or a large block placed behind it would make it look like a gap that was passed over.
(gc-tail (fn (room) (if (%lt room (%mul 12 LINE-BYTES)) 0 room)))
(gc-leave
 (fn (at end)
   (if (if (%lt end (%add at HOLE-ROOM)) 1 (if (%eq end (gc-st S-SCAN)) 0 1)) (gc-set S-LOST (%add (gc-st S-LOST) (%sub end at)))
       (let ((a (gc-up at LINE-BYTES)) (s (gc-set S-SCAN a)) (l (gc-set S-LOST (%add (gc-st S-LOST) (%sub a at))))) (gc-set S-SPENT (%sub (gc-st S-SPENT) (%sub end a)))))))
;; A block of twelve lines and more does not look into the gaps that are shorter than that.
(gc-find-big
 (fn (n from lo ls le)
   (let ((l (if (%lt n (%mul 12 LINE-BYTES)) (gc-used-end from (gc-lines-full (gc-st S-EPOCH))) (gc-hole from))))
     (if (%lt l le)
         (let ((most (%add l (%shr (gc-big-room n) LINE-SHIFT))) (e (gc-free-end (%add l 1) (if (%lt most le) most le)))
               (a (%add lo (%shl (%sub l ls) LINE-SHIFT))) (room (%shl (%sub e l) LINE-SHIFT)))
           (if (%le n room) (gc-take-big n a (%add a room))
               (if (%eq e le) (gc-grow-big n a) (gc-find-big n e lo ls le))))
         (gc-grow-big n (gc-st S-FRONTIER))))))
(gc-grow-big
 (fn (n a) (let ((scan (gc-st S-SCAN))) (if (%eq (gc-grow n a) 0) 0 (let ((s (gc-set S-SCAN scan)) (all (gc-st S-LIMIT)) (end (gc-smaller all (%add a (gc-big-room n)))) (u (gc-set S-SPENT (%sub (gc-st S-SPENT) (%sub all end))))) (gc-own n a end))))))
;; A very large object gets no room beside it: small objects that stay there would leave the hole too small for the next one.
(gc-big-room (fn (n) (gc-up (if (%lt n GROW-BYTES) (%add n HOLE-ROOM) n) LINE-BYTES)))
(gc-take-big (fn (n a end) (let ((scan (gc-st S-SCAN)) (t (gc-take a end)) (s (gc-set S-SCAN scan))) (gc-own n a end))))
(gc-own (fn (n a end) (let ((b (gc-set S-BIG end)) (lim (gc-set-at S-LIMIT (if (%lt n GROW-BYTES) end (%add a n)))) (l (gc-st S-LOG)) (x (%poke l (%add a LOG-BIG))) (y (%poke (%add l 8) end)) (z (gc-set-at S-LOG (%add l 16)))) (gc-own-lines (gc-line a) (gc-line end)))))
(gc-own-lines (fn (l end) (if (%lt l end) (let ((s (%poke8 l 1))) (gc-own-lines (%add l 1) end)) 1)))
(gc-grow
 (fn (n a)
   (let ((end (gc-up (%add a n) GROW-BYTES)))
     (if (%lt (gc-st S-HEAP-HI) end) 0
         (let ((t (%madvise (%sub end GROW-BYTES) GROW-BYTES ADVISE-FILL)) (f (gc-set S-FRONTIER end)) (p (if (%lt (%add (gc-st S-HEAP-LO) HEAP-FIRST) end) (if (%eq (gc-st S-PROBED) 0) (gc-set S-PROBED 1) 0) 0))) (gc-take a end))))))
(gc-take
 (fn (a end)
   (let ((c (gc-set-at S-CURSOR a)) (l (gc-set-at S-LIMIT end)) (s (gc-set S-SCAN end)))
     (gc-set S-SPENT (%add (gc-st S-SPENT) (%sub end a))))))
(gc-collect
 (fn ()
   (let ((lo (gc-st S-HEAP-LO)) (fr (gc-st S-FRONTIER)) (lines (gc-st S-LINES))
         (minors (gc-st S-MINORS)) (all (%lt minors 1)) (log (%add (gc-st S-MARKS) 8)) (logged (gc-st S-LOG)) (was (gc-st S-LIVE)) (ready (gc-fins))
         (e0 (%add (gc-st S-EPOCH) 1))
         (e (if all (if (%lt EPOCH-MAX e0) 1 e0) (gc-st S-EPOCH)))
         (cl (if all (gc-zero lines (gc-line fr)) (gc-big-free log logged)))
         (z (if all (let ((big (gc-larger fr (%add (gc-st S-HEAP-LO) LARGE-FROM))) (h (%madvise big (%sub (gc-st S-HEAP-HI) big) ADVISE-LARGE))) (gc-set S-LIVE 0)) 0))
         (se (gc-set S-EPOCH e))
         (wz (%poke (gc-weak-cnt) 0))
         (ms (if all log logged))
         (t0 (if all (if (%lt 1 (gc-st S-BITS)) (let ((r (gc-old-marks log logged lo e))) (gc-old ms lo fr lines e)) 0)
                 (gc-trace 8 0 (gc-changed log logged ms lo lines e) ms lo fr lines e)))
         (lz (gc-set-at S-LOG log))
         (t1 (gc-stack (%here) ms lo fr lines e))
         (t3 (gc-words (gc-at S-REFILL) (gc-at S-WATCH) ms lo fr lines e)) (tf (gc-words (gc-at S-FAR) (gc-at S-ARGV) ms lo fr lines e)) (tn (gc-words (gc-at S-TEXTS) (gc-at S-RAN) ms lo fr lines e))
         (t4 (gc-globals (gc-st S-GLOBALS-LO) (gc-st S-GLOBALS-HI) ms lo fr lines e))
         (held (gc-st S-LIVE))
         (t5 (gc-words (gc-at S-FIN-READY) (gc-at S-FIN-READY) ms lo fr lines e))
         (fin (gc-fin-scan (gc-new-fins) (quote ()) (gc-fins) (gc-fins) ms lo fr lines e))
         (dying (%sub (gc-st S-LIVE) held))
         (wr (gc-wait-init fr))
         (eph (gc-eph-all 0 ms lo fr lines e))
         (wcz (gc-zero fr (gc-rec fr (%word fr))))
         (wcl (gc-weak-clear 0 (%word (gc-weak-cnt)) ms lo fr lines e))
         (own (%sub (gc-st S-LIVE) dying))
         (alone (if all (gc-older own) (gc-younger minors (gc-larger 0 (%sub (gc-st S-LIVE) was)) (gc-st S-SPENT) own (gc-st S-KEPT))))
         (sb (gc-set S-BUDGET (if (%eq alone 0) (gc-young-room own (gc-st S-KEPT) (gc-st S-FLOOR)) (if all (gc-full-room own (gc-st S-FLOOR)) (gc-larger (gc-st S-FLOOR) (gc-rest-room own (gc-st S-KEPT)))))))
         (start (gc-larger (gc-st S-START) lo)) (base (gc-up start BLOCK-BYTES))
         (rel (if all (gc-release base fr (gc-line base) sb base) 0))
         (ss (gc-set S-SPENT 0)) (sl (gc-set S-LOST 0)) (sk (gc-set S-LOOK 0))
         (sb2 (gc-set S-BIG start))
         (s2 (gc-set S-SECOND 0)) (s3 (gc-set S-RESULT 0))
         (sc (gc-set S-SCAN start)) (sw (gc-set S-SLIT 0)))
     (let ((n (gc-set S-GCS (%add 1 (gc-st S-GCS))))) (if all (if (%eq (gc-st S-BITS) 1) (gc-seal) 1) (%eq? (gc-fins) ready))))))
(MINORS-MOST 64)
(DULL-MOST 16)
(YOUNG-ROOM 2097152)
(gc-larger (fn (a b) (if (%lt a b) b a)))
(gc-smaller (fn (a b) (if (%lt a b) a b)))
(gc-few (fn (work) (%add (%mul 4 work) SMALL-ROOM)))
;; The heap grows to what a full collection would let it grow to: what young ones left behind is taken from the room.
(gc-rest-room (fn (own kept) (%sub (gc-full-room kept 0) (gc-larger 0 (%sub own kept)))))
(gc-young-room (fn (own kept floor) (gc-larger floor (gc-smaller (gc-larger (%shr kept 1) YOUNG-ROOM) (gc-rest-room own kept)))))
(ROOM-WHOLE 33554432)
;; A large heap gets less room for what it keeps: of the work past ROOM-WHOLE only a part counts.
(gc-paced (fn (work) (if (%lt work ROOM-WHOLE) work (%add ROOM-WHOLE (%shr (%sub work ROOM-WHOLE) 2)))))
(gc-full-room (fn (kept floor) (let ((work (gc-paced (%mul kept (gc-st S-PACE))))) (gc-larger floor (gc-larger work (gc-smaller YOUNG-ROOM (gc-few work)))))))
;; Both say whether the next collection is a full one with the room of a full one. That is so for a while, twice as long each time,
;; after a young collection that did not pay. Full collections alone trace KEPT per ROOM; young ones trace what is new, once when
;; it is young and again in the full collections its growth brings about: they pay when grown / spent < kept / (room + kept).
(gc-younger
 (fn (minors grown spent live kept)
   (if (%lt (%mul (%shr spent 10) (%shr kept 10)) (%mul (%shr grown 10) (%shr (%add kept (gc-full-room kept (gc-st S-FLOOR))) 10)))
       (let ((n (gc-larger 1 (gc-smaller DULL-MOST (%mul 2 (gc-st S-DULL))))) (x (gc-set S-DULL n)) (y (gc-set S-ALONE n)) (z (gc-set S-MINORS 0))) 0)
       (let ((x (gc-set S-DULL 0)) (last (%lt (gc-rest-room live kept) (gc-larger GROW-BYTES (%shr kept 2)))) (y (gc-set S-MINORS (if last 0 (%sub minors 1))))) (if last 1 0)))))
(gc-older
 (fn (kept)
   (let ((k (gc-set S-KEPT kept)) (n (gc-st S-ALONE)))
     (if (%lt 0 n) (let ((x (gc-set S-ALONE (%sub n 1))) (y (gc-set S-MINORS 0))) 1)
         (let ((y (gc-set S-MINORS MINORS-MOST))) 0)))))
(gc-big-free
 (fn (p end)
   (if (%lt p end)
       (let ((a (%word p)))
         (if (%eq (%and a LOG-BIG) 0) (gc-big-free (%add p 8) end)
             (let ((z (gc-lines (gc-line (%sub a LOG-BIG)) (%sub (gc-line (%word (%add p 8))) 1) 0))) (gc-big-free (%add p 16) end))))
       0)))
(gc-changed
 (fn (p end top lo lines e)
   (if (%lt p end)
       (let ((a (%word p)))
         (if (%eq (%and a (%or LOG-BIG LOG-SLOT)) 0)
             (if (%lt a lo) (gc-changed (%add p 8) end (gc-mark-old a (%word a) top e) lo lines e)
             (let ((h (%word a)) (lv (gc-set S-LIVE (%sub (gc-st S-LIVE) (%add (gc-size h) 8))))) (gc-changed (%add p 8) end (gc-mark-new a h top lo lines e) lo lines e)))
             (if (%eq (%and a LOG-SLOT) 0) (gc-changed (%add p 16) end top lo lines e)
                 (let ((at (%sub a LOG-SLOT))) (gc-changed (%add p 8) end (gc-trace at at top top lo (gc-st S-FRONTIER) lines e) lo lines e)))))
       top)))
(gc-mark-old
 (fn (a h top e)
   (let ((m (%poke a (%or (%and h HDR-LOW-MASK) (%shl e HDR-MARK-SHIFT)))) (k (%and h 255)))
     (if (%lt K-SCANNED-MAX k) (if (%eq k K-WEAK) (let ((w (gc-weak-push a))) top) top)
         (if (%eq (gc-size h) 0) top (let ((p (%poke top a))) (%add top 8)))))))
(gc-old-marks
 (fn (p end lo e)
   (if (%lt p end)
       (let ((a (%word p)))
         (if (%eq (%and a LOG-BIG) 0)
             (let ((m (if (%lt a lo) (if (%eq (%and a LOG-SLOT) 0) (%poke a (%or (%and (%word a) HDR-LOW-MASK) (%shl e HDR-MARK-SHIFT))) 0) 0))) (gc-old-marks (%add p 8) end lo e))
             (gc-old-marks (%add p 16) end lo e)))
       0)))
;; The stack is its own list of roots: behind each call that may collect lies the map of the caller's frame, as an instruction that does nothing (qs-held.qc).
;; SP is where a frame lies, and the word below it is where its call goes on. S is the segment it lies in, or 0. A frame without a map is a fault of the printer.
(MAP-CODE 169)
;; A program the seed walks has no frames: its roots are the program's words.
(gc-stack (fn (sp ms lo fr lines e) (if (%eq sp 0) 0 (let ((a (gc-asked (gc-st S-ASKED) ms lo fr lines e))) (gc-frames sp (gc-st S-SEG) 1 ms lo fr lines e)))))
;; What a frame holds, words from P to LAST. An image is sealed by the same walk: it has no LINES, and what is found goes to its bits.
(gc-found (fn (p last ms lo fr lines e) (if (%eq lines 0) (gc-seal-words p last ms ms lo fr e) (gc-words p last ms lo fr lines e))))
;; What %seg-ask gives in a segment is a root of its own, at the word the segment is named by.
(gc-asked (fn (s ms lo fr lines e) (gc-found s s ms lo fr lines e)))
(gc-frames
 (fn (sp s up ms lo fr lines e)
   (let ((at (%word (%sub sp 8))))
     (if (%eq (%peek8 at) MAP-CODE)
         (let ((m (%and (%word (%add at 1)) 4294967295)) (way (%and m 3)) (size (%add sp (%shl (%and (%shr m 2) 8191) 3))))
           (if (%eq way 2) (gc-frames-up (%word (%add sp (%shl (gc-lowest (%shr m 16) 0) 3))) s up ms lo fr lines e)
               (let ((from (if (%eq way 1) 20 16)) (next (%add sp (%shl (%sub 31 from) 3)))
                      (a (gc-places (%shr (%and m 2147483647) from) sp ms lo fr lines e))
                      (b (if (%lt m 2147483648) 0
                             (if (%eq (%and m 32768) 0) (gc-map-more at 1 next ms lo fr lines e)
                                 (let ((h (gc-map-word at 1)) (w (gc-found sp (%add sp (%shl (%sub (%and h 2147483647) 1) 3)) ms lo fr lines e))) (if (%lt h 2147483648) 0 (gc-map-more at 2 next ms lo fr lines e)))))))
                 (gc-frames (%add (if (%eq way 1) (%add (%word size) (%shl (%and (%shr m 16) 15) 3)) size) 8) s up ms lo fr lines e))))
         (os-dies (quote "the stack holds a frame without a map"))))))
(gc-map-word (fn (at i) (%and (%word (%add at (%add 1 (%mul 5 i)))) 4294967295)))
(gc-map-more
 (fn (at i p ms lo fr lines e)
   (let ((m (gc-map-word at i)) (a (gc-places (%and m 2147483647) p ms lo fr lines e)))
     (if (%lt m 2147483648) 0 (gc-map-more at (%add i 1) (%add p 248) ms lo fr lines e)))))
(gc-places
 (fn (bits p ms lo fr lines e)
   (if (%eq bits 0) 0
       (let ((a (if (%eq (%and bits 1) 0) 0 (gc-found p p ms lo fr lines e)))) (gc-places (%shr bits 1) (%add p 8) ms lo fr lines e)))))
(gc-lowest (fn (bits n) (if (%eq (%and bits 1) 1) n (gc-lowest (%shr bits 1) (%add n 1)))))
;; Code entered from outside: it goes on in the frame that entered it, when that one lies in the same segment, and else in the one the segment was entered from. A segment that waits ends here.
(gc-frames-up
 (fn (sp s up ms lo fr lines e)
   (if (if (%eq s 0) (%lt 0 sp) (if (%lt sp s) (%lt (%sub s SEG-BYTES) sp) 0)) (gc-frames sp s up ms lo fr lines e)
       (if (if (%eq s 0) 1 (%eq up 0)) 0
           (let ((a (gc-asked (seg-of s SEG-UP-ASKED) ms lo fr lines e))) (gc-frames (%add (seg-of s SEG-UP-SP) 56) (seg-of s SEG-NEXT) 1 ms lo fr lines e))))))
(gc-zero (fn (l end) (if (%lt l end) (let ((y (%poke l 0)) (z (gc-raw l))) (gc-fill l end (%peek l))) 0)))
(gc-fill (fn (l end w) (if (%lt l end) (let ((a (%poke l w)) (b (%poke (%add l 8) w)) (c (%poke (%add l 16) w)) (d (%poke (%add l 24) w))) (gc-fill (%add l 32) end w)) 0)))
(gc-globals
 (fn (from to top lo fr lines e)
   (if (%eq from 0) top (gc-globals (%word from) (%word (%add from 8)) (gc-words from (%sub to 8) top lo fr lines e) lo fr lines e))))
(statics-next (fn () (gc-st S-STATICS)))
(code-next (fn () (gc-st S-CODE-NEXT)))
(gc-size (fn (h) (%shl (%and (%shr h HDR-SIZE-SHIFT) HDR-SIZE-MASK) 3)))
(gc-trace
 (fn (p last top base lo fr lines e)
   (if (%le p last)
       (let ((a (%addr (%peek p))) (next (%add p 8)))
         (if (if (%lt a lo) 0 (%lt a fr))
             (let ((h (%word a)))
               (if (%eq (%shr h HDR-MARK-SHIFT) e) (gc-trace next last top base lo fr lines e)
                   (let ((k (%and h 255)) (n (%shl (%and (%shr h HDR-SIZE-SHIFT) HDR-SIZE-MASK) 3)) (off (%sub a lo)) (l (%shr off LINE-SHIFT)) (l1 (%shr (%add off n) LINE-SHIFT)))
                     (if (%and (%le k K-SCANNED-MAX) (%lt (%sub l1 l) 2))
                         (let ((m (%poke a (%or (%and h HDR-LOW-MASK) (%shl e HDR-MARK-SHIFT)))) (ls (%poke8 (%add lines l) e)) (le (%poke8 (%add lines l1) e)) (lp (%add (%state) (%shl S-LIVE 3))) (lv (%poke lp (%add (%word lp) (%add n 8)))) (t (%poke top a)))
                           (gc-trace next last (%add top 8) base lo fr lines e))
                         (let ((t (gc-mark-new a (if (%eq k K-WAIT) (gc-wake a h) h) top lo lines e)))
                           (gc-trace next last t base lo fr lines e))))))
             (gc-trace next last top base lo fr lines e)))
       (if (%lt base top)
           (let ((t (%sub top 8)) (a (%word t)))
             (gc-trace (%add a 8) (%add a (gc-size (%word a))) t base lo fr lines e))
           top))))
(gc-words (fn (p last ms lo fr lines e) (gc-trace p last ms ms lo fr lines e)))
(gc-mark-new
 (fn (a h top lo lines e)
   (let ((m (%poke a (%or (%and h HDR-LOW-MASK) (%shl e HDR-MARK-SHIFT)))) (n (gc-size h)) (off (%sub a lo))
         (l0 (%shr off LINE-SHIFT)) (l1 (%shr (%add off n) LINE-SHIFT))
         (ls (if (%eq l0 l1) (%poke8 (%add lines l0) e) (gc-lines (%add lines l0) (%add lines l1) e)))
         (lp (%add (%state) (%shl S-LIVE 3))) (lv (%poke lp (%add (%word lp) (%add n 8)))) (k (%and h 255)))
     (if (%lt K-SCANNED-MAX k) (if (%eq k K-WEAK) (let ((r (gc-weak-push a))) top)
             (if (%eq k K-KONT) (gc-kont (%word (%add a 8)) top lo lines e) top))
         (if (%eq n 0) top (let ((p (%poke top a))) (%add top 8)))))))
;; What a continuation holds is the segment that waits for it, or nothing once it went on.
(gc-kont
 (fn (s top lo lines e)
   (if (%eq s 0) top
       (let ((sp (%add (seg-of s SEG-SP) 56)) (fr (gc-st S-FRONTIER)) (held (gc-set S-LIVE (%add (gc-st S-LIVE) (%add (%sub (seg-limit s) sp) SEG-TOUCH))))
             (a (gc-asked s top lo fr lines e)) (b (gc-frames sp s 0 top lo fr lines e)))
         top))))
(gc-lines (fn (l last e) (if (%le l last) (let ((m (%poke8 l e))) (gc-lines (%add l 1) last e)) 0)))
(gc-release
 (fn (b fr l keep from)
   (if (%lt b fr)
       (let ((next (%add b BLOCK-BYTES)) (after (%add l LINES-PER-BLOCK)))
         (if (gc-empty? l after)
             (if (%lt 0 keep) (gc-release next fr after (%sub keep BLOCK-BYTES) next) (gc-release next fr after keep from))
             (let ((g (gc-give from b))) (gc-release next fr after keep next))))
       (let ((g (gc-give from fr))) (gc-set S-FRONTIER from)))))
(gc-give (fn (from to) (if (%lt from to) (%madvise from (%sub to from) ADVISE-GIVE) 0)))
(gc-empty?
 (fn (l end)
   (if (%lt l end)
       (if (if (gc-blank? (%peek l)) (if (gc-blank? (%peek (%add l 8))) (if (gc-blank? (%peek (%add l 16))) (gc-blank? (%peek (%add l 24))) 0) 0) 0)
           (gc-empty? (%add l 32) end) 0) 1)))
(gc-weak-cnt (fn () (%add (gc-st S-MARKS) (%sub (%shr (%sub (gc-st S-HEAP-HI) (gc-st S-HEAP-LO)) 1) 8))))
(gc-weak-push
 (fn (a)
   (let ((c (gc-weak-cnt)) (n (%word c)) (s (%poke (%sub c (%shl (%add n 1) 3)) a)))
     (%poke c (%add n 1)))))
(gc-weak-at (fn (i) (%word (%sub (gc-weak-cnt) (%shl (%add i 1) 3)))))
(gc-weak-size (fn (a) (%and (%shr (%word a) HDR-SIZE-SHIFT) HDR-SIZE-MASK)))
(gc-slot (fn (a j) (%add a (%shl (%add j 1) 3))))
(gc-marked?
 (fn (w lo fr e)
   (let ((a (%addr w))) (if (%lt a lo) 1 (if (%lt a fr) (%eq (%shr (%word a) HDR-MARK-SHIFT) e) 1)))))
(gc-mark-slot
 (fn (p ms lo fr lines e)
   (if (gc-marked? (%peek p) lo fr e) 0
       (let ((t (gc-words p p ms lo fr lines e))) 1))))
(gc-str?
 (fn (w lo fr)
   (let ((a (%addr w))) (if (%lt a lo) 0 (if (%lt a fr) (%eq (%and (%word a) 255) K-STR) 0)))))
(gc-keep-str
 (fn (p ms lo fr lines e)
   (if (gc-str? (%peek p) lo fr) (gc-mark-slot p ms lo fr lines e) 0)))
(gc-live?
 (fn (w lo fr e)
   (if (gc-marked? w lo fr e) 1 (gc-str? w lo fr))))
(gc-keep-pair
 (fn (kp vp ms lo fr lines e)
   (%or (gc-keep-str kp ms lo fr lines e) (gc-keep-str vp ms lo fr lines e))))
(gc-eph-mode
 (fn (a k mode ms lo fr lines e)
   (if (%eq mode 1)
       (let ((w (%peek (gc-slot a k))))
         (if (gc-live? w lo fr e) (gc-mark-slot (gc-slot a (%add k 1)) ms lo fr lines e) (gc-wait (%addr w) (gc-slot a (%add k 1)) fr)))
       (if (%eq mode 2) (gc-mark-slot (gc-slot a k) ms lo fr lines e) 0))))
(gc-eph-pairs
 (fn (a k size mode ms lo fr lines e)
   (if (%lt (%add k 1) size)
       (let ((x (gc-eph-mode a k mode ms lo fr lines e)) (y (gc-fired ms lo fr lines e)))
         (gc-eph-pairs a (%add k 2) size mode ms lo fr lines e))
       0)))
(gc-eph-all
 (fn (i ms lo fr lines e)
   (if (%lt i (%word (gc-weak-cnt)))
       (let ((a (gc-weak-at i)) (size (gc-weak-size a))
             (x (if (%lt 0 size) (gc-eph-pairs a 1 size (%word (gc-slot a 0)) ms lo fr lines e) 0)))
         (gc-eph-all (%add i 1) ms lo fr lines e))
       0)))
(gc-rec (fn (fr j) (%add fr (%add 16 (%shl j 5)))))
(gc-wait-init (fn (fr) (let ((x (%poke fr 0))) (%poke (%add fr 8) -1))))
(gc-wait-of (fn (h) (%and (%shr h HDR-SIZE-SHIFT) HDR-SIZE-MASK)))
(gc-wait
 (fn (ka p fr)
   (let ((h (%word ka)) (n (%word fr)) (r (gc-rec fr n))
         (old (%eq (%and h 255) K-WAIT))
         (x (%poke r (if old (%word (gc-rec fr (gc-wait-of h))) h)))
         (y (%poke (%add r 8) p))
         (z (%poke (%add r 16) (if old (gc-wait-of h) -1)))
         (c (%poke fr (%add n 1))))
     (%poke ka (%or (%sub h (%and h HDR-LOW-MASK)) (%or (%shl n HDR-SIZE-SHIFT) K-WAIT))))))
(gc-wake
 (fn (a h)
   (let ((fr (gc-st S-FRONTIER)) (j (gc-wait-of h)) (r (gc-rec fr j)) (h0 (%word r))
         (x (%poke a h0)) (y (%poke (%add r 24) (%word (%add fr 8)))) (z (%poke (%add fr 8) j)))
     h0)))
(gc-fired
 (fn (ms lo fr lines e)
   (let ((j (%word (%add fr 8))))
     (if (%lt j 0) 0
         (let ((x (%poke (%add fr 8) (%word (%add (gc-rec fr j) 24)))) (y (gc-wake-vals j ms lo fr lines e)))
           (gc-fired ms lo fr lines e))))))
(gc-wake-vals
 (fn (j ms lo fr lines e)
   (if (%lt j 0) 0
       (let ((r (gc-rec fr j)) (m (gc-mark-slot (%word (%add r 8)) ms lo fr lines e)))
         (gc-wake-vals (%word (%add r 16)) ms lo fr lines e)))))
(gc-dead?
 (fn (k v mode lo fr e)
   (if (%null? k) 0 (gc-dead-mode? k v mode lo fr e))))
(gc-dead-mode?
 (fn (k v mode lo fr e)
   (if (%eq mode 1) (if (gc-live? k lo fr e) 0 1)
       (if (%eq mode 2) (if (gc-live? v lo fr e) 0 1)
           (if (%eq mode 3) (if (gc-live? k lo fr e) (if (gc-live? v lo fr e) 0 1) 1) 0)))))
(gc-weak-pairs
 (fn (a k size mode ms lo fr lines e)
   (if (%lt (%add k 1) size)
       (let ((kp (gc-slot a k)) (vp (gc-slot a (%add k 1)))
             (cl (if (gc-dead? (%peek kp) (%peek vp) mode lo fr e) (let ((x (%poke kp (quote ()))) (y (%poke vp #f))) 1) (gc-keep-pair kp vp ms lo fr lines e))))
         (gc-weak-pairs a (%add k 2) size mode ms lo fr lines e))
       0)))
(gc-weak-clear
 (fn (i n ms lo fr lines e)
   (if (%lt i n)
       (let ((a (gc-weak-at i)) (size (gc-weak-size a)))
         (let ((c (if (%lt 0 size) (gc-weak-pairs a 1 size (%word (gc-slot a 0)) ms lo fr lines e) 0)))
           (gc-weak-clear (%add i 1) n ms lo fr lines e)))
       0)))
(gc-filled (fn () (%sub (gc-st S-SPENT) (%sub (gc-st S-LIMIT) (gc-st S-CURSOR)))))
(gc-used (fn () (let ((d (%sub (gc-filled) (gc-st S-LOST)))) (if (%lt d 0) 0 d))))
;; S-LOOK may lie past a budget that was lowered since: who asks for a collection clears it, or the refill would see no reason for one.
(gc-now (fn () (let ((look (gc-set S-LOOK 0)) (left (gc-set-at S-CURSOR (gc-st S-LIMIT))) (room (%alloc 1))) 0)))
(gc-point (fn () (if (%lt (gc-st S-SPENT) (gc-st S-BUDGET)) 0 (gc-pause))))
(gc-pause (fn () (if (%lt (gc-filled) (gc-st S-BUDGET)) 0 (gc-now))))
(heap-full! (fn () (let ((quiet (gc-st S-QUIET)) (on (gc-set S-QUIET 0)) (all (gc-set S-MINORS 0)) (due (gc-set S-SPENT (gc-st S-BUDGET))) (r (gc-now))) (gc-set S-QUIET quiet))))
;; A program's image is sealed: what lives in it is marked for good, lies below the heap and is never traced again. A bit for each word says which
;; ones may hold a pointer. A young collection finds the image's changed objects in the log, a full one on the pages the program has written.
(OLD-PAGE 4096)
(OLD-RUN 512)
(heap-seal! (fn () (let ((b (gc-set S-BITS 1))) (heap-full!))))
(gc-old-up (fn (n b) (%sub 0 (%and (%sub 0 n) (%sub 0 b)))))
(gc-bits (fn (lo bits a) (%add bits (%shr (%sub a lo) 6))))
(gc-seal
 (fn ()
   (let ((lo (gc-st S-HEAP-LO)) (bits (gc-st S-FRONTIER)) (weak (gc-bits lo bits bits)) (e0 (%add (gc-st S-EPOCH) 1)) (e (if (%lt EPOCH-MAX e0) 1 e0)) (ms (%add (gc-st S-MARKS) 8))
         (n (%poke weak 0))
         (t1 (gc-stack (%here) ms lo bits 0 e))
         (t2 (gc-seal-words (gc-at S-REFILL) (gc-at S-WATCH) ms ms lo bits e)) (tf (gc-seal-words (gc-at S-FAR) (gc-at S-ARGV) ms ms lo bits e)) (tn (gc-seal-words (gc-at S-TEXTS) (gc-at S-RAN) ms ms lo bits e))
         (t3 (gc-seal-globals (gc-st S-GLOBALS-LO) (gc-st S-GLOBALS-HI) ms lo bits e))
         (t4 (gc-seal-words (gc-at S-FIN-READY) (gc-at S-FIN-READY) ms ms lo bits e))
         (t5 (gc-seal-words (gc-at S-FIN-NEW) (gc-at S-FIN-NEW) ms ms lo bits e))
         (z (gc-zero (gc-st S-LINES) (gc-line bits)))
         (young (gc-old-up (%add weak (%shl (%add (%word weak) 1) 3)) BLOCK-BYTES))
         (s0 (gc-set S-BASE lo)) (s1 (gc-set S-HEAP-LO young)) (s2 (gc-set S-FRONTIER young)) (s3 (gc-set S-SCAN young)) (s4 (gc-set S-BIG young))
         (s5 (heap-budget! (gc-st S-LIVE))) (s6 (gc-set S-LIVE 0)) (s8 (gc-set S-KEPT 0)) (s9 (gc-set S-MINORS MINORS-MOST)) (s10 (gc-set S-ALONE 0)) (s11 (gc-set S-DULL 0)) (s7 (gc-set S-EPOCH e)))
     (let ((o (gc-set S-BITS bits))) 1))))
(gc-seal-globals
 (fn (from to ms lo bits e)
   (if (%eq from 0) 0
       (let ((t (gc-seal-words from (%sub to 8) ms ms lo bits e))) (gc-seal-globals (%word from) (%word (%add from 8)) ms lo bits e)))))
(gc-seal-words
 (fn (p last top base lo bits e)
   (if (%le p last)
       (let ((a (%addr (%peek p))) (next (%add p 8)))
         (if (if (%lt a lo) 0 (if (%lt a bits) (if (%eq (%shr (%word a) HDR-MARK-SHIFT) e) 0 1) 0))
             (gc-seal-words next last (gc-seal-new a (%word a) top lo bits e) base lo bits e)
             (gc-seal-words next last top base lo bits e)))
       (if (%lt base top)
           (let ((t (%sub top 8)) (a (%word t)))
             (gc-seal-words (%add a 8) (%add a (gc-size (%word a))) t base lo bits e))
           top))))
(gc-seal-new
 (fn (a h top lo bits e)
   (let ((m (%poke a (%or (%and h HDR-LOW-MASK) (%shl e HDR-MARK-SHIFT)))) (k (%and h 255)))
     (if (%eq k K-WEAK) (let ((w (gc-seal-weak a (gc-bits lo bits bits))) (p (%poke top a))) (%add top 8))
         (if (%lt K-SCANNED-MAX k) top
             (let ((b (gc-seal-bits (%add a 8) (%add a (gc-size h)) lo bits)) (p (%poke top a))) (%add top 8)))))))
(gc-seal-weak (fn (a weak) (let ((n (%add (%word weak) 1)) (p (%poke (%add weak (%shl n 3)) a))) (%poke weak n))))
(gc-seal-bits
 (fn (p last lo bits)
   (if (%le p last)
       (let ((b (gc-bits lo bits p)) (x (%poke8 b (%or (%peek8 b) (%shl 1 (%and (%shr p 3) 7)))))) (gc-seal-bits (%add p 8) last lo bits))
       0)))
(gc-old
 (fn (ms lo fr lines e)
   (let ((base (gc-st S-BASE)) (bits (gc-st S-BITS)) (weak (gc-bits base bits bits)) (w (gc-old-weak (%add weak 8) (%word weak))))
     (gc-old-run base bits base bits ms lo fr lines e))))
(gc-old-weak (fn (p n) (if (%lt 0 n) (let ((r (gc-weak-push (%word p)))) (gc-old-weak (%add p 8) (%sub n 1))) 0)))
(gc-old-run
 (fn (at end base bits ms lo fr lines e)
   (if (%lt at end)
       (let ((left (%div (%sub end at) OLD-PAGE)) (n (if (%lt left OLD-RUN) left OLD-RUN)) (r (%written at n ms)) (x (gc-old-pages 0 n at base bits ms lo fr lines e)))
         (gc-old-run (%add at (%mul n OLD-PAGE)) end base bits ms lo fr lines e))
       0)))
(gc-old-pages
 (fn (i n at base bits ms lo fr lines e)
   (if (%lt i n)
       (let ((page (%add at (%mul i OLD-PAGE)))
             (x (if (%eq (%word (%add ms (%shl i 3))) 0) 0 (gc-old-page page (%add page OLD-PAGE) (gc-bits base bits page) (%add ms (%mul OLD-RUN 8)) lo fr lines e))))
         (gc-old-pages (%add i 1) n at base bits ms lo fr lines e))
       0)))
(gc-old-page
 (fn (p end bit ms lo fr lines e)
   (if (%lt p end)
       (let ((set (%peek8 bit)) (x (if (%eq set 255) (gc-words p (%add p 56) ms lo fr lines e) (gc-old-some set p ms lo fr lines e))))
         (gc-old-page (%add p 64) end (%add bit 1) ms lo fr lines e))
       0)))
(gc-old-some
 (fn (set p ms lo fr lines e)
   (if (%eq set 0) 0
       (let ((x (if (%eq (%and set 1) 0) 0 (gc-words p p ms lo fr lines e)))) (gc-old-some (%shr set 1) (%add p 8) ms lo fr lines e)))))
(heap-pace! (fn (k) (gc-set S-PACE k)))
(heap-budget! (fn (bytes) (let ((set (gc-set S-FLOOR bytes)) (look (gc-set S-LOOK 0))) (gc-set S-BUDGET bytes))))
(heap-on-watch! (fn (f) (%poke (gc-at S-WATCH) f)))
;; A step that is no part of the program (a compile) runs apart: a finalizer is code of the program, so it waits until the step is over.
;; It borrows room as well: what it makes is dead when it ends, so a collection then has little to trace, and one in its middle has it all.
(STEP-ROOM 4194304)
(heap-apart (fn (f) (let ((h (gc-hook)) (off (gc-set S-HOOK 0)) (was (gc-st S-GCS)) (more (gc-set S-BUDGET (%add (gc-st S-BUDGET) STEP-ROOM))) (r (f)) (back (gc-repaid was)) (on (if (%ptr? h) (heap-on-ready! h) 0))) r)))
(gc-repaid (fn (was) (if (%eq was (gc-st S-GCS)) (let ((less (gc-set S-BUDGET (%sub (gc-st S-BUDGET) STEP-ROOM)))) (gc-point)) 0)))
(heap-on-ready! (fn (f) (%poke (gc-at S-HOOK) f)))
(heap-finalize! (fn (o) (let ((c (%cons o (quote ()))) (l (gc-put! c PAIR-CDR (gc-new-fins)))) (%poke (gc-at S-FIN-NEW) c))))
(heap-ready! (fn () (let ((r (gc-fins)) (z (%poke (gc-at S-FIN-READY) (quote ())))) r)))
(heap-left! (fn (xs) (%poke (gc-at S-FIN-READY) xs)))
(gc-put! (fn (c i v) (%poke (%add (%addr c) (%shl i 3)) v)))
(gc-pair? (fn (l) (%eq? (%kind l) (quote list))))
(gc-fin-scan
 (fn (l keep ready old ms lo fr lines e)
   (if (%eq? (%kind l) (quote list))
       (let ((next (%cdr l)) (m (if (gc-marked? l lo fr e) 0 (gc-mark-new (%addr l) (%word (%addr l)) ms lo lines e))))
         (if (gc-marked? (%car l) lo fr e)
             (let ((x (gc-put! l PAIR-CDR keep))) (gc-fin-scan next l ready old ms lo fr lines e))
             (let ((x (gc-put! l PAIR-CDR ready))) (gc-fin-scan next keep l old ms lo fr lines e))))
       (let ((k (%poke (gc-at S-FIN-NEW) keep)) (r (%poke (gc-at S-FIN-READY) ready))) (gc-fin-revive ready old ms lo fr lines e)))))
(gc-fin-revive
 (fn (l stop ms lo fr lines e)
   (if (if (gc-pair? l) (%eq? l stop) 1) 0
       (let ((t (gc-words (%add (%addr l) (%shl PAIR-CAR 3)) (%add (%addr l) (%shl PAIR-CAR 3)) ms lo fr lines e)))
         (gc-fin-revive (%cdr l) stop ms lo fr lines e)))))
(heap-boot (let ((b (gc-set S-FLOOR MIN-BUDGET)) (k (gc-set S-PACE 2)) (n (%poke (gc-at S-FIN-NEW) (quote ()))) (r (%poke (gc-at S-FIN-READY) (quote ())))) (%poke (gc-at S-REFILL) heap-refill)))
(on-overflow (fn (f) (%poke (gc-at S-OVERFLOW) f)))
(on-nomem (fn (f) (%poke (gc-at S-NOMEM) f)))
;; A large page is 2 MB at once: the first megabytes of a heap come in small ones, or a program that keeps one would pay for two.
(LARGE-FROM 8388608)
(HEAP-FIRST 67108864)
(GROW-BYTES 65536)
(heap-on-probe! (fn (f) (%poke (gc-at S-PROBE) f)))
(heap-cap! (fn (bytes) (gc-set S-HEAP-HI (gc-smaller (gc-st S-HEAP-HI) (%add (gc-st S-HEAP-LO) bytes)))))
