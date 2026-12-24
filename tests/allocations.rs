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
        sums: vec![],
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
thread_local! { static HEAP: Cell<Option<(usize,usize)>> = const {Cell::new(None)}; }
fn record(size: usize, alloc: bool) {
    HEAP.with(|meter| {
        if let Some((mut live, peak)) = meter.get() {
            if alloc {
                live += size;
            } else {
                live -= size;
            }
            meter.set(Some((live, peak.max(live))));
        }
    });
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
            sums: vec![],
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
            sums: vec![],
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

#[test]
fn dynamic_calls_reuse_frames_and_inherited_fields_share_one_allocation() {
    use std::{fs, mem::size_of, process::Command};
    let dir = std::env::temp_dir().join(format!("tara-dispatch-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    // Use enough inherited fields to distinguish the object allocation
    // from the frame stack and other small allocations in this program.
    let fields = 37;
    let declarations = (0..fields)
        .map(|i| format!("private f{i}:int "))
        .collect::<String>();
    let init = (0..fields).map(|i| format!("f{i}=0 ")).collect::<String>();
    let object_bytes = 2 * size_of::<usize>() + fields * size_of::<Value>();
    let previous = 2 * size_of::<usize>() + fields * size_of::<std::cell::RefCell<Value>>();
    let measure = |rounds| {
        let source = format!(
            "trait Tick{{func tick():void}}
            class Base{{{declarations} init(){{{init}}} public func step(){{f0+=1}}}}
            class A:Base,Tick {{public func tick():void{{self.step()}}}}
            class B:Tick {{public func tick():void{{}}}}
            make c:Tick=A() make i=0 while(i<{rounds}){{c.tick() i+=1}}"
        );
        fs::write(dir.join("counter.tara"), source).unwrap();
        assert!(Command::new(env!("CARGO_BIN_EXE_Tara"))
            .current_dir(&dir)
            .args(["build", "counter.tara"])
            .status()
            .unwrap()
            .success());
        let verified = verify(read(&dir.join("counter.tbc")).unwrap()).unwrap();
        assert_eq!(verified.module().dispatch.len(), 1);
        assert_eq!(verified.module().dispatch[0].targets.len(), 2);
        PAYLOAD.with(|m| m.set(Some((object_bytes, 0, 0, 0))));
        HEAP.with(|m| m.set(Some((0, 0))));
        let counts = count(&verified, false);
        let (remaining, peak_heap) = HEAP.with(|m| m.take().unwrap());
        assert_eq!(remaining, 0);
        let (_, live, peak, allocations) = PAYLOAD.with(|m| m.take().unwrap());
        assert_eq!((live, peak, allocations), (0, object_bytes, 1));
        (counts, peak_heap)
    };
    let one = measure(1);
    assert_eq!(one, measure(100_000));
    println!("{fields} fields including reference counts: {object_bytes} bytes (previous layout {previous}). Allocations for 1 or 100000 calls: {}",one.0.allocations);
    println!("Peak live bytes in execute: {}", one.1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn generic_calls_match_concrete_bytecode_and_peak_heap() {
    use std::{fs, process::Command};
    let dir = std::env::temp_dir().join(format!("tara-generic-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let measure = |signature: &str, rounds: usize| {
        let source =
            format!("func step{signature}{{return x+1}} make i=0 while(i<{rounds}){{i=step(i)}}");
        fs::write(dir.join("step.tara"), source).unwrap();
        assert!(Command::new(env!("CARGO_BIN_EXE_Tara"))
            .current_dir(&dir)
            .args(["build", "step.tara"])
            .status()
            .unwrap()
            .success());
        let bytes = fs::read(dir.join("step.tbc")).unwrap();
        let m = verify(decode(&bytes).unwrap()).unwrap();
        assert_eq!(m.module().functions.len(), 2);
        HEAP.with(|meter| meter.set(Some((0, 0))));
        let counts = count(&m, false);
        let (remaining, peak) = HEAP.with(|meter| meter.take().unwrap());
        assert_eq!(remaining, 0);
        (bytes, counts, peak)
    };
    let generic = measure("<T:Number>(x:T):T", 100_000);
    assert_eq!(generic, measure("(x:int):int", 100_000));
    let once = measure("<T:Number>(x:T):T", 1);
    assert_eq!((once.1, once.2), (generic.1, generic.2));
    println!(
        "Concrete and generic: {} byte TBC, {} allocations, {} peak live bytes",
        generic.0.len(),
        generic.1.allocations,
        generic.2
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn result_propagation_has_constant_heap_and_moves_owned_payloads() {
    use std::{fs, process::Command};
    #[cfg(target_pointer_width = "64")]
    assert_eq!(std::mem::size_of::<Value>(), 24);
    let dir = std::env::temp_dir().join(format!("tara-results-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let measure = |source: &str, trap| {
        fs::write(dir.join("step.tara"), source).unwrap();
        assert!(Command::new(env!("CARGO_BIN_EXE_Tara"))
            .current_dir(&dir)
            .args(["build", "step.tara"])
            .status()
            .unwrap()
            .success());
        let m = verify(read(&dir.join("step.tbc")).unwrap()).unwrap();
        HEAP.with(|meter| meter.set(Some((0, 0))));
        let counts = count(&m, trap);
        let (remaining, peak) = HEAP.with(|meter| meter.take().unwrap());
        assert_eq!(remaining, 0);
        (counts, peak)
    };
    for step in ["Ok(n+1)", "Err(\"bad\")"] {
        let run = |rounds| {
            measure(
                &format!(
                    r#"
            func step(n:int):Result<int>{{return {step}}}
            func inc(n:int):Result<int>{{return Ok(step(n)?)}}
            make i=0
            while(i<{rounds}){{match inc(i){{Ok(next)=>{{i=next}} Err(_)=>{{i+=1}}}}}}
        "#
                ),
                false,
            )
        };
        let once = run(1);
        assert_eq!(once, run(100_000));
        println!(
            "{step}: {} allocations, {} peak live bytes",
            once.0.allocations, once.1
        );
    }
    let values = vec!["1"; ELEMENTS].join(",");
    for (result, tail, trap) in [
        ("Ok(a)", "show(get(v,0))", false),
        ("Err(\"bad\")", "show(get(v,0))", false),
        ("Ok(a)", "show(get(v,1024))", true),
    ] {
        let source = format!(
            r#"
            func getData():Result<Array<int>>{{make a=array({values}) return {result}}}
            func pass():Result<void>{{make v=getData()? {tail} return Ok()}}
            match pass(){{Ok()=>{{}} Err(_)=>{{}}}}
        "#
        );
        let (counts, _) = measure(&source, trap);
        assert_eq!(counts.buffers, 1);
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn imported_calls_match_single_file_instructions_and_heap() {
    use std::{fs, process::Command};
    let dir = std::env::temp_dir().join(format!("tara-modules-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let def = "public const one=1 public func step(n:int):int{return n+one}";
    fs::write(
        dir.join("ops.tara"),
        format!("public func unused():int{{return 99}} {def}"),
    )
    .unwrap();
    let measure = |header: &str, rounds: usize| {
        fs::write(
            dir.join("main.tara"),
            format!("{header}\nmake i=0 while(i<{rounds}){{i=step(i)}}"),
        )
        .unwrap();
        assert!(Command::new(env!("CARGO_BIN_EXE_Tara"))
            .current_dir(&dir)
            .args(["build", "main.tara"])
            .status()
            .unwrap()
            .success());
        let m = verify(read(&dir.join("main.tbc")).unwrap()).unwrap();
        HEAP.with(|meter| meter.set(Some((0, 0))));
        let counts = count(&m, false);
        let (remaining, peak) = HEAP.with(|meter| meter.take().unwrap());
        assert_eq!(remaining, 0);
        let mut module = m.into_module();
        assert_eq!(module.functions.len(), 2);
        // Only the debugging label has a file-specific prefix.
        assert!(module.functions[1].name.ends_with("step"));
        module.functions[1].name = "step".into();
        (module, (counts, peak))
    };
    let imported = measure("from ops import step", 100_000);
    assert_eq!(measure(def, 100_000), imported);
    assert_eq!(measure("from ops import step", 1).1, imported.1);
    let (_, (counts, peak)) = imported;
    println!("{} allocations, {peak} peak live bytes", counts.allocations);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn native_string_borrows_and_numeric_returns_reuse_heap_storage() {
    use sha2::{Digest, Sha256};
    use std::{
        env::consts::{ARCH, DLL_SUFFIX, OS},
        fs,
        process::Command,
    };

    let dir = tempfile::tempdir().unwrap();
    let file = format!("words{DLL_SUFFIX}");
    let library = dir.path().join(&file);
    assert!(Command::new("rustc")
        .args([
            "--edition=2021",
            "--crate-type=cdylib",
            "sdk/examples/words.rs",
            "-o"
        ])
        .arg(&library)
        .status()
        .unwrap()
        .success());
    let digest = Sha256::digest(fs::read(library).unwrap());
    let grants = [dir.path().join("words.manifest")];
    fs::write(
        &grants[0],
        format!("name=words\nabi=1\nos={OS}\narch={ARCH}\nlibrary={file}\nsha256={digest:x}\n"),
    )
    .unwrap();
    let measure = |rounds| {
        fs::write(
            dir.path().join("main.tara"),
            format!(
                r#"
            native "words" func byteCount(s: String): int
            make textValue = "{}"
            make count = 0
            make i = 0
            while (i < {rounds}) {{
                count += byteCount(textValue)
                i += 1
            }}
            show(count == {})
        "#,
                "π".repeat(4096),
                8192 * rounds
            ),
        )
        .unwrap();
        assert!(Command::new(env!("CARGO_BIN_EXE_Tara"))
            .current_dir(dir.path())
            .args(["build", "main.tara"])
            .status()
            .unwrap()
            .success());
        let m = verify(read(&dir.path().join("main.tbc")).unwrap()).unwrap();
        let mut out = Vec::with_capacity(32);
        HEAP.with(|meter| meter.set(Some((0, 0))));
        COUNTS.with(|meter| meter.set(Some(Counts::default())));
        // SAFETY: only the bundled words adapter compiled above is approved.
        let result = unsafe { tara::execute_with_trust(&m, Limits::default(), &mut out, &grants) };
        let counts = COUNTS.with(|meter| meter.take().unwrap());
        let (live, peak) = HEAP.with(|meter| meter.take().unwrap());
        result.unwrap();
        assert_eq!(out, b"true\n");
        (counts.allocations, live, peak)
    };
    measure(1); // Warm up allocator and platform loader initialization.
    let short = measure(1);
    let long = measure(100_000);
    println!(
        "native calls (allocations, remaining bytes, peak bytes) 1 = {short:?}, 100000 = {long:?}"
    );
    assert_eq!(short, long);
    assert_eq!(long.1, 0);
}

#[test]
fn collection_algorithms_reuse_one_buffer() {
    use std::{fs, process::Command};
    let dir = tempfile::tempdir().unwrap();
    let measure = |rounds| {
        fs::write(
            dir.path().join("app.tara"),
            format!(
                r#"
            from Collections import Range, Sort, Sum, Contains, Reverse
            make a=Range(1024)
            make i=0
            while(i<{rounds}) {{
                Reverse(a)
                Sort(a)
                if (!Contains(a,1023) or Sum(a)!=523776) {{ show(1/0) }}
                i+=1
            }}
        "#
            ),
        )
        .unwrap();
        assert!(Command::new(env!("CARGO_BIN_EXE_Tara"))
            .current_dir(dir.path())
            .args(["build", "app.tara"])
            .status()
            .unwrap()
            .success());
        let program = verify(read(&dir.path().join("app.tbc")).unwrap()).unwrap();
        HEAP.with(|m| m.set(Some((0, 0))));
        let counts = count(&program, false);
        let (live, peak) = HEAP.with(|m| m.take().unwrap());
        assert_eq!(live, 0);
        assert_eq!(counts.buffers, 1);
        assert_eq!(counts.released, 1);
        (counts, peak)
    };
    let once = measure(1);
    assert_eq!(once, measure(1000));
    println!("1 and 1000 passes: {once:?}");
}

fn package_cost(root: &std::path::Path, install: bool) -> (Vec<u8>, Counts, usize) {
    use std::{fs, process::Command};
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_Tara"))
            .args(args)
            .env("TARA_HOME", root.join("cache"))
            .current_dir(root)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    if install {
        run(&["install", "--offline"]);
    }
    run(&["build", "app.tara"]);
    let bytes = fs::read(root.join("app.tbc")).unwrap();
    let program = verify(decode(&bytes).unwrap()).unwrap();
    HEAP.with(|m| m.set(Some((0, 0))));
    let counts = count(&program, false);
    let (live, peak) = HEAP.with(|m| m.take().unwrap());
    assert_eq!(live, 0);
    (bytes, counts, peak)
}

#[test]
fn installed_package_and_local_module_have_identical_execution_cost() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let compile = |installed: bool| {
        let root = dir
            .path()
            .join(if installed { "installed" } else { "local" });
        fs::create_dir(&root).unwrap();
        fs::write(
            root.join("app.tara"),
            include_str!("../examples/packages/app.tara"),
        )
        .unwrap();
        let library = include_str!("../examples/packages/libs/scores/lib.tara");
        if installed {
            fs::create_dir(root.join("scores")).unwrap();
            fs::write(root.join("scores/lib.tara"), library).unwrap();
            fs::write(
                root.join("tara.toml"),
                "[dependencies]\nscores={path=\"scores\"}\n",
            )
            .unwrap();
        } else {
            fs::write(root.join("scores.tara"), library).unwrap();
        }
        package_cost(&root, installed)
    };
    let baseline = compile(false);
    assert_eq!(baseline, compile(true));
    println!(
        "local and installed: {} TBC bytes, {} allocations, {} peak live heap bytes",
        baseline.0.len(),
        baseline.1.allocations,
        baseline.2
    );
}

// Match the graph shapes and work done by ci/package_bench.py.
#[test]
fn installed_package_graph_memory() {
    use std::fs;
    let mut baseline = None;
    for size in [0, 1, 10, 100, 2] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut manifest = String::from("[dependencies]\n");
        let mut imports = String::new();
        let mut calls = String::new();
        let diamond = size == 2;
        if diamond {
            fs::create_dir_all(root.join("libs/common")).unwrap();
            fs::write(root.join("libs/common/lib.tara"), "public const n=1\n").unwrap();
        }
        for i in 0..size {
            let name = if diamond {
                ["left", "right"][i].to_string()
            } else {
                format!("p{i}")
            };
            let lib = root.join("libs").join(&name);
            fs::create_dir_all(&lib).unwrap();
            manifest.push_str(&format!("{name}={{path=\"libs/{name}\"}}\n"));
            imports.push_str(&format!("import {name}\n"));
            calls.push_str(&format!("show({name}.getn())\n"));
            let source = if diamond {
                fs::write(
                    lib.join("tara.toml"),
                    "[dependencies]\ncommon={path=\"../common\"}\n",
                )
                .unwrap();
                "import common\npublic func getn():int{return common.n}\n".to_string()
            } else {
                format!("public func getn():int{{return {i}}}\n")
            };
            fs::write(lib.join("lib.tara"), source).unwrap();
        }
        if size > 0 {
            fs::write(root.join("tara.toml"), manifest).unwrap();
        } else {
            calls.push_str("show(0)\n");
        }
        fs::write(root.join("app.tara"), imports + &calls).unwrap();
        let (bytes, counts, peak) = package_cost(root, size > 0);
        if size > 0 {
            // Sequential calls should reuse the same TVM storage.
            let cost = (counts.allocations, peak);
            assert_eq!(*baseline.get_or_insert(cost), cost);
        }
        println!(
            "{size} direct: {} TBC bytes, {} allocations, {peak} peak live heap bytes",
            bytes.len(),
            counts.allocations
        );
    }
}

#[test]
fn lazy_pipeline_reuses_frames_and_closure_cells() {
    let measure = |n: i64| {
        let dir = tempfile::tempdir().unwrap();
        let expected = n * (n + 1);
        std::fs::write(
            dir.path().join("app.tara"),
            format!(
                r#"
            import Iter
            make factor=2
            make source=Iter.Range(1, 1000000000)
            make evens=Iter.Filter(source, x => x % 2 == 0)
            make scaled=Iter.Map(evens, x => x * factor)
            make total=Iter.Sum(Iter.Take(scaled,{n}))
            if (total != {expected} * factor) {{show(1 / 0)}}
        "#
            ),
        )
        .unwrap();
        let (_, counts, peak) = package_cost(dir.path(), false);
        (counts.allocations, peak)
    };
    let short = measure(1);
    let long = measure(10000);
    println!("1 and 10000 lazy results (allocations, peak bytes): {short:?}, {long:?}");
    assert_eq!(short, long);
}

#[test]
fn tasks_reuse_small_stacks_and_transfer_one_owned_buffer() {
    let measure = |rounds: usize| {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("app.tara"),
            format!(
                r#"
            import Collections
            func relay(data:Array<int>):Array<int> {{yield() return data}}
            make values=Collections.Range(0,1024)
            make i=0
            while(i<{rounds}) {{
                make pending=spawn relay(values)
                values=await pending
                i+=1
            }}
            if (get(values,1023)!=1023) {{show(1/0)}}
        "#
            ),
        )
        .unwrap();
        let (_, counts, peak) = package_cost(dir.path(), false);
        assert_eq!(counts.buffers, 1);
        (counts.allocations, peak)
    };
    let short = measure(1);
    let long = measure(10000);
    println!("1 and 10000 tasks (allocations, peak bytes): {short:?}, {long:?}");
    assert_eq!(short, long);
}

#[test]
fn summing_a_range_has_constant_live_memory() {
    let dir = tempfile::tempdir().unwrap();
    let measure = |n: i64| {
        std::fs::write(dir.path().join("app.tara"),format!("import Collections\nfunc total(n:int):int {{make values=Collections.Range(0,n) return Collections.Sum(values)}} if(total({n})!={}){{show(1/0)}}",n*(n-1)/2)).unwrap();
        let (_, counts, peak) = package_cost(dir.path(), false);
        (counts.allocations, peak)
    };
    let small = measure(8);
    let large = measure(1_000_000);
    println!("range sums (allocations, peak bytes): {small:?} {large:?}");
    assert_eq!(small, large);
    assert!(large.1 < 4096);
}
