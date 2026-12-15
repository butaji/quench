//! An ahead lane body (`ahead_images`) published in a VM and run as the interpreter would.


use crate::compiled_unit_tests::prelude::*;
use crate::compiled::lane_method::{LaneMethodFacts, finish_lane_method};
use crate::compiled::lane_compile::dependencies::LaneDependencies;
use quench_runtime::staged::Stage as _;
use quench_runtime::staged::machine::{
    MachineAccess as _, MachineFlow as _, MachineScalar as _, MachineStage,
};
use quench_runtime::vm::specializer::Specializer as _;
use crate::compiled::object_slots::NativeFieldLoad;

use crate::compiled::lane_compile::*;

mod tests {
    use crate::compiled_ext_traits::*;
    use quench_runtime::vm::engine_types::AheadImages;
    use crate::compiled::lane_compile::*;
    use quench_runtime::test_host::TestHost;
    use quench_runtime::test_support::on_compile_stack;

    /// An ahead image of a sum and a field read serves the loading VM: the program prints what
    /// the interpreter prints, and the image's base body of `add` has records control enters.
    #[test]
    fn an_ahead_lane_body_runs_as_the_interpreter_does() {
        on_compile_stack(|| {
            let source = "var o = {x: 7}; function get(p){return p.x;} function add(a,b){return a+b;}\n\
                print(add(2,3.5)); print(get(o));";
            let program = quench_runtime::Engine::specialize(source, "ahead-body.js").unwrap();
            let images = AheadImages::compile(&program).unwrap();
            let add = program
                .functions
                .iter()
                .position(|body| {
                    body.header()
                        .name
                        .is_some_and(|atom| &program.atoms[atom.index()] == "add")
                })
                .unwrap();
            let base = &images
                .image
                .functions
                .iter()
                .find(|function| function.id as usize == add)
                .expect("an image function for add")
                .base;
            assert!(
                base.pc_offsets.iter().any(|offset| *offset != u32::MAX),
                "the base body of add has an entry at some pc"
            );
            let expected = output_with(source, None);
            assert_eq!(expected, ["5.5", "7"]);
            assert_eq!(output_with(source, Some(&images.to_bytes())), expected);
        });
    }

    /// The program's output with `images` loaded (none: the interpreter alone), the functions
    /// run hot enough that a compile would publish their bodies.
    fn output_with(source: &str, images: Option<&[u8]>) -> Vec<String> {
        let program = quench_runtime::Engine::specialize(source, "ahead-run.js").unwrap();
        let lines = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut vm = quench_runtime::test_support::vm(TestHost::writing_to(lines.clone()));
        if let Some(file) = images {
            vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
            vm.load_ahead_images(AheadImages::from_bytes(file).unwrap())
                .expect("ahead image links");
        }
        quench_runtime::test_support::execute(&mut vm, &program).unwrap();

        lines.borrow().clone()
    }

    /// An ahead-compiled numeric function and a property-reading function print what the
    /// interpreter prints, whichever of their guards leave for the generic path.
    #[test]
    fn ahead_compiled_numeric_and_property_functions_match_the_interpreter() {
        on_compile_stack(|| {
            let source = "function mix(a,b){let t=0;for(let i=0;i<a;i=i+1){t=t+i*b-(i%3);}return t;}\n\
                function read(p){return p.x+p.y;}\n\
                let o={x:1.5,y:2};let total=0;\n\
                for(let i=0;i<3000;i=i+1){total=total+mix(10,0.5)+read(o);}\n\
                print(total);print(mix(7,3));print(read({x:'a',y:1}));print(read({y:4,x:6}));";
            let program = quench_runtime::Engine::specialize(source, "ahead-run.js").unwrap();
            let images = AheadImages::compile(&program).unwrap();
            assert!(
                !images.is_empty(),
                "the numeric function has an ahead image"
            );
            let expected = output_with(source, None);
            assert_eq!(expected.len(), 4);
            assert_eq!(output_with(source, Some(&images.to_bytes())), expected);
        });
    }

    /// A VM keeps the loaded images only for the program they were compiled from.
    #[test]
    fn ahead_images_serve_only_the_program_they_were_compiled_from() {
        on_compile_stack(|| {
            let program =
                quench_runtime::Engine::specialize("function add(a,b){return a+b;}", "ahead-a.js")
                    .unwrap();
            let other =
                quench_runtime::Engine::specialize("function add(a,b){return a-b;}", "ahead-b.js")
                    .unwrap();
            let file = AheadImages::compile(&program).unwrap().to_bytes();
            for (served, expected) in [(&program, true), (&other, false)] {
                let mut vm = quench_runtime::test_support::vm(TestHost::default());
                vm.load_ahead_images(AheadImages::from_bytes(&file).unwrap())
                    .expect("ahead image links");
                assert_eq!(
                    vm.programs
                        .ahead_images(quench_runtime::vm::program_store::ProgramId::MAIN, served)
                        .is_some(),
                    expected
                );
            }
        });
    }

    /// An image file from another build (its header differs) is not read at all.
    #[test]
    fn images_of_another_build_are_rejected() {
        on_compile_stack(|| {
            let program =
                quench_runtime::Engine::specialize("function add(a,b){return a+b;}", "ahead-a.js")
                    .unwrap();
            let mut file = AheadImages::compile(&program).unwrap().to_bytes();
            assert!(AheadImages::from_bytes(&file).is_ok());
            file[8] ^= 1;
            assert!(AheadImages::from_bytes(&file).is_err());
        });
    }

    /// A body that names atoms (a store) names them by symbol: the loading VM
    /// numbers them itself, so the program prints what the interpreter prints.
    #[test]
    fn an_ahead_body_resolves_the_atoms_it_names_in_the_loading_vm() {
        on_compile_stack(|| {
            let source = "globalThis.o = {}; function put(p){p.value = 6; return p.value;}\n\
                for (var i = 0; i < 3000; i++) put(o); print(put(o)); print(o.value);";
            let program = quench_runtime::Engine::specialize(source, "ahead-atoms.js").unwrap();
            let file = AheadImages::compile(&program).unwrap().to_bytes();
            let expected = output_with(source, None);
            assert_eq!(expected, ["6", "6"]);
            assert_eq!(output_with(source, Some(&file)), expected);
        });
    }
}
