use super::*;

/// Records each primitive the rules call, in order, and answers with the configured completions.
#[derive(Default)]
struct Rules {
    leaf: bool,
    leaf_header: Option<u32>,
    complete_leaf: Option<u32>,
    header: Option<u32>,
    run: Option<usize>,
    side: Option<u32>,
    log: Vec<&'static str>,
}

impl ScriptReturn for Rules {
    type Value = u32;
    type Returned = u32;
    fn leaf(&self) -> bool {
        self.leaf
    }
    fn leaf_header(&mut self, _value: u32) -> Option<u32> {
        self.log.push("leaf_header");
        self.leaf_header
    }
    fn complete_leaf(&mut self, _value: u32) -> Option<u32> {
        self.log.push("complete_leaf");
        self.complete_leaf
    }
    fn plain_header(&mut self, _value: u32) -> Option<u32> {
        self.log.push("plain_header");
        self.header
    }
    fn returning_run(&mut self) -> Option<usize> {
        self.log.push("returning_run");
        self.run
    }
    fn pop_returning(&mut self, _above: usize) {
        self.log.push("pop_returning")
    }
    fn side_return(&mut self, _value: u32) -> Option<u32> {
        self.log.push("side_return");
        self.side
    }
}

#[test]
fn a_returning_run_pops_before_its_header_and_a_run_free_return_takes_the_side_record() {
    let mut run = Rules {
        run: Some(2),
        header: Some(7),
        ..Rules::default()
    };
    assert_eq!(step_return_past_header_of(&mut run, 1), Some(7));
    assert_eq!(run.log, ["returning_run", "pop_returning", "plain_header"]);

    let mut side = Rules {
        side: Some(9),
        ..Rules::default()
    };
    assert_eq!(step_return_past_header_of(&mut side, 1), Some(9));
    assert_eq!(side.log, ["returning_run", "side_return"]);
}

#[test]
fn a_plain_header_completes_before_any_run_and_a_leaf_completes_alone() {
    let mut plain = Rules {
        header: Some(5),
        run: Some(3),
        ..Rules::default()
    };
    assert_eq!(step_activation_return_of(&mut plain, 1), Some(5));
    assert_eq!(plain.log, ["plain_header"]);

    let mut leaf = Rules {
        leaf: true,
        header: Some(5),
        complete_leaf: Some(4),
        ..Rules::default()
    };
    assert_eq!(step_activation_return_of(&mut leaf, 1), Some(4));
    assert_eq!(leaf.log, ["complete_leaf"]);

    let mut past = Rules {
        leaf: true,
        complete_leaf: Some(4),
        ..Rules::default()
    };
    assert_eq!(step_return_past_op_of(&mut past, 1), Some(4));
    assert_eq!(past.log, ["complete_leaf"]);

    // A leaf's record in an activation no leaf entry made: no leaf runs, so its header returns.
    let mut entered = Rules {
        leaf: true,
        header: Some(5),
        ..Rules::default()
    };
    assert_eq!(step_return_past_op_of(&mut entered, 1), Some(5));
    assert_eq!(entered.log, ["complete_leaf", "plain_header"]);
}
