(K-WEAK 129)
(heap-changes
  (quote ((heap-weak! b)
          (heap-behead! b)
          (heap-inner! b)
          (gc-zero l)
          (gc-fill l)
          (gc-mark-new a lines top)
          (gc-trace lines top)
          (gc-trace-near lines top)
          (gc-trace-far lines top)
          (gc-lines l)
          (gc-wait-init fr)
          (gc-wait fr ka)
          (gc-wake a)
          (gc-fired fr)
          (gc-weak-pairs a)
          (gc-put! c))))
(K-WAIT 8)
;; An address as a word of its own, without the mark of a number. It is one store: a load of the word right after waits
;; for a word written in parts.
(gc-raw (fn (p a) (%write WORD-BYTES p a)))
(gc-blank? (fn (at) (%eq (%read 8 at) 0)))
(heap-weak! (fn (b) (let ((a (%addr b)) (h (%word a)) (x (%poke a (%or (%sub h (%and h 255)) K-WEAK)))) b)))
(heap-behead!
  (fn (b k)
    (let ((a (%addr b))
          (n (%add a (%shl k 3)))
          (x (%poke n (%sub (%word a) (%shl k HDR-SIZE-SHIFT))))
          (s (%alloc 1))
          (f (%store s 0 b))
          (p (%add (%addr s) WORD-BYTES))
          (y (gc-raw p n)))
      (%load s 0))))
;; The word is a field of the block from here on, so it is stored as one: a raw write is taken to leave the fields as
;; they are.
(heap-inner! (fn (b k) (let ((p (%add (%addr b) (%shl (%add k 1) 3))) (y (%poke p b))) b)))
(gc-at (fn (i) (%add (%state) (%shl i 3))))
(gc-st (fn (i) (%word (gc-at i))))
(gc-set (fn (i v) (%poke (gc-at i) v)))
(gc-set-at (fn (i a) (gc-raw (gc-at i) a)))
;; A word of which nobody knows what it holds, to be tested before it is used: only a walk over memory reads one.
(heap-word (fn (at) (%peek at)))
;; Where the block lies that the word at a place names.
(ref-at (fn (at) (%addr (heap-word at))))
(gc-fins (fn () (%peek (gc-at S-FIN-READY))))
(gc-new-fins (fn () (%peek (gc-at S-FIN-NEW))))
(gc-hook (fn () (%peek (gc-at S-HOOK))))
(gc-on-probe (fn () (%peek (gc-at S-PROBE))))
(gc-no-room (fn () (%peek (gc-at S-NOMEM))))
(gc-watch (fn () (%peek (gc-at S-WATCH))))
(gc-types
  (quote ((data (HeapWord bare) (WordText (v sym)) (WordInt (v int)) (WordNum (v float)) (WordFn (v fn))
            (WordTruth (v truth)) (WordNil (v nil)) (WordBlock (v block)) (WordPair (v (pair HeapWord HeapWord))))
          (sig heap-word (-> (int) HeapWord))
          (sig ref-at (-> (int) int))
          (sig gc-hook (-> () (or float (-> () int))))
          (sig gc-on-probe (-> () (or float (-> () int))))
          (sig gc-watch (-> () (or float (-> () int))))
          (sig gc-no-room (-> () (or float (-> (int) int))))
          (sig heap-held (-> () (or float (-> () HeapWord)))))))
(gc-line (fn (a) (%add (gc-st S-LINES) (%shr (%sub a (gc-st S-HEAP-LO)) LINE-SHIFT))))
(gc-up (fn (n b) (%and (%add n (%sub b 1)) (%sub 0 b))))
(heap-refill
  (fn (n)
    (let ((busy (gc-set S-IN-REFILL 1))
          (left (gc-left))
          (need (%add (gc-st S-SPENT) n))
          (due (if (%lt need (gc-st S-LOOK)) 0 (gc-due need)))
          (open (gc-set S-IN-REFILL 0))
          (told (gc-ready due))
          (shut (gc-set S-IN-REFILL 1))
          (again (gc-left)))
      (gc-room n))))
;; What waits for a collection runs before the span is reserved: what it makes would lie in the span, and N would not
;; fit any more.
(gc-left (fn () (let ((at (gc-st S-CURSOR)) (left (gc-leave at (gc-st S-LIMIT)))) (gc-set-at S-LIMIT at))))
;; Compiled code asks for N bytes that do not fit.
(heap-made (fn (n) (let ((at (heap-space n)) (taken (gc-set-at S-CURSOR (%add at n)))) at)))
(heap-space
  (fn (n)
    (let ((r
            (if (%eq COLLECTS 0)
              (os-dies (quote "the heap reserve is spent"))
              (if (%eq (gc-st S-IN-REFILL) 0) (heap-refill n) 0)))
          (z (if (%eq (gc-st S-ROOM) 0) 0 (seg-room-shut)))
          (at (gc-st S-CURSOR))
          (end (%add at n)))
      (if (%le end (gc-st S-LIMIT)) at (heap-not-made n (gc-st S-IN-REFILL))))))
(heap-not-made
  (fn (n busy)
    (if (%eq busy 0)
      (heap-space n)
      (os-dies (if (%eq busy 1) (quote "the collector allocated") (quote "the heap reserve is spent"))))))
(gc-room
  (fn (n)
    (let ((lo (gc-st S-HEAP-LO))
          (ls (gc-st S-LINES))
          (scan (gc-st S-SCAN))
          (fr (gc-st S-FRONTIER))
          (le (%add ls (%shr (%sub fr lo) LINE-SHIFT)))
          (ok (gc-find n (%add ls (%shr (%sub scan lo) LINE-SHIFT)) lo ls le)))
      (if ok (gc-set S-IN-REFILL 0) (gc-short n)))))
(gc-due
  (fn (need)
    (let ((spent (gc-st S-SPENT)) (most (gc-st S-BUDGET)) (quiet (gc-st S-QUIET)))
      (if (%lt need most)
        (gc-look (%add spent LOOK-BYTES) most quiet)
        (let ((full (if (%eq quiet 0) (gc-exact) 0)))
          (gc-look (%add (gc-st S-SPENT) LOOK-BYTES) (gc-st S-BUDGET) quiet))))))
(gc-look (fn (next most quiet) (let ((s (gc-set S-LOOK (if (%lt most next) most next)))) (if (%eq quiet 0) 1 0))))
;; What a finalizer can see is exact: when a young collection finds dead objects that have one, everything is collected
;; first. Those found earlier may wait long: JS calls them when it is idle.
(gc-exact (fn () (if (%eq (gc-collect) 0) (let ((a (gc-set S-MINORS 0)) (d (gc-collect))) 1) 1)))
;; No room: everything is collected, and the search starts at the first line again.
(gc-short
  (fn (n)
    (if (%eq (gc-st S-QUIET) 0)
      (let ((a (gc-set S-MINORS 0)) (c (gc-collect)) (x (gc-set S-SLIT 1)) (ls (gc-st S-LINES)))
        (if (gc-find n ls (gc-st S-HEAP-LO) ls (gc-line (gc-st S-FRONTIER)))
          (let ((r (gc-set S-IN-REFILL 0))) (gc-ready 1))
          (gc-spent n)))
      (gc-spent n))))
;; While S-QUIET says so no code of the program runs here either: a frame that is not covered yet would be written over.
;; What is due waits.
;; It also waits while a number gets its box (S-HUSH): so what is known of the program's cells holds behind an addition.
(gc-ready
  (fn (due)
    (if (%eq (gc-st S-HUSH) 0)
      (if (%eq (gc-st S-QUIET) 0) (let ((late (gc-st S-LATE)) (x (gc-set S-LATE 0))) (gc-told (%or due late))) 0)
      (if (%eq due 0) 0 (gc-set S-LATE 1)))))
(gc-told
  (fn (due)
    (if (%eq due 0)
      (if (%null? (gc-fins)) 0 (gc-run (gc-hook)))
      (let ((p (gc-probed)) (w (gc-run (gc-watch)))) (gc-run (gc-hook))))))
;; Who waits for a large heap is told once, at the first collection after it: S-PROBE is empty from then on.
(gc-probed
  (fn ()
    (if (%lt (%add (gc-st S-HEAP-LO) HEAP-FIRST) (gc-st S-FRONTIER))
      (let ((h (gc-on-probe)) (x (gc-set S-PROBE 0))) (gc-run h))
      0)))
(gc-run (fn (h) (if (%ptr? h) (h) 0)))
;; The room at hand went back to the scan when the search began, so it counts as full: else its lines are given out
;; twice.
(gc-spent
  (fn (n)
    (let ((h (gc-no-room)) (full (gc-set-at S-CURSOR (gc-st S-LIMIT))))
      (if (%ptr? h)
        (let ((a (gc-set S-IN-REFILL 0)) (b (gc-set S-QUIET 0)) (c (gc-set S-HUSH 0))) (h n))
        (gc-set S-IN-REFILL 2)))))
(gc-lines-full (fn (e) (%mul e 1103823438081)))
(gc-used-end
  (fn (l full)
    (if (%eq (%word l) full) (gc-used-end (%add l 6) full) (if (%lt 0 (%read 1 l)) (gc-used-end (%add l 1) full) l))))
;; A gap under twelve lines, two words of the line table, is passed over: opening it costs more than the room it gives.
;; A word shows six
;; lines at once; the search goes on behind the last used one of them, so no line of a full stretch is looked at alone.
(SLIT-LINES 3)
(FAR-MOST 64)
(FAR-LEAST 48)
(FAR-STEP 512)
(FAR-SAID 0x400000000000)
;; Six lines that say FAR-MOST.
(FAR-WHOLE 0x7f7f7f7f7f7f)
;; A long full stretch goes by 24 lines at once; whether one begins, a word further on tells.
(gc-dense
  (fn (l)
    (let ((a (%word l)) (b (%word (%add l 6))) (c (%word (%add l 12))) (d (%word (%add l 18))))
      (if (if (%lt 0xffffffffff (%and (%and a b) (%and c d))) (%lt (%or (%or a b) (%or c d)) FAR-SAID) 0)
        (gc-dense (%add l 24))
        l))))
(gc-hole
  (fn (l)
    (let ((w (%word l)))
      (if (%lt 0xffffffffff w)
        (let ((v (%word (%add l 6))))
          (if (if (%lt 0xffffffffff (%and w v)) (%lt (%or w v) FAR-SAID) 0)
            (gc-hole (if (%lt 0xffffffffff (%word (%add l 30))) (gc-dense (%add l 12)) (%add l 12)))
            (gc-hole (%add l (gc-far w)))))
        (if (%eq w 0) (if (%eq (%word (%add l 6)) 0) l (gc-hole (%add l 6))) (gc-hole (%add l (gc-past w))))))))
;; A heap that is large for what it keeps (any heap when the pace is 0, as in the tests) takes gaps from SLIT-LINES on,
;; once
;; the long ones did not last until the next collection, and until everything is collected. A heap that a full
;; collection leaves
;; twice that large takes them at once: it has room enough and does not grow to save time. What was learned of the lines
;; while only long
;; gaps counted holds for these too, so some short ones wait for the next full collection.
(gc-loose (fn (size) (if (%lt (%add (gc-st S-LIVE) (gc-st S-BUDGET)) size) 1 0)))
(gc-slit
  (fn (l)
    (let ((w (%word l)))
      (if (%eq (%and w 0xffffff) 0)
        l
        (let ((free (%sub 0x404040404040 (%and (%or w (%add (%and w 0x3f3f3f3f3f3f) 0x3f3f3f3f3f3f)) 0x404040404040)))
              (two (%and free (%shr free 8)))
              (run (%and two (%shr free 16))))
          (if (%eq run 0) (gc-slit (%add l (if (%lt w FAR-SAID) 4 (gc-far w)))) (%add l (gc-lead run))))))))
;; The first of the runs of free lines among six: one bit a run, in its first byte. The bits lie one below the top: a
;; number that needs the
;; top one does not fit a word, and the seed would allocate it.
(gc-lead (fn (run) (if (%eq (%and run 0x4000) 0) (if (%eq (%and run 0x400000) 0) 3 2) 1)))
(gc-far (fn (w) (if (%lt w FAR-SAID) 6 (%add 5 (%shl (%sub (%shr w 40) EPOCH-MAX) 3)))))
;; The place after the last used one of six lines: one branch, the rest by arithmetic, because a branch here is often
;; guessed wrong.
(gc-past
  (fn (w)
    (if (%lt 0xffffff w)
      (%sub (%sub 4 (%shr (%sub 0xffffffff w) 48)) (%shr (%sub 0xffffffffff w) 48))
      (%sub (%sub 1 (%shr (%sub 0xff w) 48)) (%shr (%sub 0xffff w) 48)))))
;; Most gaps end within six lines more. The others are walked 128 lines at once, then 32, their rest six lines at once.
(gc-free-end (fn (l le) (if (if (%lt l le) (%eq (%word l) 0) 0) (gc-free-far (%add l 6) le) (gc-free-next l le))))
(gc-free-far
  (fn (l le)
    (if
      (if (%lt (%add l 127) le)
        (%eq
          (%or (%or (%or (%read 8 l) (%read 8 (%add l 8))) (%or (%read 8 (%add l 16)) (%read 8 (%add l 24))))
            (%or (%or (%read 8 (%add l 32)) (%read 8 (%add l 40))) (%or (%read 8 (%add l 48)) (%read 8 (%add l 56)))))
          0)
        0)
      (if
        (%eq
          (%or (%or (%or (%read 8 (%add l 64)) (%read 8 (%add l 72))) (%or (%read 8 (%add l 80)) (%read 8 (%add l 88))))
            (%or (%or (%read 8 (%add l 96)) (%read 8 (%add l 104)))
              (%or (%read 8 (%add l 112)) (%read 8 (%add l 120)))))
          0)
        (gc-free-far (%add l 128) le)
        (gc-free-some (%add l 64) le))
      (gc-free-some l le))))
(gc-free-some
  (fn (l le)
    (if
      (if (%lt (%add l 31) le)
        (%eq (%or (%or (%read 8 l) (%read 8 (%add l 8))) (%or (%read 8 (%add l 16)) (%read 8 (%add l 24)))) 0)
        0)
      (gc-free-some (%add l 32) le)
      (gc-free-next l le))))
(gc-free-next
  (fn (l le)
    (if (%lt l le)
      (let ((w (%word l))) (if (%eq w 0) (gc-free-next (%add l 6) le) (gc-smaller (%add l (gc-before w)) le)))
      le)))
(gc-before
  (fn (w)
    ;; how many of six lines are free before the first used one
    (if (%eq (%and w 0xffffff) 0)
      (if (%eq (%and w 0xffffffff) 0) (if (%eq (%and w 0xffffffffff) 0) 5 4) 3)
      (if (%eq (%and w 0xffff) 0) 2 (if (%eq (%and w 0xff) 0) 1 0)))))
;; The first K free lines in a row, K at least six. The last ones are looked at first: one used line there rules out
;; every start
;; before it. Fewer than K lines are left when there are none.
(gc-stretch (fn (l k le) (if (%lt le (%add l k)) l (gc-stretch-from l (%sub (%add l k) 6) k le))))
(gc-stretch-from
  (fn (l p k le)
    (let ((w (%word p)))
      (if (%eq w 0)
        (if (%lt l p) (gc-stretch-from l (gc-larger l (%sub p 6)) k le) l)
        (gc-stretch (%add p (gc-past w)) k le)))))
;; What a search walked past without a hole stays without one until everything is collected and the lines are cleared:
;; young collections
;; only add marks. So the first lines behind the place it set out from say how far that is, in eights of lines above
;; EPOCH-MAX, and
;; a later search jumps, whichever of them it meets as the last of its six. Lines that a large dead object gives back in
;; between wait
;; for the next full collection.
(gc-onward (fn (from l) (if (%lt EPOCH-MAX (%read 1 from)) l (gc-say-on from l))))
;; Six lines say it at once, the last of them used: a free one among them counts as used from then on. A word reaches
;; FAR-STEP lines, so a
;; longer way is said again at each step of it.
(gc-say-on
  (fn (from l)
    (if (%lt (%add from (%add FAR-STEP FAR-LEAST)) l)
      (let ((s (if (%lt 0xffffffffff (%word from)) (gc-say-far from FAR-WHOLE) 0))) (gc-say-on (%add from FAR-STEP) l))
      (let ((s
              (if (%lt 0xffffffffff (%word from))
                (gc-say-far from (gc-lines-full (%add EPOCH-MAX (gc-smaller (%shr (%sub l (%add from 5)) 3) FAR-MOST))))
                0)))
        l))))
(gc-say-far (fn (at six) (let ((a (%write 4 at six))) (%write 2 (%add at 4) six))))
(gc-find
  ;; looks no further into a hole than the room that is left: a taken hole counts as spent
  (fn (n from lo ls le)
    (let ((slit (gc-st S-SLIT))
          (l (if (%lt from le) (if (%eq slit 1) (gc-slit from) (gc-hole from)) le))
          (said (if (%lt (%add from FAR-LEAST) l) (gc-onward from l) 0)))
      (if (%lt l le)
        (let ((most
                (%add l
                  (%shr (gc-up (gc-larger n (gc-larger GROW-BYTES (%sub (gc-st S-BUDGET) (gc-st S-SPENT)))) LINE-BYTES)
                    LINE-SHIFT)))
              (e (gc-free-end (%add l (if (%eq slit 1) SLIT-LINES 12)) (gc-smaller most le)))
              (a (%add lo (%shl (%sub l ls) LINE-SHIFT)))
              (room (%shl (%sub e l) LINE-SHIFT)))
          (if (%le n room)
            (gc-take a (%add a room))
            (if (%eq e le)
              (gc-grow n a)
              (let ((s (gc-set S-SCAN a)) (b (%add ls (%shr (%sub (gc-st S-BIG) lo) LINE-SHIFT))))
                (gc-find-big n (if (%lt b e) e b) lo ls le)))))
        (let ((s (if (if (%lt from le) (%eq (gc-loose (%sub (gc-st S-FRONTIER) lo)) 1) 0) (gc-set S-SLIT 1) 0)))
          (gc-grow n (gc-st S-FRONTIER)))))))
(gc-leave
  (fn (at end)
    (let ((back (gc-set S-SPENT (%sub (gc-st S-SPENT) (%sub end at)))))
      (if (if (%lt end (%add at HOLE-ROOM)) 1 (if (%eq end (gc-st S-SCAN)) 0 1))
        0
        (gc-set S-SCAN (gc-up at LINE-BYTES))))))
;; A block of twelve lines and more does not look into the gaps that are shorter than that.
(gc-find-big
  (fn (n from lo ls le)
    (let ((l
            (if (%lt n (%mul 12 LINE-BYTES))
              (gc-used-end (gc-stretch from (gc-larger 6 (%shr (gc-up n LINE-BYTES) LINE-SHIFT)) le)
                (gc-lines-full (gc-st S-EPOCH)))
              (gc-hole from))))
      (if (%lt l le)
        (let ((most (%add l (%shr (gc-big-room n) LINE-SHIFT)))
              (e (gc-free-end (%add l 1) (if (%lt most le) most le)))
              (a (%add lo (%shl (%sub l ls) LINE-SHIFT)))
              (room (%shl (%sub e l) LINE-SHIFT)))
          (if (%le n room)
            (gc-take-big n a (%add a room))
            (if (%eq e le) (gc-grow-big n a) (gc-find-big n e lo ls le))))
        (gc-grow-big n (gc-st S-FRONTIER))))))
(gc-grow-big
  (fn (n a)
    (let ((scan (gc-st S-SCAN)))
      (if (%eq (gc-grow n a) 0)
        0
        (let ((s (gc-set S-SCAN scan))
              (all (gc-st S-LIMIT))
              (end (gc-smaller all (%add a (gc-big-room n))))
              (u (gc-set S-SPENT (%sub (gc-st S-SPENT) (%sub all end)))))
          (gc-own n a end))))))
;; Share a block only if the object leaves a usable hole. Otherwise keep the span to its own lines so a small
;; survivor cannot prevent the next object of the same size from reusing the space.
(gc-shared-room? (fn (n) (%le n (%sub BLOCK-BYTES HOLE-ROOM))))
(gc-big-room (fn (n) (if (gc-shared-room? n) BLOCK-BYTES (gc-up n LINE-BYTES))))
(gc-take-big (fn (n a end) (let ((scan (gc-st S-SCAN)) (t (gc-take a end)) (s (gc-set S-SCAN scan))) (gc-own n a end))))
(gc-own
  (fn (n a end)
    (let ((b (gc-set S-BIG end))
          (lim (gc-set-at S-LIMIT (if (gc-shared-room? n) end (%add a n))))
          (l (gc-st S-LOG))
          (x (%poke l (%add a LOG-BIG)))
          (y (%poke (%add l 8) end))
          (z (gc-set-at S-LOG (%add l 16))))
      (gc-line-run (gc-line a) (gc-line end) 1))))
;; Six lines at once: the two bytes a word has on top are written over by the next one.
(gc-line-run
  (fn (l end m)
    (if (%lt (%add l 7) end)
      (let ((s (%poke l (gc-lines-full m)))) (gc-line-run (%add l 6) end m))
      (gc-line-each l end m))))
(gc-line-each (fn (l end m) (if (%lt l end) (let ((s (%write 1 l m))) (gc-line-each (%add l 1) end m)) 1)))
(gc-grow
  (fn (n a)
    (let ((step (if (%lt (gc-st S-SPENT) GROW-WIDE) GROW-BYTES (%shl GROW-BYTES 1))) (end (gc-up (%add a n) step)))
      (if (%lt (gc-st S-HEAP-HI) end)
        0
        (let ((t (%madvise (%sub end step) step ADVISE-FILL)) (f (gc-set S-FRONTIER end))) (gc-take a end))))))
(gc-take
  (fn (a end)
    (let ((c (gc-set-at S-CURSOR a)) (l (gc-set-at S-LIMIT end)) (s (gc-set S-SCAN end)))
      (gc-set S-SPENT (%add (gc-st S-SPENT) (%sub end a))))))
(gc-collect
  (fn ()
    (let ((lo (gc-st S-HEAP-LO))
          (lines (gc-st S-LINES))
          (minors (gc-st S-MINORS))
          (all (%lt minors 1))
          (to (gc-set S-TO 0))
          (fr (if all (gc-spread lo (gc-st S-FRONTIER)) (gc-st S-FRONTIER)))
          (log (%add (gc-st S-MARKS) 8))
          (logged (gc-st S-LOG))
          (idle (gc-st S-IDLE))
          (was (gc-st S-LIVE))
          (ready (gc-fins))
          (e0 (%add (gc-st S-EPOCH) 1))
          (e (if all (if (%lt EPOCH-MAX e0) 1 e0) (gc-st S-EPOCH)))
          (cl (if all (gc-zero lines (gc-line fr)) (gc-big-free log logged)))
          (z
            (if all
              (let ((big (gc-larger fr (%add lo LARGE-FROM)))
                    (h
                      (if (%lt (%add lo (%shr LARGE-FROM 2)) fr)
                        (%madvise big (%sub (gc-st S-HEAP-HI) big) ADVISE-LARGE)
                        0))
                    (i (gc-set S-IDLE 0)))
                (gc-set S-LIVE 0))
              0))
          (se (gc-set S-EPOCH e))
          (wz (%poke (gc-weak-cnt) 0))
          (ms (if all log logged))
          (ring (gc-ring-open e))
          (t0
            (if all
              (if (%lt 1 (gc-st S-BITS)) (let ((r (gc-old-marks log logged lo e))) (gc-old ms lo fr lines e)) 0)
              (gc-trace 8 0 (gc-changed log logged ms lo lines e) ms lo fr lines e)))
          (lz (gc-set-at S-LOG log))
          (sp (%here))
          (at (gc-frame-call sp))
          (t1 (gc-stack sp at ms lo fr lines e))
          (t3 (gc-words (gc-at S-REFILL) (gc-at S-WATCH) ms lo fr lines e))
          (tf (gc-words (gc-at S-FAR) (gc-at S-ARGV) ms lo fr lines e))
          (tn (gc-words (gc-at S-TEXTS) (gc-at S-RAN) ms lo fr lines e))
          (t4 (gc-globals (gc-st S-GLOBALS-LO) (gc-st S-GLOBALS-HI) ms lo fr lines e))
          (d1 (gc-settle ms lo fr lines e))
          (wr (gc-wait-init fr))
          (eph (gc-eph-all 0 ms lo fr lines e))
          (own (%sub (gc-st S-LIVE) (if all (gc-st S-IDLE) (gc-set S-IDLE idle))))
          (dying
            (if (if (gc-pair? (gc-new-fins)) 1 (gc-pair? (gc-fins)))
              (gc-dying (%word (gc-weak-cnt)) (gc-st S-LIVE) ms lo fr lines e)
              0))
          (wcz (gc-zero fr (gc-rec fr (%word fr))))
          (wcl (gc-weak-clear 0 (%word (gc-weak-cnt)) ms lo fr lines e))
          (kept (if all own (gc-st S-KEPT)))
          (more (gc-larger 0 (%sub own kept)))
          (room (gc-full-room kept))
          (rest (%sub room more))
          (floor (gc-st S-FLOOR))
          (alone
            (if all
              (gc-older own)
              (gc-younger minors (gc-larger 0 (%sub (gc-st S-LIVE) was)) (gc-st S-SPENT) kept (gc-larger floor room)
                rest more)))
          (self-own (gc-larger 0 (%sub own (gc-st S-STEPS))))
          (sb
            (gc-set S-BUDGET
              (gc-larger (if (%lt self-own 524288) floor (if (%lt floor SMALL-ROOM) (gc-set S-FLOOR SMALL-ROOM) floor))
                (if (%eq alone 0) (gc-smaller (gc-larger kept (%mul 2 (young-limit))) rest) rest))))
          (start (gc-larger (gc-st S-START) lo))
          (base (gc-up start BLOCK-BYTES))
          (rel
            (if all
              (gc-release base fr (gc-line base)
                (if (%lt self-own 262144) (gc-larger sb YOUNG-ROOM) (gc-larger sb SMALL-ROOM)) base)
              0))
          (sa (gc-set S-ALLOCATED (gc-given-out)))
          (ss (gc-set S-SPENT 0))
          (made (%add (gc-st S-STEPS) (gc-st S-STEP-NEW)))
          (st (if (%eq made 0) 0 (gc-set S-STEPS (gc-within (%sub (gc-st S-LIVE) (%sub was (gc-st S-STEPS))) made))))
          (sn (gc-set S-STEP-NEW 0))
          (sk (gc-set S-LOOK 0))
          (sb2 (gc-set S-BIG (if all start (gc-larger start (gc-st S-BIG)))))
          (s2 (gc-set S-SECOND 0))
          (s3 (gc-set S-RESULT 0))
          (sc (gc-set S-SCAN start))
          (sw (gc-set S-SLIT (gc-loose (%sub (gc-st S-FRONTIER) lo)))))
      (let ((n (gc-set S-GCS (%add 1 (gc-st S-GCS)))))
        (if all (if (%eq (gc-st S-BITS) 1) (gc-seal) 1) (if (%eq? (gc-fins) ready) 1 0))))))
;; Survivors of nearly empty blocks move together in a full collection, so their blocks are free as a whole. They go to
;; the first empty blocks above the search for room, or behind the frontier, and one that finds no place there stays. A
;; byte for each block says how it stands:
;; what was asked for its address stays where it is, with its block, until that is empty; so does what a frame holds. In
;; place of an object that left stands its new place, marked, as a header of kind K-GONE.
(FREE-TO-GO 0)
(STAY-PUT 1)
(ON-LEAVE 2)
(STAYING -2)
(LEAVE-MOST 160)
(LEAVE-LEAST 262144)
(gc-place-at (fn (a) (%sub (gc-st S-STILL) (%shr a BLOCK-SHIFT))))
(gc-place (fn (a) (if (%eq (gc-st S-STILL) 0) STAY-PUT (%read 1 (gc-place-at a)))))
(gc-place-set (fn (a how) (if (%eq (gc-st S-STILL) 0) 0 (%write 1 (gc-place-at a) how))))
(gc-stay
  (fn (a) (let ((s (if (if (%le (gc-st S-HEAP-LO) a) (%lt a (gc-st S-HEAP-HI)) 0) (gc-place-set a STAY-PUT) 0))) a)))
(heap-still! (fn (b) (let ((a (gc-stay (%addr b)))) b)))
(gc-spread
  (fn (lo fr)
    (if (gc-may-spread?)
      (let ((base (gc-up (gc-larger (gc-st S-START) lo) BLOCK-BYTES))
            (n (gc-leaving base fr (gc-line base) 0))
            (room (gc-up (%add (%shl (%and n 4294967295) LINE-SHIFT) BLOCK-BYTES) BLOCK-BYTES))
            (past (gc-up (gc-larger base (gc-larger (gc-st S-SCAN) (gc-st S-BIG))) BLOCK-BYTES))
            (from (gc-room-from past past (gc-line past) (%add past room) (gc-up fr BLOCK-BYTES)))
            (won (%sub (%mul (%shr n 32) BLOCK-BYTES) room)))
        (if (if (%lt won (gc-larger LEAVE-LEAST (%shr (%sub fr lo) 3))) 1 (%lt (gc-st S-HEAP-HI) (%add from room)))
          (let ((s (gc-staying base fr))) fr)
          (let ((sp (%here))
                (at (gc-frame-call sp))
                (s (gc-stack sp at 0 lo fr STAYING 0))
                (a (gc-set S-TO from))
                (b (gc-set S-TO-END (%add from room))))
            (gc-set S-FRONTIER (gc-larger (gc-st S-FRONTIER) (%add from room))))))
      fr)))
;; The first empty blocks in a row that reach from FROM to END, else the end of the heap. What was made since the last
;; collection lies below the place where the search for room stands, so an empty block above it holds nothing.
(gc-room-from
  (fn (from b l end fr)
    (if (%le end b)
      from
      (if (%le fr b)
        from
        (let ((next (%add b BLOCK-BYTES)) (after (%add l LINES-PER-BLOCK)))
          (if (gc-empty? l after)
            (gc-room-from from next after end fr)
            (gc-room-from next next after (%add next (%sub end from)) fr)))))))
(gc-may-spread?
  (fn ()
    (if (%eq (gc-st S-STILL) 0)
      0
      (if (%lt 1 (gc-st S-BITS)) (if (gc-pair? (gc-new-fins)) 0 (if (gc-pair? (gc-fins)) 0 1)) 0))))
;; How many blocks leave, above the 32 bits that count their used lines.
(gc-leaving
  (fn (b fr l n)
    (if (%lt b fr)
      (let ((u (if (%eq (gc-place b) FREE-TO-GO) (gc-used-lines l (%add l 510) 0) 0))
            (go (if (%lt 0 u) (%lt u LEAVE-MOST) 0))
            (s (if go (gc-place-set b ON-LEAVE) 0)))
        (gc-leaving (%add b BLOCK-BYTES) fr (%add l LINES-PER-BLOCK) (if go (%add n (%add 4294967296 u)) n)))
      n)))
(gc-used-lines
  (fn (l end n)
    (if (if (%lt l end) (%lt n LEAVE-MOST) 0)
      (let ((w (%word l)) (u (%and (%or w (%add (%and w 0x3f3f3f3f3f3f) 0x3f3f3f3f3f3f)) 0x404040404040)))
        (gc-used-lines (%add l 6) end (%add n (%rem (%shr u 6) 255))))
      n)))
(gc-staying
  (fn (b fr)
    (if (%lt b fr)
      (let ((s (if (%eq (gc-place b) ON-LEAVE) (gc-place-set b FREE-TO-GO) 0))) (gc-staying (%add b BLOCK-BYTES) fr))
      0)))
(gc-stays
  (fn (p last lo fr)
    (if (%le p last)
      (let ((s
              (if (pack-in? p lo fr)
                (if (%eq (gc-place (ref-at p)) ON-LEAVE) (gc-place-set (ref-at p) FREE-TO-GO) 0)
                0)))
        (gc-stays (%add p 8) last lo fr))
      0)))
(gc-trace-moves
  (fn (p last top base lo fr lines e)
    (if (%le p last)
      (let ((t (if (pack-in? p lo fr) (gc-met p (ref-at p) (%word (ref-at p)) top lo lines e) top)))
        (gc-trace-moves (%add p 8) last t base lo fr lines e))
      (if (%lt base top)
        (let ((t (%sub top 8)) (a (%word t))) (gc-trace-moves (%add a 8) (%add a (gc-size-at a)) t base lo fr lines e))
        top))))
(gc-met
  (fn (p a h top lo lines e)
    (if (%eq (%shr h HDR-MARK-SHIFT) e)
      (let ((x (if (%eq (%and h 255) K-GONE) (gc-raw p (gc-now-at h lo)) 0))) top)
      (if (%eq (gc-place a) ON-LEAVE)
        (gc-leave-for (gc-st S-TO) p a (if (%eq (%and h 255) K-WAIT) (gc-wake a h) h) top lo lines e)
        (gc-mark-woke a h top lo lines e)))))
(gc-now-at (fn (h lo) (%add lo (gc-size h))))
(gc-leave-for
  (fn (to p a h top lo lines e)
    (let ((n (%add (gc-size h) 8)))
      (if (if (%eq (%and h 255) K-KONT) 1 (%lt (gc-st S-TO-END) (%add to n)))
        (gc-mark-new a h top lo lines e)
        (let ((c (%move to a n))
              (s (gc-set S-TO (%add to n)))
              (g (%poke a (%or K-GONE (%or (%shl (%shr (%sub to lo) 3) HDR-SIZE-SHIFT) (%shl e HDR-MARK-SHIFT)))))
              (x (gc-raw p to)))
          (gc-mark-new to h top lo lines e))))))
;; A word that was not traced, as what it names was found already, follows it to its new place.
(gc-follow
  (fn (p lo fr)
    (if (if (%lt 0 (gc-st S-TO)) (pack-in? p lo fr) 0)
      (let ((h (%word (ref-at p)))) (if (%eq (%and h 255) K-GONE) (let ((x (gc-raw p (gc-now-at h lo)))) 0) 0))
      0)))
(DULL-MOST 2)
;; The upper bound on the allowance for a young collection grows with the live heap.
(YOUNG-ROOM 262144)
(young-limit (fn () (if (if (%lt 32 (gc-st S-GCS)) (%le YOUNG-ROOM (gc-own-live)) 0) 524288 YOUNG-ROOM)))
(gc-larger (fn (a b) (if (%lt a b) b a)))
(gc-smaller (fn (a b) (if (%lt a b) a b)))
;; A large heap gets less room for what it keeps: of the work past S-WHOLE only a part counts. Each language says from
;; where on its heap is large, with its pace.
(ROOM-WHOLE 33554432)
(gc-paced (fn (work) (let ((most (gc-st S-WHOLE))) (if (%lt work most) work (%add most (%shr (%sub work most) 2))))))
(PACE-SHIFT 4)
;; A packed heap starts with a floor proportional to its image. Allow twice that space for new objects,
;; up to the young limit. Tracing the live bytes at the requested pace can require more.
(gc-full-room
  (fn (kept)
    (gc-larger (gc-paced (%shr (%mul kept (gc-st S-PACE)) PACE-SHIFT))
      (gc-smaller (young-limit) (%mul 2 (gc-st S-FLOOR))))))
;; Both say whether the next collection is a full one with the room of a full one. That is so for a while, twice as long
;; each time,
;; after a young collection that did not pay. Full collections alone trace KEPT per ROOM; young ones trace what is new,
;; once when
;; it is young and again in the full collections its growth brings about: they pay when grown / spent < kept / (room +
;; kept).
;; What died among the old stays until a full one: that is due once young ones have added what the last full one kept,
;; or OLD-GROWN.
(OLD-GROWN 262144)
(gc-younger
  (fn (minors grown spent kept room rest more)
    (if (%lt (%mul (%shr spent 12) (gc-larger kept OLD-GROWN)) (%mul (%shr grown 12) (%add kept room)))
      (let ((n (gc-larger 1 (gc-smaller DULL-MOST (%mul 2 (gc-st S-DULL)))))
            (x (gc-set S-DULL n))
            (y (gc-set S-ALONE n))
            (z (gc-set S-MINORS 0)))
        0)
      (let ((x (gc-set S-DULL 0)))
        (if
          (if (%lt (gc-larger (%mul 2 kept) OLD-GROWN) more)
            1
            (if (%lt rest GROW-BYTES)
              1
              (if (if (%lt (%add kept (%shl room 1)) (%sub (gc-st S-FRONTIER) (gc-st S-HEAP-LO))) (%lt minors 57) 0)
                1
                (if (%lt rest (%shr kept 2)) (%lt rest (%shr room 2)) 0))))
          (let ((y (gc-set S-MINORS 0))) 1)
          (let ((y (gc-set S-MINORS (%sub minors 1)))) 0))))))
(gc-older
  (fn (kept)
    (let ((k (gc-set S-KEPT kept)) (n (gc-st S-ALONE)))
      (if (%lt 0 n)
        (let ((x (gc-set S-ALONE (%sub n 1))) (y (gc-set S-MINORS 0))) 1)
        (let ((y (gc-set S-MINORS MINORS-MOST))) 0)))))
;; The search for room for a large block goes on after a young collection where the first large block since the last one
;; lay: what it walked past before has no such room until everything is collected, so all searches between two full
;; collections walk the heap once. The gaps it passes over because they are too short go to small objects.
(gc-big-free
  (fn (p end)
    (if (%lt p end)
      (let ((a (%word p)))
        (if (%eq (%and a LOG-BIG) 0)
          (gc-big-free (%add p 8) end)
          (let ((z (gc-line-run (gc-line (%sub a LOG-BIG)) (gc-line (%word (%add p 8))) 0))
                (b (gc-set S-BIG (gc-smaller (gc-st S-BIG) (%sub a LOG-BIG)))))
            (gc-big-free (%add p 16) end))))
      0)))
(gc-changed
  (fn (p end top lo lines e)
    (if (%lt p end)
      (let ((a (%word p)))
        (if (%eq (%and a (%or LOG-BIG LOG-SLOT)) 0)
          (if (%lt a lo)
            (gc-changed (%add p 8) end (gc-mark-old a (%word a) top e) lo lines e)
            (let ((h (%word a)) (lv (gc-set S-LIVE (%sub (gc-st S-LIVE) (%add (gc-size h) 8)))))
              (gc-changed (%add p 8) end (gc-mark-new a h top lo lines e) lo lines e)))
          (if (%eq (%and a LOG-SLOT) 0)
            (gc-changed (%add p 16) end top lo lines e)
            (let ((at (%sub a LOG-SLOT)))
              (gc-changed (%add p 8) end (gc-trace at at top top lo (gc-st S-FRONTIER) lines e) lo lines e)))))
      top)))
(gc-mark-old
  (fn (a h top e)
    (let ((m (%write 1 (%add a HDR-MARK-BYTE) e)) (k (%and h 255)))
      (if (%lt K-SCANNED-MAX k)
        (if (%eq k K-WEAK) (let ((w (gc-weak-push a))) top) top)
        (if (%eq (gc-size h) 0) top (let ((p (%poke top a))) (%add top 8)))))))
(gc-old-marks
  (fn (p end lo e)
    (if (%lt p end)
      (let ((a (%word p)))
        (if (%eq (%and a LOG-BIG) 0)
          (let ((m (if (%lt a lo) (if (%eq (%and a LOG-SLOT) 0) (%write 1 (%add a HDR-MARK-BYTE) e) 0) 0)))
            (gc-old-marks (%add p 8) end lo e))
          (gc-old-marks (%add p 16) end lo e)))
      0)))
;; The stack is its own list of roots: the word below SP points at the caller’s map. ARM64 stores the pointer
;; explicitly. On x86 the return address points at a harmless instruction encoding the same map.
;; SP is where a frame lies, and the word below it is where its call goes on. S is the segment it lies in, or 0. A frame
;; without a map is a fault of the printer.
(MAP-CODE 169)
;; A program the seed walks has no frames: its roots are the program's words.
;; What is read below SP is read before anything else is called: the word names the call that is made there last, and
;; only one that may collect has a map.
(gc-stack
  (fn (sp at ms lo fr lines e)
    (if (%eq sp 0)
      0
      (let ((a (gc-asked (gc-st S-ASKED) ms lo fr lines e))) (gc-frames sp at (gc-st S-SEG) 1 ms lo fr lines e)))))
(gc-frame-call (fn (sp) (if (%eq sp 0) 0 (%word (%sub sp 8)))))
;; What a frame holds, words from P to LAST. An image is sealed by the same walk: it has no LINES, and what is found
;; goes to its bits.
(gc-found
  (fn (p last ms lo fr lines e)
    (if (%lt 0 lines)
      (gc-words p last ms lo fr lines e)
      (if (%eq lines 0)
        (gc-seal-words p last ms ms lo fr e)
        (if (%eq lines STAYING) (gc-stays p last lo fr) (pack-root p last ms lo fr e))))))
;; What %seg-ask gives in a segment is a root of its own, at the word the segment is named by.
(gc-asked (fn (s ms lo fr lines e) (gc-found s s ms lo fr lines e)))
(gc-frames
  (fn (sp at s up ms lo fr lines e)
    (let ((is (%read 1 at)))
      (if (%eq is MAP-CODE)
        (let ((m (%and (%word (%add at 1)) 4294967295))
              (way (%and m 3))
              (size (%add sp (%shl (%and (%shr m 2) 8191) 3))))
          (if (%eq way 2)
            (gc-frames-up (%word (%add sp (%shl (gc-lowest (%shr m 16) 0) 3))) s up ms lo fr lines e)
            (let ((a
                    (if (%eq lines STAYING)
                      (gc-stays sp size lo fr)
                      (gc-frame-words at m (if (%eq way 1) 20 16) sp ms lo fr lines e))))
              (gc-frames-on (%add (if (%eq way 1) (%add (%word size) (%shl (%and (%shr m 16) 15) 3)) size) 8) s up ms lo
                fr lines e))))
        (os-dies (quote "the stack holds a frame without a map"))))))
(gc-frame-words
  (fn (at m from sp ms lo fr lines e)
    (let ((a (gc-places (%shr (%and m 2147483647) from) sp ms lo fr lines e)))
      (if (%lt m 2147483648) 0 (gc-map-more at 1 (%add sp (%shl (%sub 31 from) 3)) ms lo fr lines e)))))
(gc-frames-on (fn (sp s up ms lo fr lines e) (gc-frames sp (gc-frame-call sp) s up ms lo fr lines e)))
(gc-map-word (fn (at i) (%and (%word (%add at (%add 1 (%mul 5 i)))) 4294967295)))
(gc-map-more
  (fn (at i p ms lo fr lines e)
    (let ((m (gc-map-word at i)) (a (gc-places (%and m 2147483647) p ms lo fr lines e)))
      (if (%lt m 2147483648) 0 (gc-map-more at (%add i 1) (%add p 248) ms lo fr lines e)))))
(gc-places
  (fn (bits p ms lo fr lines e)
    (if (%eq bits 0)
      0
      (let ((a (if (%eq (%and bits 1) 0) 0 (gc-found p p ms lo fr lines e))))
        (gc-places (%shr bits 1) (%add p 8) ms lo fr lines e)))))
(gc-lowest (fn (bits n) (if (%eq (%and bits 1) 1) n (gc-lowest (%shr bits 1) (%add n 1)))))
;; Code entered from outside: it goes on in the frame that entered it, when that one lies in the same segment, and else
;; in the one the segment was entered from. A segment that waits ends here.
(gc-frames-up
  (fn (sp s up ms lo fr lines e)
    (if (if (%eq s 0) (%lt 0 sp) (if (%le sp (seg-limit s)) (%lt (%add (seg-stack s) SEG-PAGE) sp) 0))
      (gc-frames-on sp s up ms lo fr lines e)
      (if (if (%eq s 0) 1 (%eq up 0))
        0
        (let ((a (gc-asked (seg-of s SEG-UP-ASKED) ms lo fr lines e)))
          (gc-frames-on (%add (seg-of s SEG-UP-SP) 56) (seg-of s SEG-NEXT) 1 ms lo fr lines e))))))
(gc-zero (fn (l end) (if (%lt l end) (gc-fill l end (%block-at 0 0)) 0)))
(gc-fill
  (fn (l end w)
    (if (%lt l end)
      (let ((a (%poke l w)) (b (%poke (%add l 8) w)) (c (%poke (%add l 16) w)) (d (%poke (%add l 24) w)))
        (gc-fill (%add l 32) end w))
      0)))
(gc-globals
  (fn (from to top lo fr lines e)
    (if (%eq from 0)
      top
      (gc-globals (%word from) (%word (%add from 8)) (gc-words from (%sub to 8) top lo fr lines e) lo fr lines e))))
(statics-next (fn () (gc-st S-STATICS)))
(code-next (fn () (gc-st S-CODE)))
(gc-size (fn (h) (%shl (%and (%shr h HDR-SIZE-SHIFT) HDR-SIZE-MASK) 3)))
;; The size alone is four bytes of the header: a block found again on the list of what is still to trace needs nothing
;; else of it.
(gc-size-at (fn (a) (%shl (%read 4 (%add a (%shr HDR-SIZE-SHIFT 3))) 3)))
;; What is found waits in a ring until RING more are found, and its header is fetched at once: so many headers come from
;; memory at
;; the same time, and each is there when it is judged. An empty place holds the address of a word that looks marked. A
;; heap that
;; fits in the processor's cache has nothing to wait for: there S-RING-AT is below zero and gc-trace-near judges each
;; word at once.
(RING-FROM 67108864)
(RING 16)
;; A small number that isn't negative grows in its word as it stands: the kind above it stays.
(gc-more! (fn (at n) (%write 8 at (%add (%read 8 at) n))))
(gc-turn
  (fn (a)
    (let ((i (gc-st S-RING-AT))
          (at (%add (gc-at S-RING) i))
          (old (%word at))
          (t (%fetch a))
          (u (%fetch (%add a 56)))
          (x (%poke at a))
          (n (gc-set S-RING-AT (%and (%add i 8) (%sub (%shl RING 3) 1)))))
      old)))
(gc-ring-open (fn (mark) (if (%lt 0 (gc-st S-TO)) (gc-set S-RING-AT -2) (gc-ring-new mark))))
(gc-ring-new
  (fn (mark)
    (let ((none (%poke (gc-at S-RING-NONE) (%shl mark HDR-MARK-SHIFT)))
          (at (gc-set S-RING-AT (if (%lt (%sub (gc-st S-FRONTIER) (gc-st S-HEAP-LO)) RING-FROM) -1 0))))
      (if (%eq (gc-st S-RING) 0) (gc-ring-clear 0) 1))))
(gc-ring-clear
  (fn (i)
    (if (%lt i RING)
      (let ((x (%poke (%add (gc-at S-RING) (%shl i 3)) (gc-at S-RING-NONE)))) (gc-ring-clear (%add i 1)))
      1)))
(gc-drain
  (fn (n ms lo fr lines e)
    (if (%lt n RING)
      (let ((at (%add (gc-at S-RING) (%shl n 3))) (a (%word at)) (none (%poke at (gc-at S-RING-NONE))) (h (%word a)))
        (if (%eq (%shr h HDR-MARK-SHIFT) e)
          (gc-drain (%add n 1) ms lo fr lines e)
          (let ((t
                  (gc-trace 8 0 (gc-mark-new a (if (%eq (%and h 255) K-WAIT) (gc-wake a h) h) ms lo lines e) ms lo fr
                    lines e)))
            (gc-drain 0 ms lo fr lines e))))
      1)))
(gc-settle (fn (ms lo fr lines e) (if (%lt (gc-st S-RING-AT) 0) 1 (gc-drain 0 ms lo fr lines e))))
(gc-trace
  (fn (p last top base lo fr lines e)
    (if (%lt (gc-st S-RING-AT) 0)
      (if (%eq (gc-st S-RING-AT) -1)
        (gc-trace-near p last top base lo fr lines e)
        (gc-trace-moves p last top base lo fr lines e))
      (gc-trace-far p last top base lo fr lines e))))
(gc-trace-far
  (fn (p last top base lo fr lines e)
    (if (%le p last)
      (let ((came (ref-at p)) (next (%add p 8)))
        (if (if (%le lo came) (%lt came fr) 0)
          (let ((a (gc-turn came)) (h (%word a)))
            (if (%eq (%shr h HDR-MARK-SHIFT) e)
              (gc-trace-far next last top base lo fr lines e)
              (let ((k (%and h 255))
                    (n (%shl (%and (%shr h HDR-SIZE-SHIFT) HDR-SIZE-MASK) 3))
                    (off (%sub a lo))
                    (l (%shr off LINE-SHIFT))
                    (l1 (%shr (%add off n) LINE-SHIFT)))
                (if (if (%le k K-SCANNED-MAX) (%lt (%sub l1 l) 2) 0)
                  (let ((m (%write 1 (%add a HDR-MARK-BYTE) e))
                        (ls (%write 1 (%add lines l) e))
                        (le (%write 1 (%add lines l1) e))
                        (lp (%add (%state) (%shl S-LIVE 3)))
                        (lv (gc-more! lp (%add n 8)))
                        (t (%poke top a)))
                    (gc-trace-far next last (%add top 8) base lo fr lines e))
                  (let ((t (gc-mark-new a (if (%eq k K-WAIT) (gc-wake a h) h) top lo lines e)))
                    (gc-trace-far next last t base lo fr lines e))))))
          (gc-trace-far next last top base lo fr lines e)))
      (if (%lt base top)
        (let ((t (%sub top 8)) (a (%word t))) (gc-trace-far (%add a 8) (%add a (gc-size-at a)) t base lo fr lines e))
        top))))
(gc-mark-woke (fn (a h top lo lines e) (gc-mark-new a (if (%eq (%and h 255) K-WAIT) (gc-wake a h) h) top lo lines e)))
(gc-trace-near
  (fn (p last top base lo fr lines e)
    (if (%le p last)
      (let ((a (ref-at p)) (next (%add p 8)))
        (if (if (%le lo a) (%lt a fr) 0)
          (let ((h (%word a)))
            (if (%eq (%shr h HDR-MARK-SHIFT) e)
              (gc-trace-near next last top base lo fr lines e)
              (let ((k (%and h 255))
                    (n (%shl (%and (%shr h HDR-SIZE-SHIFT) HDR-SIZE-MASK) 3))
                    (off (%sub a lo))
                    (l (%shr off LINE-SHIFT))
                    (l1 (%shr (%add off n) LINE-SHIFT)))
                (if (if (%le k K-SCANNED-MAX) (%lt (%sub l1 l) 2) 0)
                  (let ((m (%write 1 (%add a HDR-MARK-BYTE) e))
                        (ls (%write 1 (%add lines l) e))
                        (le (%write 1 (%add lines l1) e))
                        (lp (%add (%state) (%shl S-LIVE 3)))
                        (lv (gc-more! lp (%add n 8))))
                    (if (if (%lt last next) (%lt 0 n) 0)
                      (gc-trace-near (%add a 8) (%add a n) top base lo fr lines e)
                      (let ((t (%poke top a))) (gc-trace-near next last (%add top 8) base lo fr lines e))))
                  (let ((t (gc-mark-woke a h top lo lines e))) (gc-trace-near next last t base lo fr lines e))))))
          (gc-trace-near next last top base lo fr lines e)))
      (if (%lt base top)
        (let ((t (%sub top 8)) (a (%word t))) (gc-trace-near (%add a 8) (%add a (gc-size-at a)) t base lo fr lines e))
        top))))
(gc-words (fn (p last ms lo fr lines e) (gc-trace p last ms ms lo fr lines e)))
;; A large text is kept but never traced: the room for garbage, which pays for tracing, does not count it once a full
;; collection kept it. One that a young collection meets is growth, as it stays until a full one.
(gc-mark-new
  (fn (a h top lo lines e)
    (let ((m (%write 1 (%add a HDR-MARK-BYTE) e))
          (n (gc-size h))
          (off (%sub a lo))
          (l0 (%shr off LINE-SHIFT))
          (l1 (%shr (%add off n) LINE-SHIFT))
          (l (%write 1 (%add lines l0) e))
          (ls
            (if (%eq l0 l1)
              0
              (let ((m (%write 1 (%add lines l1) e)) (more (%add l0 1)))
                (if (%eq more l1)
                  0
                  (if (%eq (%add more 1) l1)
                    (%write 1 (%add lines more) e)
                    (let ((i (if (%lt n LARGE-TEXT) 0 (gc-idle n (%and h 255)))))
                      (gc-lines (%add lines more) (%add lines (%sub l1 1)) e)))))))
          (lp (%add (%state) (%shl S-LIVE 3)))
          (lv (%poke lp (%add (%word lp) (%add n 8))))
          (k (%and h 255)))
      (if (%lt K-SCANNED-MAX k)
        (if (%le k K-STR)
          top
          (if (%eq k K-WEAK)
            (let ((r (gc-weak-push a))) top)
            (if (%eq k K-KONT) (gc-kont (%word (%add a 8)) top lo lines e) top)))
        (if (%eq n 0) top (let ((p (%poke top a))) (%add top 8)))))))
;; What a continuation holds is the segment that waits for it, or nothing once it went on.
(gc-kont
  (fn (s top lo lines e)
    (if (%eq s 0)
      top
      (let ((sp (%add (seg-of s SEG-SP) 56))
            (fr (gc-st S-FRONTIER))
            (held (gc-set S-LIVE (%add (gc-st S-LIVE) (%add (%sub (seg-limit s) sp) SEG-TOUCH))))
            (a (gc-asked s top lo fr lines e))
            (b (gc-frames-on sp s 0 top lo fr lines e)))
        top))))
(gc-idle (fn (n k) (if (%lt K-SCANNED-MAX k) (gc-set S-IDLE (%add (gc-st S-IDLE) n)) 0)))
(gc-lines
  (fn (l last e)
    (if (%lt l last)
      (let ((m (%write 1 l e)) (k (%write 1 (%add l 1) e))) (gc-lines (%add l 2) last e))
      (if (%eq l last) (%write 1 l e) 0))))
(gc-release
  (fn (b fr l keep from)
    (if (%lt b fr)
      (let ((next (%add b BLOCK-BYTES)) (after (%add l LINES-PER-BLOCK)))
        (if (gc-emptied? b l after)
          (if (%lt 0 keep) (gc-release next fr after (%sub keep BLOCK-BYTES) next) (gc-release next fr after keep from))
          (let ((g (gc-give from b))) (gc-release next fr after keep next))))
      (let ((g (gc-give from fr))) (gc-set S-FRONTIER (gc-smaller from fr))))))
(gc-emptied?
  (fn (b l after)
    (if (gc-empty? l after)
      (let ((free (gc-place-set b FREE-TO-GO))) 1)
      (let ((stay (if (%eq (gc-place b) ON-LEAVE) (gc-place-set b FREE-TO-GO) 0))) 0))))
(gc-give (fn (from to) (if (%lt from to) (%madvise from (%sub to from) ADVISE-GIVE) 0)))
(gc-empty?
  (fn (l end)
    (if (%lt l end)
      (if (if (gc-blank? l) (if (gc-blank? (%add l 8)) (if (gc-blank? (%add l 16)) (gc-blank? (%add l 24)) 0) 0) 0)
        (gc-empty? (%add l 32) end)
        0)
      1)))
;; The log and trace stack start one word past S-MARKS. Keep the count in that header so a collection
;; touches the far end of the arena only when it actually encounters a weak object.
(gc-weak-cnt (fn () (gc-st S-MARKS)))
(gc-weak-slot
  (fn (i)
    (let ((end (%add (gc-st S-MARKS) (%shr (%sub (gc-st S-HEAP-HI) (gc-st S-HEAP-LO)) 1))))
      (%sub end (%shl (%add i 1) 3)))))
(gc-weak-push (fn (a) (let ((c (gc-weak-cnt)) (n (%word c)) (s (%poke (gc-weak-slot n) a))) (%poke c (%add n 1)))))
(gc-weak-at (fn (i) (%word (gc-weak-slot i))))
(gc-weak-size (fn (a) (%and (%shr (%word a) HDR-SIZE-SHIFT) HDR-SIZE-MASK)))
(gc-slot (fn (a j) (%add a (%shl (%add j 1) 3))))
(gc-marked? (fn (a lo fr e) (if (%lt a lo) 1 (if (%lt a fr) (%eq (%shr (%word a) HDR-MARK-SHIFT) e) 1))))
(gc-mark-slot
  (fn (p ms lo fr lines e)
    (if (gc-marked? (ref-at p) lo fr e)
      (gc-follow p lo fr)
      (let ((t (gc-words p p ms lo fr lines e))) (gc-settle ms lo fr lines e)))))
(gc-str? (fn (a lo fr) (if (%lt a lo) 0 (if (%lt a fr) (%eq (%and (%word a) 255) K-STR) 0))))
(gc-keep-str (fn (p ms lo fr lines e) (if (gc-str? (ref-at p) lo fr) (gc-mark-slot p ms lo fr lines e) 0)))
(gc-live? (fn (a lo fr e) (if (gc-marked? a lo fr e) 1 (gc-str? a lo fr))))
(gc-keep-pair
  (fn (kp vp ms lo fr lines e)
    (let ((k (gc-keep-str kp ms lo fr lines e)) (v (gc-keep-str vp ms lo fr lines e)))
      (%or (gc-follow kp lo fr) (gc-follow vp lo fr)))))
(gc-eph-mode
  (fn (a k mode ms lo fr lines e)
    (if (%eq mode 1)
      (if (gc-live? (ref-at (gc-slot a k)) lo fr e)
        (gc-mark-slot (gc-slot a (%add k 1)) ms lo fr lines e)
        (gc-wait (ref-at (gc-slot a k)) (gc-slot a (%add k 1)) fr))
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
      (let ((a (gc-weak-at i))
            (size (gc-weak-size a))
            (x (if (%lt 0 size) (gc-eph-pairs a 1 size (%word (gc-slot a 0)) ms lo fr lines e) 0)))
        (gc-eph-all (%add i 1) ms lo fr lines e))
      0)))
(gc-rec (fn (fr j) (%add fr (%add 16 (%shl j 5)))))
(gc-wait-init (fn (fr) (let ((x (%poke fr 0))) (%poke (%add fr 8) -1))))
(gc-wait-of (fn (h) (%and (%shr h HDR-SIZE-SHIFT) HDR-SIZE-MASK)))
(gc-wait
  (fn (ka p fr)
    (let ((h (%word ka))
          (n (%word fr))
          (r (gc-rec fr n))
          (old (%eq (%and h 255) K-WAIT))
          (x (%poke r (if old (%word (gc-rec fr (gc-wait-of h))) h)))
          (y (%poke (%add r 8) p))
          (z (%poke (%add r 16) (if old (gc-wait-of h) -1)))
          (c (%poke fr (%add n 1))))
      (%poke ka (%or (%sub h (%and h HDR-LOW-MASK)) (%or (%shl n HDR-SIZE-SHIFT) K-WAIT))))))
(gc-wake
  (fn (a h)
    (let ((fr (gc-st S-FRONTIER))
          (j (gc-wait-of h))
          (r (gc-rec fr j))
          (h0 (%word r))
          (x (%poke a h0))
          (y (%poke (%add r 24) (%word (%add fr 8))))
          (z (%poke (%add fr 8) j)))
      h0)))
(gc-fired
  (fn (ms lo fr lines e)
    (let ((j (%word (%add fr 8))))
      (if (%lt j 0)
        0
        (let ((x (%poke (%add fr 8) (%word (%add (gc-rec fr j) 24)))) (y (gc-wake-vals j ms lo fr lines e)))
          (gc-fired ms lo fr lines e))))))
(gc-wake-vals
  (fn (j ms lo fr lines e)
    (if (%lt j 0)
      0
      (let ((r (gc-rec fr j)) (m (gc-mark-slot (%word (%add r 8)) ms lo fr lines e)))
        (gc-wake-vals (%word (%add r 16)) ms lo fr lines e)))))
(gc-dead? (fn (kp vp mode lo fr e) (if (%null? (heap-word kp)) 0 (gc-dead-mode? (ref-at kp) (ref-at vp) mode lo fr e))))
;; A table of answers that can be worked out again holds nothing past a collection, whatever is in it: a text counts as
;; alive in every other mode.
(WEAK-ANSWERS 4)
(gc-dead-mode?
  (fn (k v mode lo fr e)
    (if (%eq mode 1)
      (if (gc-live? k lo fr e) 0 1)
      (if (%eq mode 2)
        (if (gc-live? v lo fr e) 0 1)
        (if (%eq mode 3) (if (gc-live? k lo fr e) (if (gc-live? v lo fr e) 0 1) 1) (%eq mode WEAK-ANSWERS))))))
(gc-weak-pairs
  (fn (a k size mode ms lo fr lines e)
    (if (%lt (%add k 1) size)
      (let ((kp (gc-slot a k))
            (vp (gc-slot a (%add k 1)))
            (cl
              (if (gc-dead? kp vp mode lo fr e)
                (let ((x (%poke kp (quote ()))) (y (%poke vp 0))) 1)
                (gc-keep-pair kp vp ms lo fr lines e))))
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
;; All room given to the program so far: S-ALLOCATED holds what it was at the last collection.
(gc-given-out (fn () (%add (gc-st S-ALLOCATED) (gc-larger 0 (gc-filled)))))
(gc-used (fn () (gc-larger 0 (%sub (%add (gc-st S-LIVE) (gc-filled)) (%add (gc-st S-STEPS) (gc-st S-STEP-NEW))))))
;; S-LOOK may lie past a budget that was lowered since: who asks for a collection clears it, or the refill would see no
;; reason for one.
(gc-now
  (fn ()
    (let ((look (gc-set S-LOOK 0))
          (left (gc-set-at S-CURSOR (gc-st S-LIMIT)))
          (second (heap-word (gc-at S-SECOND)))
          (room (heap-space WORD-BYTES))
          (back (%poke (gc-at S-SECOND) second)))
      0)))
(gc-point (fn () (if (%lt (gc-st S-SPENT) (gc-st S-BUDGET)) 0 (gc-pause))))
;; With the collector stopped there is nothing to ask for: the room at hand would go for nothing.
(gc-pause (fn () (if (if (%eq (gc-st S-QUIET) 0) (%lt (gc-filled) (gc-st S-BUDGET)) 1) 0 (gc-now))))
;; One that the program did not ask for: what steps made stays out of its count.
(gc-full (fn () (let ((all (gc-set S-MINORS 0)) (due (gc-set S-SPENT (gc-st S-BUDGET)))) (gc-now))))
(heap-full!
  (fn ()
    (let ((quiet (gc-st S-QUIET)) (on (gc-set S-QUIET 0)) (r (gc-full)) (steps (gc-set S-STEPS 0)))
      (gc-set S-QUIET quiet))))
;; A program's image is sealed: what lives in it is marked for good, lies below the heap and is never traced again. A
;; bit for each word says which
;; ones may hold a pointer. A young collection finds the image's changed objects in the log, a full one on the pages the
;; program has written.
(OLD-PAGE PAGE-SIZE)
(OLD-RUN 512)
;; Each 512 bytes of objects needs one 64-bit word of pointer bits. The weak table
;; follows those bits and only needs word alignment, even on a partial final page.
(PACK-ALIGN 512)
(heap-seal! (fn () (let ((b (gc-set S-BITS 1))) (heap-full!))))
;; Before it is sealed the image is packed: its live objects move together, in the order they lie, so nothing between
;; them is saved, mapped or read. Those that a
;; first runs used come first, those that more of the runs used before others, so a run reads few pages: PACK-USED has
;; PACK-TIERS tables of PACK-TIER bytes with a bit
;; for each word of the image as it is packed when no run was seen; each table has the bits of the one before it and
;; those of words that one run fewer used. V is what the
;; program starts with; heap-held gives it again. A name that a caller holds across this is stale. The room left behind
;; is cleared, as the seal writes its bits there. The hash of an object is its place: those that
;; have been hashed go last, and S-MOVED tells their old places. Both places are read only here and at the seal: what is
;; sealed stays. The room behind the marks holds, in this order, the bits of where objects start, the packed
;; objects, the pairs for S-MOVED, the places that were hashed and the hashes they had. A reader that waits (K-KONT) has
;; its stack elsewhere: then nothing moves.
;; An image that is sealed already can be packed again, once it holds less: it is opened first, and an object keeps the
;; hash it had. What is hashed
;; between the two packs is noted only in an open heap: a program that makes more before the second pack opens the heap
;; first (heap-opened!).
(PACK-BITS 1073741824)
(PACK-TO 2147483648)
(PACK-PAIRS 3221225472)
(PACK-HASHED 4294967296)
(PACK-NEW 3221225472)
(PACK-STILL 939524096)
(PACK-WAS 6442450944)
(heap-packed
  (fn (v)
    (let ((was (heap-shut-open!))
          (full (heap-full!))
          (x (%poke (gc-at S-KEEPS) v))
          (m (gc-st S-MARKS))
          (bm (%add m PACK-BITS))
          (w (%poke (%sub bm 8) 0))
          (lo (gc-st S-HEAP-LO))
          (fr (gc-st S-FRONTIER))
          (t (pack-roots (%add m 8) lo fr bm))
          (moved (if (%eq (%word (%sub bm 8)) 0) (pack-move m lo fr bm) (gc-set S-MOVED 0))))
      (heap-seal!))))
(heap-shut-open! (fn () (if (%lt 1 (gc-st S-BITS)) (heap-open!) 0)))
(heap-opened! (fn () (let ((o (heap-shut-open!))) (heap-full!))))
(heap-open!
  (fn ()
    (let ((z (gc-zero (gc-st S-LINES) (gc-line (gc-st S-FRONTIER))))
          (lo (gc-set S-HEAP-LO (gc-st S-BASE)))
          (b (gc-set S-BITS 0))
          (s (gc-set S-START 0))
          (m (gc-st S-MARKS))
          (t (gc-st S-MOVED))
          (n (if (%eq t 0) 0 (gc-size-at t)))
          (c (pack-hashes (%add t 8) (%add (%add t 8) n) (%add m PACK-HASHED) (%add m PACK-WAS)))
          (k (%poke (%sub (%add m PACK-WAS) 8) (%shr n 4)))
          (e (gc-set S-MOVED (%add (%add m PACK-HASHED) (%shr n 1)))))
      1)))
(pack-hashes
  (fn (p end to was)
    (if (%lt p end)
      (let ((a (%poke to (%word p))) (h (%poke was (%word (%add p 8)))))
        (pack-hashes (%add p 16) end (%add to 8) (%add was 8)))
      0)))
(pack-hash
  (fn (p end from was last lo)
    (if (if (%lt p end) (%lt was last) 0)
      (let ((now (%word (%add p 8))) (old (%sub (%word from) lo)))
        (if (%eq now old)
          (let ((h (%poke (%add p 8) (%word was)))) (pack-hash (%add p 16) end (%add from 8) (%add was 8) last lo))
          (if (%lt now old)
            (pack-hash (%add p 16) end from was last lo)
            (pack-hash p end (%add from 8) (%add was 8) last lo))))
      0)))
(heap-held (fn () (%peek (gc-at S-KEEPS))))
;; Both passes over the roots: with TOP, a stack, they note what is reached; with 0 they name the new places. Nothing is
;; allocated from the first to the second.
(pack-root (fn (p last top lo fr bm) (if (%eq top 0) (pack-refs p last lo fr bm) (pack-seen p last top top lo fr bm))))
(pack-roots
  (fn (top lo fr bm)
    (let ((sp (%here))
          (at (gc-frame-call sp))
          (b (gc-stack sp at top lo fr -1 bm))
          (tf (pack-root (gc-at S-FAR) (gc-at S-ARGV) top lo fr bm))
          (tn (pack-root (gc-at S-TEXTS) (gc-at S-RAN) top lo fr bm))
          (c (pack-root (gc-at S-REFILL) (gc-at S-WATCH) top lo fr bm))
          (k (pack-root (gc-at S-KEEPS) (gc-at S-KEEPS) top lo fr bm))
          (d (pack-root (gc-at S-FIN-READY) (gc-at S-FIN-READY) top lo fr bm))
          (e (pack-root (gc-at S-FIN-NEW) (gc-at S-FIN-NEW) top lo fr bm)))
      (pack-globals (gc-st S-GLOBALS-LO) (gc-st S-GLOBALS-HI) top lo fr bm))))
(pack-globals
  (fn (from to top lo fr bm)
    (if (%eq from 0)
      0
      (let ((t (pack-root from (%sub to 8) top lo fr bm)))
        (pack-globals (%word from) (%word (%add from 8)) top lo fr bm)))))
(pack-holds? (fn (k) (if (%le k K-SCANNED-MAX) 1 (%eq k K-WEAK))))
;; A number may look like a place in the heap. To the collector that is a place more; here only a pointer counts.
(pack-in? (fn (p lo fr) (let ((w (heap-word p))) (if (%ptr? w) (if (%lt (%addr w) lo) 0 (%lt (%addr w) fr)) 0))))
(pack-seen
  (fn (p last top base lo fr bm)
    (if (%le p last)
      (let ((a (ref-at p)) (next (%add p 8)))
        (if (pack-in? p lo fr)
          (let ((b (gc-bits lo bm a)) (bit (%shl 1 (%and (%shr a 3) 7))) (was (%read 1 b)))
            (if (%eq (%and was bit) 0)
              (let ((x (%write 1 b (%or was bit)))
                    (k (%and (%word a) 255))
                    (wait (if (%eq k K-KONT) (%poke (%sub bm 8) 1) 0)))
                (if (pack-holds? k)
                  (let ((y (%poke top a))) (pack-seen next last (%add top 8) base lo fr bm))
                  (pack-seen next last top base lo fr bm)))
              (pack-seen next last top base lo fr bm)))
          (pack-seen next last top base lo fr bm)))
      (if (%lt base top)
        (let ((t (%sub top 8)) (a (%word t))) (pack-seen (%add a 8) (%add a (gc-size-at a)) t base lo fr bm))
        0))))
(pack-move
  (fn (m lo fr bm)
    (let ((to (%add m PACK-TO))
          (d (%sub to lo))
          (pairs (%add m PACK-PAIRS))
          (still (%add m PACK-STILL))
          (sb (%state))
          (se (%add still (%shr (%sub (gc-st S-STATICS) sb) 6)))
          (n (pack-still (%add m PACK-HASHED) (gc-st S-MOVED) still sb lo))
          (ps (pack-stills still se still sb pairs lo))
          (cs (gc-zero still (%add se 8)))
          (pe (pack-hashed (%add m PACK-HASHED) (gc-st S-MOVED) ps lo fr bm))
          (e2 (pack-last ps pe (pack-tiers 0 bm (gc-bits lo bm fr) lo lo (%add m PACK-USED) d) lo d))
          (o
            (pack-hash pairs pe (%add m PACK-HASHED) (%add m PACK-WAS)
              (%add (%add m PACK-WAS) (%shl (%word (%sub (%add m PACK-WAS) 8)) 3)) lo))
          (cl (gc-zero bm (%add (gc-bits lo bm fr) 8)))
          (f (pack-all to (%add e2 d) lo fr (%add d PACK-NEW)))
          (g (pack-roots 0 lo fr (%add d PACK-NEW)))
          (c (%move lo to (%sub e2 lo)))
          (size (%sub pe pairs))
          (last
            (if (%eq size 0)
              (let ((mv (gc-set S-MOVED 0))) e2)
              (let ((h (%poke e2 (%or K-BLOCK (%shl (%shr size 3) HDR-SIZE-SHIFT))))
                    (i (%move (%add e2 8) pairs size))
                    (mv (gc-set-at S-MOVED e2)))
                (%add (%add e2 8) size))))
          (end (gc-up last PACK-ALIGN))
          (t (pack-tail last end))
          (y (gc-zero end fr))
          (z (gc-zero (gc-st S-LINES) (gc-line fr))))
      (let ((s1 (gc-set-at S-CURSOR end))
            (s2 (gc-set-at S-LIMIT end))
            (s3 (gc-set S-SCAN end))
            (s4 (gc-set S-BIG end))
            (s5 (gc-set S-FRONTIER end)))
        (gc-set-at S-LOG (%add m 8))))))
(pack-tail (fn (p end) (if (%lt p end) (let ((x (gc-raw p 0))) (pack-tail (%add p 8) end)) 0)))
(pack-one
  (fn (a to d)
    (let ((n (%add (gc-size-at a) 8)) (c (%move (%add to d) a n)) (f (%poke (%add (%add a d) PACK-NEW) to)))
      (%add to n))))
;; What stands outside of the heap keeps its place in a pack, but not when a program is cut: its first place is noted as
;; well, in the order of the places.
(pack-still
  (fn (p end still sb lo)
    (if (%lt p end)
      (let ((a (%word p))
            (x
              (if (%lt a lo)
                (let ((b (%add still (%shr (%sub a sb) 6))))
                  (%write 1 b (%or (%read 1 b) (%shl 1 (%and (%shr (%sub a sb) 3) 7)))))
                0)))
        (pack-still (%add p 8) end still sb lo))
      0)))
(pack-stills
  (fn (b end still sb pairs lo)
    (if (%lt end b)
      pairs
      (pack-stills (%add b 1) end still sb (pack-still-byte (%read 1 b) (%add sb (%shl (%sub b still) 6)) pairs lo)
        lo))))
(pack-still-byte
  (fn (set a pairs lo)
    (if (%eq set 0)
      pairs
      (pack-still-byte (%shr set 1) (%add a 8)
        (if (%eq (%and set 1) 0)
          pairs
          (let ((x (%poke pairs a)) (y (%poke (%add pairs 8) (%sub a lo)))) (%add pairs 16)))
        lo))))
(pack-hashed
  (fn (p end pairs lo fr bm)
    (if (%lt p end)
      (let ((a (%word p))
            (b (gc-bits lo bm a))
            (bit (%shl 1 (%and (%shr a 3) 7)))
            (was (if (%lt a lo) 0 (if (%lt a fr) (%read 1 b) 0))))
        (if (%eq (%and was bit) 0)
          (pack-hashed (%add p 8) end pairs lo fr bm)
          (let ((x (%write 1 b (%sub was bit))) (o (%poke (%add pairs 8) (%sub a lo))))
            (pack-hashed (%add p 8) end (%add pairs 16) lo fr bm))))
      pairs)))
(pack-last
  (fn (p end to lo d)
    (if (%lt p end)
      (let ((n (%poke p to))) (pack-last (%add p 16) end (pack-one (%add lo (%word (%add p 8))) to d) lo d))
      to)))
(pack-tiers
  (fn (tier b end to lo used d)
    (let ((next (pack-walk b end to lo tier used lo b d)))
      (if (%eq tier PACK-TIERS) next (pack-tiers (%add tier 1) b end next lo used d)))))
(pack-walk
  (fn (b end to had want used lo bm d)
    (if (%lt b end)
      (if (%eq (%word b) 0)
        (pack-walk (%add b 6) end to had want used lo bm d)
        (pack-byte (%read 1 b) (%add lo (%shl (%sub b bm) 6)) b end to had want used lo bm d))
      to)))
;; HAD is where the object comes when the used ones do not go first.
(pack-byte
  (fn (set a b end to had want used lo bm d)
    (if (%eq set 0)
      (pack-walk (%add b 1) end to had want used lo bm d)
      (if (%eq (%and set 1) 0)
        (pack-byte (%shr set 1) (%add a 8) b end to had want used lo bm d)
        (let ((next (%add had (%add (gc-size-at a) 8))))
          (pack-byte (%shr set 1) (%add a 8) b end (if (%eq (pack-due had next used lo want) 1) (pack-one a to d) to)
            next want used lo bm d))))))
(pack-due
  (fn (at end used lo tier)
    (if (%eq (if (%eq tier 0) 0 (pack-used at end (%add used (%mul (%sub tier 1) PACK-TIER)) lo)) 1)
      0
      (if (%eq tier PACK-TIERS) 1 (pack-used at end (%add used (%mul tier PACK-TIER)) lo)))))
(pack-used
  (fn (at end used lo)
    (if (%lt at end)
      (let ((left (%shr (%read 1 (gc-bits lo used at)) (%and (%shr at 3) 7))))
        (if (%eq left 0)
          (pack-used (%add at (%sub 64 (%and at 63))) end used lo)
          (if (%eq (%and left 1) 0) (pack-used (%add at 8) end used lo) 1)))
      0)))
(pack-all
  (fn (p end lo fr d)
    (if (%lt p end)
      (let ((h (%word p))
            (last (%add p (gc-size h)))
            (x (if (pack-holds? (%and h 255)) (pack-refs (%add p 8) last lo fr d) 0)))
        (pack-all (%add last 8) end lo fr d))
      0)))
(pack-refs
  (fn (p last lo fr d)
    (if (%le p last)
      (let ((a (ref-at p)) (x (if (pack-in? p lo fr) (gc-raw p (%word (%add a d))) 0)))
        (pack-refs (%add p 8) last lo fr d))
      0)))
(gc-old-up (fn (n b) (%sub 0 (%and (%sub 0 n) (%sub 0 b)))))
(gc-bits (fn (lo bits a) (%add bits (%shr (%sub a lo) 6))))
(gc-seal
  (fn ()
    (let ((lo (gc-st S-HEAP-LO))
          (bits (gc-st S-FRONTIER))
          (weak (gc-bits lo bits bits))
          (e0 (%add (gc-st S-EPOCH) 1))
          (e (if (%lt EPOCH-MAX e0) 1 e0))
          (ms (%add (gc-st S-MARKS) 8))
          (n (gc-raw weak 0))
          (sp (%here))
          (at (gc-frame-call sp))
          (t1 (gc-stack sp at ms lo bits 0 e))
          (t2 (gc-seal-words (gc-at S-REFILL) (gc-at S-WATCH) ms ms lo bits e))
          (tf (gc-seal-words (gc-at S-FAR) (gc-at S-ARGV) ms ms lo bits e))
          (tn (gc-seal-words (gc-at S-TEXTS) (gc-at S-RAN) ms ms lo bits e))
          (t3 (gc-seal-globals (gc-st S-GLOBALS-LO) (gc-st S-GLOBALS-HI) ms lo bits e))
          (t4 (gc-seal-words (gc-at S-FIN-READY) (gc-at S-FIN-READY) ms ms lo bits e))
          (t5 (gc-seal-words (gc-at S-FIN-NEW) (gc-at S-FIN-NEW) ms ms lo bits e))
          (t6 (gc-seal-words (gc-at S-MOVED) (gc-at S-KEEPS) ms ms lo bits e))
          (z (gc-zero (gc-st S-LINES) (gc-line bits)))
          (young (gc-old-up (%add weak (%shl (%add (%word weak) 1) 3)) BLOCK-BYTES))
          (s0 (gc-set S-BASE lo))
          (s1 (gc-set S-HEAP-LO young))
          (s2 (gc-set S-FRONTIER young))
          (s3 (gc-set S-SCAN young))
          (s4 (gc-set S-BIG young))
          (s5 (heap-budget! (gc-smaller SMALL-ROOM (%sub young lo))))
          (s6 (gc-set S-LIVE 0))
          (si (gc-set S-IDLE 0))
          (s8 (gc-set S-KEPT 0))
          (s9 (gc-set S-MINORS 0))
          (s10 (gc-set S-ALONE 0))
          (s11 (gc-set S-DULL 0))
          (s7 (gc-set S-EPOCH e)))
      (let ((o (gc-set S-BITS bits))) 1))))
(gc-seal-globals
  (fn (from to ms lo bits e)
    (if (%eq from 0)
      0
      (let ((t (gc-seal-words from (%sub to 8) ms ms lo bits e)))
        (gc-seal-globals (%word from) (%word (%add from 8)) ms lo bits e)))))
(gc-seal-words
  (fn (p last top base lo bits e)
    (if (%le p last)
      (let ((a (ref-at p)) (next (%add p 8)))
        (if (if (%lt a lo) 0 (if (%lt a bits) (if (%eq (%shr (%word a) HDR-MARK-SHIFT) e) 0 1) 0))
          (gc-seal-words next last (gc-seal-new a (%word a) top lo bits e) base lo bits e)
          (gc-seal-words next last top base lo bits e)))
      (if (%lt base top)
        (let ((t (%sub top 8)) (a (%word t))) (gc-seal-words (%add a 8) (%add a (gc-size-at a)) t base lo bits e))
        top))))
(gc-seal-new
  (fn (a h top lo bits e)
    (let ((m (%write 1 (%add a HDR-MARK-BYTE) e)) (k (%and h 255)))
      (if (%eq k K-WEAK)
        (let ((w (gc-seal-weak a (gc-bits lo bits bits))) (p (%poke top a))) (%add top 8))
        (if (%lt K-SCANNED-MAX k)
          top
          (let ((b (gc-seal-bits (%add a 8) (%add a (gc-size h)) lo bits)) (p (%poke top a))) (%add top 8)))))))
(gc-seal-weak (fn (a weak) (let ((n (%add (%word weak) 1)) (p (%poke (%add weak (%shl n 3)) a))) (%poke weak n))))
(gc-seal-bits
  (fn (p last lo bits)
    (if (%le p last)
      (let ((b (gc-bits lo bits p)) (x (%write 1 b (%or (%read 1 b) (%shl 1 (%and (%shr p 3) 7))))))
        (gc-seal-bits (%add p 8) last lo bits))
      0)))
(gc-old
  (fn (ms lo fr lines e)
    (let ((base (gc-st S-BASE))
          (bits (gc-st S-BITS))
          (weak (gc-bits base bits bits))
          (w (gc-old-weak (%add weak 8) (%word weak))))
      (gc-old-run base bits base bits ms lo fr lines e))))
(gc-old-weak (fn (p n) (if (%lt 0 n) (let ((r (gc-weak-push (%word p)))) (gc-old-weak (%add p 8) (%sub n 1))) 0)))
(gc-old-run
  (fn (at end base bits ms lo fr lines e)
    (if (%lt at end)
      (let ((left (%shr (%add (%sub end at) (%sub OLD-PAGE 1)) PAGE-SHIFT))
            (n (if (%lt left OLD-RUN) left OLD-RUN))
            (r (%written at n ms))
            (x (gc-old-pages 0 n at base bits ms lo fr lines e)))
        (gc-old-run (%add at (%mul n OLD-PAGE)) end base bits ms lo fr lines e))
      0)))
(gc-old-pages
  (fn (i n at base bits ms lo fr lines e)
    (if (%lt i n)
      (let ((page (%add at (%mul i OLD-PAGE)))
            (x
              (if (%eq (%word (%add ms (%shl i 3))) 0)
                0
                (gc-old-page page (gc-smaller bits (%add page OLD-PAGE)) (gc-bits base bits page)
                  (%add ms (%mul OLD-RUN 8)) lo fr lines e))))
        (gc-old-pages (%add i 1) n at base bits ms lo fr lines e))
      0)))
(gc-old-page
  (fn (p end bit ms lo fr lines e)
    (if (%lt p end)
      (let ((set (%read 1 bit))
            (x (if (%eq set 255) (gc-words p (%add p 56) ms lo fr lines e) (gc-old-some set p ms lo fr lines e))))
        (gc-old-page (%add p 64) end (%add bit 1) ms lo fr lines e))
      0)))
(gc-old-some
  (fn (set p ms lo fr lines e)
    (if (%eq set 0)
      0
      (let ((x (if (%eq (%and set 1) 0) 0 (gc-words p p ms lo fr lines e))))
        (gc-old-some (%shr set 1) (%add p 8) ms lo fr lines e)))))
;; Of an image that will be packed, S-MOVED tells first where to note the next object that is hashed.
(heap-saved! (fn () (gc-set S-MOVED (%add (gc-st S-MARKS) PACK-HASHED))))
(heap-pace! (fn (k whole) (let ((w (gc-set S-WHOLE whole))) (gc-set S-PACE (%shl k PACE-SHIFT)))))
(heap-budget!
  (fn (bytes)
    (let ((set (gc-set S-FLOOR bytes))
          (look (gc-set S-LOOK 0))
          (from (gc-st S-FRONTIER))
          (wide (if (%lt LARGE-FROM bytes) (%madvise from (%sub (gc-st S-HEAP-HI) from) ADVISE-LARGE) 0)))
      (gc-set S-BUDGET bytes))))
(heap-small!
  (fn ()
    (if (if (%eq (gc-st S-QUIET) 0) (%lt (%mul 8 BLOCK-BYTES) (gc-st S-FLOOR)) 0)
      (heap-budget! (%mul 8 BLOCK-BYTES))
      0)))
(heap-on-watch! (fn (f) (%poke (gc-at S-WATCH) f)))
;; A step that is no part of the program (a compile) runs apart: a finalizer is code of the program, so it waits until
;; the step is over.
;; It borrows room as well: what it makes is dead when it ends, so a collection then has little to trace, and one in its
;; middle has it all.
(STEP-ROOM 131072)
(heap-apart
  (fn (f)
    (let ((h (gc-hook))
          (off (gc-set S-HOOK 0))
          (was (gc-st S-GCS))
          (live (gc-own-live))
          (given (gc-given-out))
          (used (gc-used))
          (more (gc-set S-BUDGET (%add (gc-st S-BUDGET) STEP-ROOM)))
          (r (f))
          (kept (if (%eq was (gc-st S-GCS)) 0 (gc-step-kept (%sub (gc-own-live) live) (%sub (gc-given-out) given))))
          (own (gc-set S-STEP-NEW (%add (gc-st S-STEP-NEW) (gc-larger 0 (%sub (gc-used) used)))))
          (back (gc-repaid was))
          (rel
            (if (if (%eq (gc-st S-QUIET) 0) (%lt (gc-st S-FLOOR) MIN-BUDGET) 0)
              (if (%lt (gc-larger 131072 (%shr (gc-own-live) 2)) (%sub (gc-given-out) given)) (gc-full) 0)
              0))
          (on (if (%ptr? h) (heap-on-ready! h) 0)))
      r)))
;; What a step made stays out of the count as long as it is there: S-STEP-NEW until the next collection, then S-STEPS,
;; by which the program's own part did not grow. A program that asks for a full collection gets the true count.
(gc-within (fn (n most) (gc-larger 0 (gc-smaller n most))))
(gc-own-live (fn () (%sub (gc-st S-LIVE) (gc-st S-STEPS))))
(gc-step-kept (fn (grown given) (gc-set S-STEPS (%add (gc-st S-STEPS) (gc-within grown given)))))
(gc-repaid
  (fn (was)
    (if (%eq was (gc-st S-GCS)) (let ((less (gc-set S-BUDGET (%sub (gc-st S-BUDGET) STEP-ROOM)))) (gc-point)) 0)))
(heap-on-ready! (fn (f) (%poke (gc-at S-HOOK) f)))
(heap-finalize!
  (fn (o) (let ((c (%cons o (quote ()))) (l (gc-put! c PAIR-CDR (gc-new-fins)))) (%poke (gc-at S-FIN-NEW) c))))
(heap-ready! (fn () (let ((r (gc-fins)) (z (%poke (gc-at S-FIN-READY) (quote ())))) r)))
(heap-left! (fn (xs) (%poke (gc-at S-FIN-READY) xs)))
(gc-put! (fn (c i v) (%poke (%add (%addr c) (%shl i 3)) v)))
(gc-pair? (fn (l) (%eq? (%kind l) (quote list))))
(gc-fin-scan
  (fn (l keep ready old ms lo fr lines e)
    (if (%eq? (%kind l) (quote list))
      (let ((next (%cdr l))
            (m (if (gc-marked? (%addr l) lo fr e) 0 (gc-mark-new (%addr l) (%word (%addr l)) ms lo lines e))))
        (if (gc-marked? (%addr (%car l)) lo fr e)
          (let ((x (gc-put! l PAIR-CDR keep))) (gc-fin-scan next l ready old ms lo fr lines e))
          (let ((x (gc-put! l PAIR-CDR ready))) (gc-fin-scan next keep l old ms lo fr lines e))))
      (let ((k (%poke (gc-at S-FIN-NEW) (gc-fin-turned keep (quote ()) (quote ()))))
            (r (gc-fin-turned ready old old))
            (p (%poke (gc-at S-FIN-READY) r)))
        (gc-fin-revive r old ms lo fr lines e)))))
(gc-fin-turned
  (fn (l stop back)
    (if (if (gc-pair? l) (%eq? l stop) 1)
      back
      (let ((next (%cdr l)) (x (gc-put! l PAIR-CDR back))) (gc-fin-turned next stop l)))))
(gc-fin-revive
  (fn (l stop ms lo fr lines e)
    (if (if (gc-pair? l) (%eq? l stop) 1)
      0
      (let ((t (gc-mark-slot (%add (%addr l) (%shl PAIR-CAR 3)) ms lo fr lines e)))
        (gc-fin-revive (%cdr l) stop ms lo fr lines e)))))
(gc-dying
  (fn (weak held ms lo fr lines e)
    (let ((t (gc-mark-slot (gc-at S-FIN-READY) ms lo fr lines e))
          (fin (gc-fin-scan (gc-new-fins) (quote ()) (gc-fins) (gc-fins) ms lo fr lines e))
          (woken (gc-fired ms lo fr lines e))
          (eph (gc-eph-all weak ms lo fr lines e)))
      (%sub (gc-st S-LIVE) held))))
(heap-boot
  (let ((b (gc-set S-FLOOR MIN-BUDGET))
        (k (gc-set S-PACE (%shl 3 PACE-SHIFT)))
        (w (gc-set S-WHOLE ROOM-WHOLE))
        (n (%poke (gc-at S-FIN-NEW) (quote ())))
        (r (%poke (gc-at S-FIN-READY) (quote ()))))
    (%poke (gc-at S-REFILL) (if (%eq COLLECTS 0) (quote ()) heap-refill))))
(on-overflow (fn (f) (%poke (gc-at S-OVERFLOW) f)))
(on-nomem (fn (f) (%poke (gc-at S-NOMEM) f)))
;; A large page is 2 MB at once: the first megabytes of a heap come in small ones, or a program that keeps one would pay
;; for two.
(LARGE-FROM 16777216)
(HEAP-FIRST 67108864)
(GROW-BYTES 65536)
(GROW-WIDE 1048576)
(heap-on-probe! (fn (f) (%poke (gc-at S-PROBE) f)))
(heap-cap!
  (fn (bytes)
    (gc-set S-HEAP-HI
      (gc-smaller (gc-st S-HEAP-HI)
        (gc-larger (gc-st S-FRONTIER) (%add (gc-st S-HEAP-LO) (gc-larger bytes MIN-BUDGET)))))))
