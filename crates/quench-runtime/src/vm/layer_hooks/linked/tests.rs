use super::*;

#[test]
fn publication_keeps_the_first_static_table() {
    static FIRST: [u8; 2] = [1, 2];
    static SECOND: [u8; 2] = [3, 4];
    let linked = Linked::unlinked();
    assert!(linked.get().is_none());
    linked.install(&FIRST);
    linked.install(&SECOND);
    assert!(ptr::eq(linked.get().unwrap(), &FIRST));
}

#[test]
fn concurrent_installers_observe_the_same_table() {
    static TABLES: [usize; 4] = [0, 1, 2, 3];
    let linked = Linked::unlinked();
    let start = std::sync::Barrier::new(TABLES.len());
    std::thread::scope(|scope| {
        for table in &TABLES {
            let (start, linked) = (&start, &linked);
            scope.spawn(move || {
                start.wait();
                linked.install(table);
                let first = linked.get().unwrap();
                start.wait();
                assert!(ptr::eq(first, linked.get().unwrap()));
                assert!(ptr::eq(first, &TABLES[*first]));
            });
        }
    });
}
