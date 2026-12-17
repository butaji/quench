//! Moving the memory a machine built at term level (boot and the DSL's own cells) onto the
//! word heap, address for address, so residual code that names an address finds the same cell.
//! A closure in a cell is code, not data: it is left nil and returned as an install, which the
//! partial evaluator specializes and stores before the program runs (`pe-program-with`).

use crate::domain::Domain;
use crate::heap::Heap;
use crate::kernel::Machine;
use crate::term::T;

/// Copies every cell of `m` into `heap` (which must have no cells yet). Returns the installs
/// `(addr index closure)` as one term list, for `pe-program-with`; `addr` is the term-world
/// address, which the heap maps to the boot cell (`cell_addr`).
pub fn transfer(m: &mut Machine, heap: &mut Heap) -> T {
    let mut installs = Vec::new();
    for (addr, cell) in m.heap.iter().enumerate() {
        let fresh = heap.cell_new(cell.len());
        let block = heap.cell_addr(fresh).expect("a fresh cell has an address");
        for (i, &v) in cell.iter().enumerate() {
            if m.store.head(v).is_some_and(|s| m.store.name(s) == "closure") {
                installs.push((addr, i, v));
            } else {
                let word = heap.from_term(&m.store, v);
                heap.cell_store(block, i, word);
            }
        }
    }
    heap.import_facts(m);
    heap.pin_boot_cells();
    let items: Vec<T> = installs
        .into_iter()
        .map(|(addr, i, v)| {
            let (a, k) = (m.store.int(addr as i64), m.store.int(i as i64));
            m.store.list(&[a, k, v])
        })
        .collect();
    m.store.list(&items)
}
