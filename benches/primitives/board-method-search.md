# Queens method search

`board-method-search` is a Lua/C control for the recursive method-based Queens
search. It keeps the four lists at the same lengths as the stock code: 8 free
rows, 16 each of the two diagonals, and 8 result rows. The single board object
uses the same receiver in `get_row_column`, `set_row_column`, and the recursive
`place_queen`. Each solve tests 876 candidates, marks 113 squares, restores 105
losing marks, and sums the successful rows to 162.

At the pinned Linux x86-64 735eafb0 release, `round.py --rounds 100` compared
100 and 300 rounds. Instructions per candidate were:

| C | AOT | Default | No-JIT |
| ---: | ---: | ---: | ---: |
| 8.52 | 17.05 | 62.11 | 292.12 |

The C hot path is three short-circuit byte tests followed by three occupancy
byte writes on a placement. AOT costs about twice the C instruction count per
candidate. Default and no-JIT add the general object and indexed-list
operations around the same search. The class-miss continuation did not change
this probe's counts.

The Lua and C outputs matched at 100 and 300 rounds. `tests/answers.py` also
checked this probe at 1, 3, and 40 rounds in no-JIT, default, and AOT.
