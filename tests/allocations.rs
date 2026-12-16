//! Count real allocator calls only during execution, on the test thread.
//! The allocator adapter is confined to this test binary.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};
use tara::{execute, format::*, verify, Limits};

const ELEMENTS: usize = 1024;
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Counts {
    allocations: usize,
    buffers: usize,
    released: usize,
}

thread_local! { static COUNTS:Cell<Option<Counts>> = const {Cell::new(None)}; }
struct Meter;
#[global_allocator]
static GLOBAL: Meter = Meter;

// SAFETY: every request passes through to System with the original
// pointer and layout. The thread-local counter performs no allocation.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size(), true);
        COUNTS.with(|c| {
            if let Some(mut n) = c.get() {
                n.allocations += 1;
                n.buffers += usize::from(layout.size() == ELEMENTS * 8);
                c.set(Some(n));
            }
        });
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record(layout.size(), false);
        COUNTS.with(|c| {
            if let Some(mut n) = c.get() {
                n.released += usize::from(layout.size() == ELEMENTS * 8);
                c.set(Some(n));
            }
        });
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn measure(rounds: usize, tail: &[(Code, Id, Id)], trap: bool) -> Counts {
    use Code::*;
    let mut ops = vec![];
    let mut emit = |code, a, b| ops.push(Op { code, a, b, c: 0 });
    emit(Const, 0, 0);
    emit(NewArray, 1, 0);
    let mut slots = vec![Kind::Int, Kind::Array, Kind::Array];
    for _ in 0..rounds {
        emit(Take, 2, 1);
        emit(Take, 1, 2);
        emit(Borrow, slots.len() as Id, 1);
        slots.push(Kind::Slice);
    }
    for &(code, a, b) in tail {
        emit(code, a, b);
    }
    let module = verify(Module {
        dispatch: vec![],
        hierarchy: vec![],
        shapes: vec![],
        constants: vec![Value::Int(0)],
        functions: vec![Function {
            name: "entry".into(),
            arity: 0,
            result: Kind::Nil,
            slots,
            lists: vec![vec![0; ELEMENTS], vec![1, 0, 0], vec![1]],
            blocks: vec![Block {
                param: NONE,
                ops,
                end: End::Return(NONE),
            }],
        }],
    })
    .unwrap();
    count(&module, trap)
}

fn count(module: &tara::Verified, trap: bool) -> Counts {
    COUNTS.with(|c| c.set(Some(Counts::default())));
    let result = execute(module, Limits::default(), &mut std::io::sink());
    let measured = COUNTS.with(|c| c.take().unwrap());
    assert_eq!(result.is_err(), trap);
    assert_eq!(measured.buffers, measured.released);
    measured
}

#[test]
fn transfers_and_loans_do_not_allocate_and_every_buffer_is_freed() {
    use Code::*;
    let baseline = measure(0, &[], false);
    assert_eq!(baseline.buffers, 1);
    assert_eq!(measure(1000, &[], false), baseline);
    assert_eq!(measure(1, &[(Drop, 1, 0)], false), baseline);
    assert_eq!(
        measure(1, &[(CopyBuffer, 2, 2), (Take, 1, 2)], false).buffers,
        2
    );
    assert_eq!(
        measure(1, &[(CopyBuffer, 2, 2), (DivI, 0, 0)], true).buffers,
        2
    );
}

// Compile outside the measured interval. Each text payload is exactly
// ELEMENTS*8 bytes so its allocation is distinct from slots and frames.
#[test]
fn compiled_scopes_release_on_iterations_early_returns_and_nested_traps() {
    use std::{fs, process::Command};
    let path = std::env::temp_dir().join(format!("tara-alloc-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    for (body, trap, expected) in [
        ("for(make i=0;i<32;i=i+1){make owner=buffer()}", false, 32),
        (
            "func early(x){make y=buffer() if(true){return x}return y} make z=early(buffer())",
            false,
            2,
        ),
        (
            "func fail(x){make y=buffer() show(1/0)} make z=buffer() fail(buffer())",
            true,
            3,
        ),
        ("make a=buffer() if(true){make b=a} a=buffer()", false, 2),
    ] {
        let source = format!(
            "func buffer(){{return text(\"{}\")}} {body}",
            "x".repeat(ELEMENTS * 8)
        );
        fs::write(path.join("alloc.tara"), source).unwrap();
        assert!(Command::new(env!("CARGO_BIN_EXE_Tara"))
            .current_dir(&path)
            .args(["build", "alloc.tara"])
            .status()
            .unwrap()
            .success());
        let m = verify(read(&path.join("alloc.tbc")).unwrap()).unwrap();
        assert_eq!(count(&m, trap).buffers, expected);
    }
    fs::remove_dir_all(path).unwrap();
}

// Track live payload bytes separately from VM frame and slot allocations.
// An odd element count keeps these sizes distinct from aligned slot storage.
const SAMPLES: usize = 50_003;
thread_local! { static PAYLOAD: Cell<Option<(usize,usize,usize,usize)>> = const {Cell::new(None)}; }
fn record(size: usize, alloc: bool) {
    PAYLOAD.with(|meter| {
        if let Some((wanted, mut live, mut peak, mut count)) = meter.get() {
            if size == wanted {
                if alloc {
                    live += size;
                    peak = peak.max(live);
                    count += 1;
                } else {
                    live -= size;
                }
                meter.set(Some((wanted, live, peak, count)));
            }
        }
    });
}

#[test]
fn packed_storage_scales_with_width_and_only_cloning_duplicates_it() {
    use Code::*;
    for (value, width) in [
        (
            Value::Fixed(tara::number::Number::integer(Kind::U8, false, 42).unwrap()),
            1,
        ),
        (
            Value::Fixed(tara::number::Number::integer(Kind::I16, false, 42).unwrap()),
            2,
        ),
        (Value::Char('π'), 4),
        (Value::Int(42), 8),
        (
            Value::Fixed(tara::number::Number::integer(Kind::U128, false, 42).unwrap()),
            16,
        ),
    ] {
        let kind = value.kind();
        let owner = kind.array().unwrap();
        let mut ops = vec![];
        let mut emit = |code, a, b| ops.push(Op { code, a, b, c: 0 });
        emit(Const, 0, 0);
        emit(NewArray, 1, 0);
        emit(Take, 2, 1);
        emit(Borrow, 3, 1);
        emit(CopyBuffer, 1, 2);
        let program = verify(Module {
            dispatch: vec![],
            hierarchy: vec![],
            shapes: vec![],
            constants: vec![value],
            functions: vec![Function {
                name: "entry".into(),
                arity: 0,
                result: Kind::Nil,
                slots: vec![kind, owner, owner, owner.borrow(false).unwrap()],
                lists: vec![vec![0; SAMPLES], vec![2], vec![3]],
                blocks: vec![Block {
                    param: NONE,
                    ops,
                    end: End::Return(NONE),
                }],
            }],
        })
        .unwrap();
        let size = SAMPLES * width;
        PAYLOAD.with(|m| m.set(Some((size, 0, 0, 0))));
        execute(&program, Limits::default(), &mut std::io::sink()).unwrap();
        let (_, live, peak, allocations) = PAYLOAD.with(|m| m.take().unwrap());
        assert_eq!((live, peak, allocations), (0, 2 * size, 2), "{kind:?}");
    }
}

#[test]
fn shared_objects_release_one_buffer_on_last_drop_or_trap() {
    use Code::*;
    let measure = |copies: usize, trap: bool| {
        let mut ops = vec![];
        let mut emit = |code, a, b| ops.push(Op { code, a, b, c: 0 });
        emit(Const, 0, 0);
        emit(NewArray, 1, 0);
        emit(Construct, 2, 1);
        emit(Downgrade, 4, 2);
        for _ in 0..copies {
            emit(Move, 3, 2);
        }
        emit(Drop, 2, 0);
        if trap {
            emit(DivI, 0, 0);
        } else {
            emit(Drop, 3, 0);
        }
        let module = verify(Module {
            dispatch: vec![],
            hierarchy: vec![],
            shapes: vec![vec![Kind::Array]],
            constants: vec![Value::Int(0)],
            functions: vec![Function {
                name: "entry".into(),
                arity: 0,
                result: Kind::Nil,
                slots: vec![
                    Kind::Int,
                    Kind::Array,
                    Kind::Object(0),
                    Kind::Object(0),
                    Kind::Weak(0),
                ],
                lists: vec![vec![0; ELEMENTS], vec![1], vec![2]],
                blocks: vec![Block {
                    param: NONE,
                    ops,
                    end: End::Return(NONE),
                }],
            }],
        })
        .unwrap();
        count(&module, trap)
    };
    let one = measure(1, false);
    assert_eq!(one.buffers, 1);
    assert_eq!(measure(1000, false), one);
    assert_eq!(measure(1000, true).buffers, 1);
}
