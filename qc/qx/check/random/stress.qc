("(gc-larger n (gc-larger GROW-BYTES (%sub (gc-st S-BUDGET) (gc-st S-SPENT))))"
  "(if (%eq (gc-small) 1) n (gc-larger n (gc-larger GROW-BYTES (%sub (gc-st S-BUDGET) (gc-st S-SPENT)))))")
("(f (gc-set S-FRONTIER end))) (gc-take a end))"
  "(f (gc-set S-FRONTIER end))) (gc-take a (if (%eq (gc-small) 1) (gc-up (%add a n) LINE-BYTES) end)))")
("(%lt (gc-st S-SPENT) (gc-st S-LOOK))" "(if (%eq (gc-small) 1) 0 (%lt (gc-st S-SPENT) (gc-st S-LOOK)))")
("(%lt spent most)" "(if (%eq (gc-small) 1) 0 (%lt spent most))")
("(let ((c (gc-set-at S-CURSOR a)) (l (gc-set-at S-LIMIT end))"
  "(let ((f (gc-bad a end)) (c (gc-set-at S-CURSOR a)) (l (gc-set-at S-LIMIT end))")
("(gc-take\n"
  "(gc-small (fn () (if (%lt (%sub (gc-st S-FRONTIER) (gc-st S-HEAP-LO)) 524288) 1 0)))\n(gc-bad (fn (a end) (if (%lt \
   a end) (let ((x (%poke a 0x00000bad0bad0bad))) (gc-bad (%add a 8) end)) 0)))\n(gc-take\n")
