# Hand-written site markers

Every site the derivation-debt scan (`staged/derivation_debt.txt`) and the behaviour scan (emits machine code by
hand, dispatches per opcode or row, branches per tier) find carries a comment block:

    // HAND-WRITTEN [<what the scan found>]
    // Why: <what this code decides by hand>
    // Delete by: <the staged row, row query, edge fact or Emit projection that replaces it>

`locate.py ROOT > sites.jsonl` lists the sites (file, enclosing function, line, tokens). `insert.py ROOT sites.jsonl`
writes the tag lines with `TODO-WHY` / `TODO-HOW` placeholders for new sites. Deleting a site deletes its block.
The comment text never spells a scanned token (`Op::`, `Operation::` ...), so the markers do not move the debt count.
