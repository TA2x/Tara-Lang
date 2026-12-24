mod common;

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
use tara::{execute, format, verify, Limits};

const TARA: &str = env!("CARGO_BIN_EXE_Tara");
const TVM: &str = env!("CARGO_BIN_EXE_tvm");

struct Case(PathBuf);
impl Case {
    fn new(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "tara-bc-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("input.tara"), source).unwrap();
        Self(dir)
    }
    fn invoke(&self, exe: &str, args: &[&str]) -> Output {
        Command::new(exe)
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap()
    }
    fn build(&self) -> PathBuf {
        let out = self.invoke(TARA, &["build", "input.tara"]);
        success(&out);
        assert!(out.stdout.is_empty());
        self.0.join("input.tbc")
    }
    fn compare(&self) -> Output {
        let baseline = self.invoke(TARA, &["input.tara"]);
        let memory = self.invoke(TARA, &["run", "input.tara"]);
        let file = self.build();
        let bytes = fs::read(&file).unwrap();
        success(&self.invoke(TARA, &["build", "input.tara", "-o", "repeat.tbc"]));
        assert_eq!(bytes, fs::read(self.0.join("repeat.tbc")).unwrap());
        fs::remove_file(self.0.join("input.tara")).unwrap();
        success(&self.invoke(TARA, &["verify", "input.tbc"]));
        let standalone = self.invoke(TVM, &["input.tbc"]);
        for result in [
            &memory,
            &standalone,
            &self.invoke(TARA, &["run", "input.tbc"]),
        ] {
            assert_eq!(
                baseline.status.code(),
                result.status.code(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert_eq!(baseline.stdout, result.stdout);
            if baseline.status.success() {
                assert!(result.stderr.is_empty());
            }
        }
        standalone
    }
}
impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn success(out: &Output) {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
fn failure(out: &Output, reason: &str) {
    assert_eq!(out.status.code(), Some(1));
    let message = String::from_utf8_lossy(&out.stderr);
    assert!(message.contains(reason), "{message}");
}

#[test]
fn programs_match_without_sources() {
    let programs = common::programs();
    assert!(programs.len() >= 9);
    for path in programs {
        success(&Case::new(&fs::read_to_string(path).unwrap()).compare());
    }
}

#[test]
fn edge_values_and_lazy_control_flow() {
    for source in [
        "make a=1 show(a, a=9, a, (false || true) && !false, (true && false) || true) show()",
        "show(-9223372036854775808, -7/3, -7%3, 1==1.0, nil, false, 0.0==-0.0)",
        "show(1+2.5, 2.0-4, -3.5*2, 7/2.0, 7.5%2, 2<3.0, 2.0>=2, 7.2>8.1, 2<=1.0)",
        "show(false && (1/0==0), true || (1/0==0), \"π🎉\"+\"\\n\")",
        "func same(x){return x} make f=same show(f(1),f(\"a\"),f(nil),f(true))",
        "func f(x){if(x==0){return 2} return f(x-1)+f(x-1)} show(f(6))",
        "make i=0 while(i<8 && (i<2 || i!=5)){show(i) i=i+1}",
        "func int choose(b:bool){if(b){return 1}else{return 0}} show(choose(true),choose(false))",
    ] {
        success(&Case::new(source).compare());
    }
}

#[test]
fn arithmetic_traps_keep_prior_output() {
    for (expr, error) in [
        ("9223372036854775807+1", "integer overflow"),
        ("-9223372036854775808/-1", "integer overflow"),
        ("-9223372036854775808%-1", "integer overflow"),
        ("--9223372036854775808", "integer overflow"),
        ("1/0", "integer division by zero"),
        ("1.0/0.0", "float division by zero"),
        ("1/0.0", "division by zero"),
        ("1%0", "modulo by zero"),
        ("1.0%0", "modulo by zero"),
    ] {
        let case = Case::new(&format!("show(123) show({expr})"));
        failure(&case.invoke(TARA, &["input.tara"]), error);
        let out = case.compare();
        failure(&out, error);
        assert_eq!(out.stdout, b"123\n");
    }
}

#[test]
fn deep_calls_and_budgets() {
    let case =
        Case::new("func int down(n:int){if(n==0){return 7}return down(n-1)} show(down(3000))");
    case.build();
    let out = case.invoke(TVM, &["input.tbc"]);
    success(&out);
    assert_eq!(out.stdout, b"7\n");
    failure(
        &case.invoke(TVM, &["input.tbc", "--frames", "32"]),
        "frame limit",
    );
    let infinite = Case::new("for(;;){}");
    infinite.build();
    failure(
        &infinite.invoke(TVM, &["input.tbc", "--fuel", "50"]),
        "instruction limit",
    );
    for (src, limits, reason) in [
        (
            "show(123)",
            Limits {
                output_bytes: 3,
                ..Limits::default()
            },
            "output limit",
        ),
        (
            "show(\"abc\"+\"def\")",
            Limits {
                string_bytes: 4,
                ..Limits::default()
            },
            "string limit",
        ),
        (
            "show(1)",
            Limits {
                slots: 0,
                ..Limits::default()
            },
            "entry frame",
        ),
    ] {
        let file = Case::new(src);
        let m = verify(format::read(&file.build()).unwrap()).unwrap();
        let mut out = Vec::new();
        assert!(execute(&m, limits, &mut out).unwrap_err().contains(reason));
        assert!(out.is_empty());
    }
}

#[test]
fn malformed_file_rejected_before_output() {
    let case = Case::new("show(123) if(true){show(2)}");
    let path = case.build();
    let mut module = format::read(&path).unwrap();
    module.functions[0].blocks[0].end = format::End::Jump(format::Edge {
        target: 999,
        value: format::NONE,
    });
    fs::write(path, format::encode(&module).unwrap()).unwrap();
    let out = case.invoke(TVM, &["input.tbc"]);
    failure(&out, "bad jump");
    assert!(out.stdout.is_empty());
}

#[test]
fn disassembly_is_verified_and_does_not_execute() {
    let case = Case::new("func int square(n:int){return n*n} show(square(7)) show(1/0)");
    case.build();
    let out = case.invoke(TARA, &["disassemble", "input.tbc"]);
    success(&out);
    let text = String::from_utf8(out.stdout).unwrap();
    for needle in [
        "TBC 1.0",
        "func @1 \"square\"/1",
        "MulI",
        "Call",
        "DivI",
        "Show",
        "Return",
    ] {
        assert!(text.contains(needle), "{text}");
    }
    assert!(!text.lines().any(|s| s == "49"));
    fs::write(case.0.join("input.tbc"), b"BAD!").unwrap();
    failure(
        &case.invoke(TARA, &["disassemble", "input.tbc"]),
        "bad TBC magic",
    );
}

#[test]
fn copies_survive_mutations_and_control_flow_joins() {
    for source in [
        "make a=1 make b=a a=a+1 show(a,b,a,a=5,a)",
        "make x=2 show(x+(x=3), x, (x=4)+(x=5), x)",
        "make x=1 show(x, true && (x=2)==2, x, false || (x=3)==3, x)",
        "make n=0 make i=0 while(i<10){n=n+i i=i+1} show(n,i)",
        "func inc(x){return x+1} make x=10 x=inc(x) show(x,inc(x),inc(x=2))",
        "make s=\"x\" show(s,s=s+s,s) make a=1.0 a=1+a show(a*2)",
        "make a=1 make b=2 make c=3 show(a,b,c,a=b=c,c=b=a+1,a,b,c)",
        "func both(a,b){return a and b} show(both(true and true, false or true))",
    ] {
        success(&Case::new(source).compare());
    }
}

#[test]
fn rebuilding_preserves_last_good_file_and_never_truncates_linked_input() {
    let case = Case::new("show(1)");
    let path = case.build();
    let good = fs::read(&path).unwrap();
    let input = case.0.join("input.tara");
    fs::write(&input, "show(unknown)").unwrap();
    failure(&case.invoke(TARA, &["build", "input.tara"]), "E2001");
    assert_eq!(fs::read(path).unwrap(), good);
    fs::write(&input, "show(2)").unwrap();
    fs::hard_link(&input, case.0.join("linked.tbc")).unwrap();
    success(&case.invoke(TARA, &["build", "input.tara", "-o", "linked.tbc"]));
    assert_eq!(fs::read_to_string(input).unwrap(), "show(2)");
    assert_eq!(case.invoke(TVM, &["linked.tbc"]).stdout, b"2\n");
    case.build();
    assert_eq!(case.invoke(TVM, &["input.tbc"]).stdout, b"2\n");
}

#[test]
fn single_bit_changes_are_rejected_or_safely_executable_with_limits() {
    for source in [
        "func int f(x:int){return x*2} for(make i=0;i<3;i=i+1){if(i==0 || i>1){show(f(i))}}",
        include_str!("../examples/collections.tara"),
    ] {
        check_mutations(&Case::new(source));
    }
}

fn check_mutations(case: &Case) {
    let mut bytes = fs::read(case.build()).unwrap();
    let limits = Limits {
        frames: 10,
        slots: 1024,
        fuel: 500,
        output_bytes: 1024,
        string_bytes: 1024,
        buffer_bytes: 1024,
    };
    let mut rejected = 0;
    let mut accepted = 0;
    for i in 0..bytes.len() {
        for bit in 0..8 {
            bytes[i] ^= 1 << bit;
            match format::decode(&bytes).and_then(verify) {
                Ok(m) => {
                    // A changed literal can still form a valid program. Execution
                    // may trap but must stay within limits and never panic.
                    let mut out = Vec::new();
                    let _ = execute(&m, limits, &mut out);
                    assert!(out.len() <= limits.output_bytes);
                    accepted += 1;
                }
                Err(_) => rejected += 1,
            }
            bytes[i] ^= 1 << bit;
        }
    }
    assert!(rejected > 0 && accepted > 0);
}

#[test]
fn collections_round_trip_without_sources() {
    for (source,expected) in [
        (include_str!("../examples/collections.tara"),"[22, 30]\n[10, 22, 30] -> [10, 22, 30, 40]\nπ takes 2 bytes\nhello π!\n"),
        ("make a=array() show(a=array(3),a)", "nil[3]\n"),
        ("make a=array() push(a,1) make b=a a=array(9) show(a,b)", "[9][1]\n"),
        ("make a=array(1,2) make b=view(a) make c=view(a,1,2) show(b,c) push(a,3) show(a)", "[1, 2][2]\n[1, 2, 3]\n"),
        ("make t=text(\"π!\") make v=view(t,2,3) make c=clone(v) push(t,\"!\") show(t,c)", "π!!!\n"),
        ("func swap(a,b,first){if(first){return b}return a} show(swap(array(1),array(2),true))", "[2]\n"),
        ("func len(x){return x+1} make a=array(len(1)) show(a)", "[2]\n"),
        ("make a=array(0) for(make i=0;i<50;i=i+1){make b=a a=clone(b) set(a,0,i)} show(a)", "[49]\n"),
        ("make a=array(1) if(false){make b=a} a=array(2) show(a)", "[2]\n"),
        ("for(make a=array(3);len(a)<4;push(a,4)){show(a)}", "[3]\n[3, 4]\n[3, 4, 4]\n"),
        ("make a=array(1,2,3) make v=view_mut(a) for(make i=0;i<len(v);i=i+1){set(v,i,get(v,i)*2)} show(a)", "[2, 4, 6]\n"),
    ] {
        let out=Case::new(source).compare();
        success(&out);
        assert_eq!(out.stdout,expected.as_bytes(),"{source}");
    }
}

#[test]
fn rejects_invalid_ownership_before_output_in_every_mode() {
    for (source, reason) in [
        ("make a=array() make b=a show(a)", "use after move"),
        (
            "make a=array() if(false){make b=a} show(a)",
            "use after move",
        ),
        (
            "make a=array() while(false){make b=move(a)}",
            "use after move",
        ),
        ("func f(a,b){} make a=array() f(a,a)", "use after move"),
        (
            "make a=array() make b=view(a) push(a,9) show(b)",
            "invalidated",
        ),
        (
            "make a=array() make b=view(a) a=array(2) show(b)",
            "invalidated",
        ),
        (
            "make a=array() make b=view(a) make c=move(a) show(b)",
            "invalidated",
        ),
        (
            "make a=array() make b=view(a) if(true){push(a,1)} show(b)",
            "invalidated",
        ),
        (
            "make a=array() make b=view(a) while(false){show(b) push(a,1)}",
            "invalidated",
        ),
        (
            "make a=array() make b=view_mut(a) show(a) show(b)",
            "invalidated",
        ),
        (
            "make a=array() make b=view_mut(a) make c=view_mut(a) show(b,c)",
            "invalidated",
        ),
        (
            "make a=array() make b=view(a) make c=view_mut(a) show(b,c)",
            "invalidated",
        ),
        ("make a=array() show(a,push(a,9))", "invalidated"),
        (
            "func bad(){make a=array(1) return view(a)}",
            "cannot escape",
        ),
        ("func f(x){} make a=array() f(view(a))", "cannot pass"),
        ("make a=array() make b=view(a) make c=b", "cannot copy"),
        ("make a=array() make b=view(a) b=view(a)", "cannot reassign"),
        ("make a=array() make b=view(a) set(b,0,1)", "E4100"),
        ("make a=text(\"x\") make b=view_mut(a)", "E4100"),
        ("make a=array(1,true)", "E4100"),
        ("make a=array() push(a,\"x\")", "E4100"),
        ("make a=array() show(a==a)", "E4001"),
    ] {
        let case = Case::new(&format!("show(123) {source}"));
        for mode in ["check", "ir", "build", "run", ""] {
            let args = if mode.is_empty() {
                vec!["input.tara"]
            } else {
                vec![mode, "input.tara"]
            };
            let out = case.invoke(TARA, &args);
            failure(&out, reason);
            assert!(out.stdout.is_empty(), "{source}");
        }
        assert!(!case.0.join("input.tbc").exists());
    }
}

#[test]
fn collection_bounds_trap_at_runtime() {
    for (source, reason) in [
        ("make t=text(\"π\") show(view(t,0,1))", "UTF-8 boundary"),
        ("make a=array(1) show(view(a,1,0))", "slice out of bounds"),
        ("make a=array(1) show(view(a,0,2))", "slice out of bounds"),
        ("make a=array(1) show(get(a,-1))", "index out of bounds"),
        (
            "make a=array(1,2) make s=view_mut(a,0,1) set(s,1,4)",
            "index out of bounds",
        ),
        (
            "make a=array(1) make s=view(a,1,1) show(get(s,0))",
            "index out of bounds",
        ),
    ] {
        let case = Case::new(&format!("show(123) {source}"));
        success(&case.invoke(TARA, &["check", "input.tara"]));
        let out = case.compare();
        failure(&out, reason);
        assert_eq!(out.stdout, b"123\n");
    }
}

#[test]
fn ownership_errors_highlight_the_source_use() {
    let case = Case::new("make a=array(1)\nmake first=view(a)\npush(a,2)\nshow(first)");
    let out = case.invoke(TARA, &["check", "input.tara"]);
    failure(&out, "input.tara:4:1: E4102 [OwnershipError");
    failure(&out, "show(first)\n^^^^");
    let case = Case::new("make a=array(1)\nmake b=a\nshow(a)");
    failure(
        &case.invoke(TARA, &["build", "input.tara"]),
        "input.tara:3:6: E4102",
    );
}

// Module blocks supply dependencies for the next executable example.
// Its next block gives exact stdout or a labeled compile-time/runtime error.
#[test]
fn language_guide_examples() {
    let mut count = 0;
    for page in fs::read_dir("docs").unwrap() {
        let path = page.unwrap().path();
        if !path.extension().is_some_and(|ext| ext == "md") {
            continue;
        }
        let guide = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        let mut dependencies = Vec::new();
        for example in guide.split("```tara\n").skip(1) {
            let (source, rest) = example
                .split_once("\n```")
                .expect("unterminated Tara example");
            if let Some(module) = source.strip_prefix("# Module ") {
                let (name, body) = module.split_once('\n').expect("missing module body");
                assert!(std::path::Path::new(name)
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_))));
                assert!(name.ends_with(".tara"));
                dependencies.push((name, body));
                continue;
            }
            let rest = rest.trim_start();
            let case = Case::new(source);
            for (name, body) in dependencies.drain(..) {
                case.module(name, body);
            }
            count += 1;
            eprintln!("{} example {count}\n{source}", path.display());
            let check = case.invoke(TARA, &["check", "input.tara"]);
            if rest.starts_with("**Expected error**") {
                let reason = rest.split('`').nth(1).unwrap();
                failure(&check, reason);
                failure(&case.invoke(TARA, &["input.tara"]), reason);
                continue;
            }
            success(&check);
            let out = if source.starts_with("# Interpreter only") {
                case.invoke(TARA, &["input.tara"])
            } else {
                case.compare()
            };
            if rest.starts_with("**Runtime error**") {
                failure(&out, rest.split('`').nth(1).unwrap());
            } else {
                success(&out);
                let expected = rest
                    .strip_prefix("```text\n")
                    .expect("missing example output")
                    .split_once("```")
                    .unwrap()
                    .0;
                assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
            }
        }
        assert!(
            dependencies.is_empty(),
            "missing entry example in {}",
            path.display()
        );
    }
    assert!(count >= 50, "missing guide examples");
}

#[test]
fn fixed_width_values_survive_calls_loops_specialization_and_round_trips() {
    let cases = [
        (
            "func inc(x){return x+1} show(inc(int8(3)),inc(5),inc(uint128(8)))",
            "469\n",
        ),
        (
            "func f(x:int32):int32 {if(x==0){return 1} return x*f(x-1)} show(f(5))",
            "120\n",
        ),
        (
            "make x:int8=-128 make y:int16=-32768 make z:int32=-2147483648 show(x,\",\",y,\",\",z)",
            "-128,-32768,-2147483648\n",
        ),
        (
            "make x:uint64=18446744073709551615 show(x-1)",
            "18446744073709551614\n",
        ),
        (
            "make x:uint128=340282366920938463463374607431768211455 show(x)",
            "340282366920938463463374607431768211455\n",
        ),
        (
            "make x:int128=-170141183460469231731687303715884105728 show(x)",
            "-170141183460469231731687303715884105728\n",
        ),
        (
            "make x:float32=16777216.0 x+=1.0 show(x,\",\",float64(x)+1.0)",
            "16777216,16777217\n",
        ),
        (
            "make x:float32=-0.0 show(x==0.0,x<0.0,x>=0.0)",
            "truefalsetrue\n",
        ),
        (
            "make x:byte=1 for(make i:uint8=0;i<3;i+=1){x*=2} show(x,1<x,x>1)",
            "8truetrue\n",
        ),
        (
            "const n:uint16=9 make a=array(int(n)) show(int32(get(a,0)))",
            "9\n",
        ),
        ("make x:int32=7 x*=2 x/=3 x%=3 show(x)", "1\n"),
        ("make s:String=\"a\" s+=\"b\" show(s)", "ab\n"),
    ];
    for (source, expected) in cases {
        let out = Case::new(source).compare();
        success(&out);
        assert_eq!(out.stdout, expected.as_bytes(), "{source}");
    }
}

#[test]
fn fixed_width_traps_are_checked_in_all_modes() {
    for (source, error) in [
        ("make x:uint8=0 x-=1", "integer overflow"),
        ("make x:int8=127 x+=1", "integer overflow"),
        ("make x:int8=-128 show(-x)", "integer overflow"),
        ("make x:int16=-32768 show(x/-1)", "integer overflow"),
        ("make x:uint32=100000 show(x*x)", "integer overflow"),
        ("make x:uint64=1 x/=0", "division by zero"),
        ("make x:float32=1.0 x/=0.0", "division by zero"),
        (
            "make x:float32=1000000000000000000000.0 x*=x",
            "float32 overflow",
        ),
        ("make x:int64=300 show(byte(x))", "integer overflow"),
        (
            "make x:float64=2.5 show(int32(x))",
            "expected a finite integer",
        ),
    ] {
        let case = Case::new(source);
        failure(&case.invoke(TARA, &["input.tara"]), error);
        failure(&case.compare(), error);
    }
}

#[test]
fn tbc_12_rejects_downgrades_and_mismatched_numeric_instructions() {
    let case = Case::new("make a:int8=2 make b:uint8=3 show(a+a,b)");
    let mut bytes = fs::read(case.build()).unwrap();
    assert_eq!(&bytes[4..8], &[1, 0, 2, 0]);
    let mut module = format::decode(&bytes).unwrap();
    bytes[6] = 1;
    assert!(format::decode(&bytes).is_err());
    let f = &mut module.functions[0];
    let bad_slot = f.slots.iter().position(|k| *k == format::Kind::U8).unwrap();
    let op = f.blocks[0]
        .ops
        .iter_mut()
        .find(|op| op.code == format::Code::AddN)
        .unwrap();
    op.c = bad_slot as u16;
    assert!(verify(module).is_err());
}

#[test]
fn unicode_scalars_and_owned_text_annotations() {
    let source = r#"public func echo(ch: char): char {return ch}
        const pi:char='π'
        show(echo('🎉'), pi, 'a'=='a', 'a'=="a", '\'', '\\')"#;
    let out = Case::new(source).compare();
    success(&out);
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "🎉πtruefalse'\\\n");
    let owned = Case::new(
        r#"func append(t:Text):Text {push(t,"!") return t}
        make word:Text=text("hello") show(append(word))"#,
    )
    .compare();
    success(&owned);
    assert_eq!(owned.stdout, b"hello!\n");
    for bad in ["show('')", "show('ab')", "show('\\q')", "make c:char=\"x\""] {
        let out = Case::new(bad).invoke(TARA, &["check", "input.tara"]);
        assert_eq!(out.status.code(), Some(1));
    }
}

#[test]
fn every_array_element_round_trips_through_mutation_and_subranges() {
    for (ty, first, second, output) in [
        ("int8", "-128", "127", "127"),
        ("int16", "-32768", "32767", "32767"),
        ("int32", "0", "-2147483648", "-2147483648"),
        ("int64", "0", "-9223372036854775808", "-9223372036854775808"),
        (
            "int128",
            "0",
            "-170141183460469231731687303715884105728",
            "-170141183460469231731687303715884105728",
        ),
        ("byte", "0", "255", "255"),
        ("uint16", "0", "65535", "65535"),
        ("uint32", "0", "4294967295", "4294967295"),
        (
            "uint64",
            "0",
            "18446744073709551615",
            "18446744073709551615",
        ),
        (
            "uint128",
            "0",
            "340282366920938463463374607431768211455",
            "340282366920938463463374607431768211455",
        ),
        ("float32", "0.5", "16777217.0", "16777216"),
        ("float64", "0.5", "16777217.0", "16777217"),
        ("char", "'π'", "'🎉'", "🎉"),
        ("bool", "false", "true", "true"),
    ] {
        let case = Case::new(&format!(
            "
            public func fresh(): Array<{ty}> {{ return array() }}
            func fill(a: Array<{ty}>): Array<{ty}> {{
                push(a,{first})
                push(a,{first})
                make tail = view_mut(a,1,2)
                set(tail,0,{second})
                return a
            }}
            make a = fill(fresh())
            make tail = view(a,1,2)
            make b = clone(tail)
            set(a,1,{first})
            make x:{ty} = get(b,0)
            show(b, x, get(a,0)==get(a,1),len(b))
        "
        ));
        let out = case.compare();
        success(&out);
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            format!("[{output}]{output}true1\n"),
            "{ty}"
        );
    }
}

#[test]
fn typed_constructors_infer_from_context_or_first_element_per_specialization() {
    let case = Case::new(
        "
        func empty(a:Array<byte>):Array<uint8> { a=array() push(a,42) return a }
        func duplicate(a){make x=get(a,0) push(a,x) return a}
        make cells:Array<uint16>=array(1,65535)
        show(empty(array(1)),duplicate(cells))
        show(duplicate(array(int8(-8),2)),duplicate(array('π')),duplicate(array(true)))
        make samples = array(float32(1.0),0.5)
        show(samples)
    ",
    );
    let out = case.compare();
    success(&out);
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "[42][1, 65535, 1]\n[-8, 2, -8][π, π][true, true]\n[1, 0.5]\n"
    );
}

#[test]
fn array_width_errors_and_loan_conflicts_prevent_execution() {
    for (src, reason) in [
        ("make a:Array<byte>=array(256)", "E4006"),
        ("make a:Array<int8>=array() push(a,-129)", "E4006"),
        (
            "make a:Array<byte>=array(1) make b=view_mut(a) set(b,0,-1)",
            "E4006",
        ),
        ("make a:Array<uint8>=array(int8(1))", "E4100"),
        ("make a=array(1,uint8(2))", "E4100"),
        ("make a=array(true) push(a,1)", "E4100"),
        ("make a=array('x') set(a,0,\"x\")", "E4100"),
        ("make a=array(true) set(a,uint8(0),true)", "E4100"),
        ("make a:Array<String>=array()", "E1001"),
        ("make a:Array<Array<int>>=array()", "E1001"),
        ("make a:Array<int8>=array() make b:Array<byte>=a", "E4001"),
        ("func f(a:Array<byte>){} f(array(256))", "E4006"),
        (
            "make a:Array<byte>=array() make b=move(a) show(a)",
            "use after move",
        ),
        (
            "make a=array(true) make s=view(a) push(a,false) show(s)",
            "invalidated",
        ),
        (
            "make a=array('a') make s=view_mut(a) show(a) set(s,0,'x')",
            "invalidated",
        ),
        ("make a=array(1.5) make s=view(a) set(s,0,2.5)", "E4100"),
    ] {
        let case = Case::new(&format!("show(42) {src}"));
        for mode in ["check", "build", "run"] {
            let out = case.invoke(TARA, &[mode, "input.tara"]);
            failure(&out, reason);
            assert!(out.stdout.is_empty(), "{src}");
        }
    }
}

#[test]
fn packed_bounds_check_indices_before_multiplying_by_width() {
    for source in [
        "make a:Array<uint128>=array(1) set(a,1152921504606846976,0)",
        "make a:Array<int128>=array(1) show(get(a,1152921504606846976))",
        "make a=array(true) make v=view_mut(a,1,1) set(v,0,false)",
        "make a=array('x') make v=view(a,0,0) show(get(v,0))",
    ] {
        failure(&Case::new(source).compare(), "index out of bounds");
    }
}

#[test]
fn one_million_bytes_fit_in_one_million_payload_bytes() {
    let case = Case::new(
        "
        make data: Array<uint8> = array()
        for (make i=0; i<1000000; i+=1) { push(data, 42) }
        make moved = move(data)
        make tail = view(moved, 999999, 1000000)
        show(len(moved), tail)
    ",
    );
    let m = verify(format::read(&case.build()).unwrap()).unwrap();
    let limits = Limits {
        buffer_bytes: 1_000_000,
        ..Limits::default()
    };
    let mut out = vec![];
    execute(&m, limits, &mut out).unwrap();
    assert_eq!(out, b"1000000[42]\n");
}

#[test]
fn struct_copy_and_move_survive_serialization() {
    let case = Case::new(
        "
        struct Point { x: int32 y: int32 }
        func shifted(p: Point): Point { p.x += 1 return p }
        make a = Point(1,2)
        make b = shifted(a)
        b.y += 10
        show(a.x, a.y, b.x, b.y)
        struct Batch { count: int32 samples: Array<byte> }
        make first = Batch(2, array(0,255))
        make second = first
        second.count += 1
        show(second.count)
        make samples = second.samples
        show(samples)",
    );
    let file = case.build();
    let mut bytes = fs::read(file).unwrap();
    assert_eq!(bytes[6], 4);
    bytes[6] = 3;
    assert!(format::decode(&bytes).is_err());
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"12212\n3\n[0, 255]\n");
}

#[test]
fn rejects_invalid_structs_before_execution() {
    for (src, err) in [
        ("struct A {x:int x:int}", "duplicate"),
        ("struct P{x:int} make p=P()", "E4200"),
        ("struct P{x:int8} make p=P(128)", "E4006"),
        ("struct P{x:int} make p=P(1) show(p.y)", "E4201"),
        ("struct P{x:int} const p=P(1) p.x=2", "constant"),
        ("struct P{x:int} make p=P(1) p.x=false", "E4001"),
        ("struct P{x:int} struct Q{x:int} make p:P=Q(1)", "E4001"),
        (
            "struct A{t:Text} make a=A(text(\"a\")) make b=a show(a.t)",
            "use after move",
        ),
        (
            "struct A{t:Text x:int} make a=A(text(\"a\"),2) make b=a.t show(a.x)",
            "use after move",
        ),
    ] {
        let case = Case::new(&format!("show(123) {src}"));
        for cmd in ["check", "build", "run"] {
            let out = case.invoke(TARA, &[cmd, "input.tara"]);
            failure(&out, err);
            assert!(out.stdout.is_empty());
        }
    }
}

#[test]
fn verifier_checks_struct_layouts_and_field_indices() {
    use format::{Code, Kind};
    let path = Case::new("struct S{x:int} make s=S(1) show(s.x)");
    let data = fs::read(path.build()).unwrap();
    for ty in [Kind::Record(0), Kind::Slice, Kind::Array, Kind::Bool] {
        let mut m = format::decode(&data).unwrap();
        m.shapes[0][0] = ty;
        assert!(verify(m).is_err());
    }
    let mut m = format::decode(&data).unwrap();
    m.functions[0].blocks[0]
        .ops
        .iter_mut()
        .find(|op| op.code == Code::Field)
        .unwrap()
        .c = 1;
    assert!(verify(m).is_err());
}

#[test]
fn methods_mutate_only_the_receiver_and_handle_shadowing_and_recursion() {
    let case = Case::new(
        "
        make health=900
        struct Player {
            health: int32
            public func damage(amount: int32): void { health -= amount }
            func restore(health:int32):int32 { self.health += health return self.health }
            func drain(n:int32):void {
                if (n==0) {return}
                self.damage(1)
                self.drain(n-1)
            }
            func merge(other:Player) {health+=other.health}
        }
        make a=Player(100)
        make b=a
        b.damage(25)
        show(a.health, \" \", b.health, \" \", health)
        show(b.restore(5))
        b.drain(3)
        b.merge(b)
        show(b.health)",
    );
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"100 75 900\n80\n154\n");
}

#[test]
fn methods_restore_owned_receivers_and_check_arguments() {
    let case = Case::new(
        "struct Box { value:int data:Text func count(){value+=1} }
        make b=Box(0,text(\"ok\")) b.count() b.count() show(b.value) show(b.data)",
    );
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"2\nok\n");
    for (src, err) in [
        (
            "struct A{x:int func f(){}} make a=A(1) a.g()",
            "unknown method",
        ),
        (
            "struct A{x:int func f(y:int){}} make a=A(1) a.f(false)",
            "E4001",
        ),
        (
            "struct A{x:int func f(){x+=1}} const a=A(1) a.f()",
            "constant",
        ),
        (
            "struct A{x:Text func f():Text{return x}} make a=A(text(\"x\")) a.f()",
            "leave self initialized",
        ),
    ] {
        failure(&Case::new(src).invoke(TARA, &["check", "input.tara"]), err);
    }
}

#[test]
fn enum_variants_are_nominal_and_work_in_structs_and_functions() {
    let case = Case::new(
        "
        enum Status { Idle, Busy }
        struct Job {
            state: Status
            func start() { state=Status.Busy }
        }
        func idle(s:Status):bool { return s==Status.Idle }
        make j=Job(Status.Idle)
        show(j.state, idle(j.state))
        j.start()
        show(j.state, idle(j.state))
    ",
    );
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"Idletrue\nBusyfalse\n");
    for (src, msg) in [
        ("enum A{}", "at least one variant"),
        ("enum A{X X}", "duplicate"),
        ("enum A{X} show(A.Y)", "unknown variant"),
        ("enum A{X} enum B{X} make x:A=B.X", "E4001"),
        ("enum A{X} enum B{X} show(A.X==B.X)", "E4001"),
        ("enum A{X} show(A.X==\"X\")", "E4001"),
    ] {
        failure(&Case::new(src).invoke(TARA, &["check", "input.tara"]), msg);
    }
}

#[test]
fn method_calls_do_not_change_arguments_already_evaluated() {
    let case = Case::new(
        "struct P{x:int func add():int {x+=1 return x}}
        func first(a:P,b:int):int {return a.x}
        make p=P(3)
        show(first(p,p.add()), p.x)",
    );
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"34\n");
}

#[test]
fn match_checks_return_paths_and_evaluates_the_subject_once() {
    let case = Case::new(
        r#"
        enum State { Ready, Waiting, Done }
        func status(s:State, flag:bool):String {
            match s {
                State.Ready => {return "ready"}
                State.Waiting => {return "wait"}
                State.Done => {
                    match (flag) {
                        true => {return "ok"},
                        false => {return "failed"},
                    }
                }
            }
        }
        make i=0
        match (i+=1) {0=>{show(0)} 1=>{show(i)} _=>{show(2)}}
        show(status(State.Done,false),status(State.Waiting,true))
        make x:int8=-128
        match x {-128=>{show(x)} _=>{show(0)}}
        match 'π' {'π'=>{show("pi")} _=>{}}
        match "a" {"b"=>{} _=>{show(i)}}
    "#,
    );
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"1\nfailedwait\n-128\npi\n1\n");
}

#[test]
fn rejects_non_exhaustive_mistyped_or_unreachable_match_arms() {
    for (src, msg) in [
        ("enum S{A,B} match S.A { S.A=>{} }", "S.B"),
        ("match true {true=>{}}", "non-exhaustive"),
        ("match 1 {1=>{}}", "non-exhaustive"),
        ("match 1 {0=>{} -0=>{} _=>{}}", "duplicate"),
        ("match true {false=>{} true=>{} _=>{}}", "unreachable"),
        ("match false {_=>{} false=>{}}", "unreachable"),
        ("match true {1=>{} _=>{}}", "E4001"),
        ("make n:uint8=0 match n {256=>{} _=>{}}", "E4006"),
        ("enum A{X} enum B{X} match A.X {B.X=>{}}", "E4001"),
        ("make x=1 match x {x=>{} _=>{}}", "E4204"),
        (
            "make a=array(1) match true {true=>{make b=a} false=>{}} show(a)",
            "move",
        ),
    ] {
        failure(&Case::new(src).invoke(TARA, &["check", "input.tara"]), msg);
    }
}

#[test]
fn collection_fields_are_accessed_in_place_and_checked_by_the_verifier() {
    let case = Case::new(
        r#"
struct Log {
    bytes:Array<byte>
    name:Text
    id:int
    func append(x:byte) {
        push(bytes,x)
        push(self.name,"!")
    }
    func first():byte {return get(bytes,0)}
}
make log=Log(array(1),text("Hi"),1)
log.append(255)
show(log.first(),len(log.bytes),len(log.name))
make saved=clone(log.bytes)
set(log.bytes,0,7)
show(saved,clone(log.bytes),log.name)
    "#,
    );
    let bytes = fs::read(case.build()).unwrap();
    for field in [0, 2, 3, 4, u16::MAX] {
        let mut m = format::decode(&bytes).unwrap();
        m.functions[0].blocks[0]
            .ops
            .iter_mut()
            .find(|op| op.code == format::Code::Set)
            .unwrap()
            .c = field;
        assert!(verify(m).is_err());
    }
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"123\n[1, 255][7, 255]Hi!\n");
    for op in ["view(a.items)", "view_mut(a.items)", "push(a.items,256)"] {
        let src = format!("struct A{{items:Array<byte>}} make a=A(array()) {op}");
        assert!(!Case::new(&src)
            .invoke(TARA, &["check", "input.tara"])
            .status
            .success());
    }
}

#[test]
fn objects_share_identity_across_calls_and_check_constructor_paths() {
    let case = Case::new(
        "
        class Counter {
            public n:int32
            init(start:int32) {
                if(start<0){n=0} else {self.n=start}
            }
            private func step() {n+=1}
            public func increment():Counter { self.step() return self }
        }
        func bump(c:Counter):Counter {return c.increment()}
        make a=Counter(-2)
        make b=bump(a)
        show(a.n,b.n,a==b,a==Counter(1))
        b.n+=1
        show(a.n)
        b=Counter(5)
        show(a.n,b.n)
    ",
    );
    let mut bytes = fs::read(case.build()).unwrap();
    assert_eq!(format::decode(&bytes).unwrap().minor(), 5);
    bytes[6] = 4;
    assert!(format::decode(&bytes).is_err());
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"11truefalse\n2\n25\n");
}

#[test]
fn class_buffer_operations_preserve_aliases_and_reject_move_out() {
    let case = Case::new(
        r#"
        class Packet {
            private data:Array<byte>
            public label:Text
            init(){data=array(1) label=text("ok")}
            public func add(x:byte){push(data,x)}
            public func snapshot():Array<byte>{return clone(data)}
        }
        make a=Packet() make b=a
        make saved=b.snapshot()
        a.add(255)
        push(b.label,"!")
        show(saved,b.snapshot(),clone(a.label))"#,
    );
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"[1][1, 255]ok!\n");
    let invalid = Case::new(r#"class A{public t:Text init(){t=text("a")}} make a=A() make b=a.t"#);
    failure(
        &invalid.invoke(TARA, &["check", "input.tara"]),
        "cannot move a buffer",
    );
}

#[test]
fn classes_reject_private_access_and_incomplete_construction() {
    for (src, err) in [
        ("class A{x:int init(){}}", "E4302"),
        ("class A{x:int init(b:bool){if(b){x=1}}}", "E4302"),
        ("class A{x:int init(){x+=1}}", "E4302"),
        ("class A{x:int init(){show(x) x=0}}", "E4302"),
        ("class A{x:int init(){x x=0}}", "E4302"),
        ("class A{x:int init(){x=0}} make a=A() show(a.x)", "E4301"),
        ("class A{x:int init(){x=0}} make a=A() a.x=1", "E4301"),
        (
            "class A{init(){} private func f(){}} make a=A() a.f()",
            "E4301",
        ),
        ("class A{init(){return}}", "E4300"),
        ("class A{init(){make p=self}}", "E4300"),
        ("class A{init(){} public func f(){self=A()}}", "E4300"),
        ("class A{init(n:int8){}} make a=A(128)", "E4006"),
        (
            "class A{init(){}} class B{init(){}} show(A()==B())",
            "E4001",
        ),
    ] {
        let case = Case::new(&format!("show(999) {src}"));
        for cmd in ["check", "run", "build"] {
            let out = case.invoke(TARA, &[cmd, "input.tara"]);
            failure(&out, err);
            assert!(out.stdout.is_empty());
        }
    }
}

#[test]
fn class_receivers_are_evaluated_before_arguments() {
    let case = Case::new(
        "class Box {public n:int init(n:int){self.n=n}
        public func add(b:Box){n+=b.n}}
        make a=Box(10) make old=a a.add(a=Box(2)) show(old.n, a.n)",
    );
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"122\n");
}

#[test]
fn weak_lifetimes_include_returns_short_lived_arguments_and_loop_cleanup() {
    let case = Case::new(
        "
        class A{init(){}}
        func observe(a:A):Weak<A>{ return weak(a) }
        func temporary(flag:bool):Weak<A>{
            make x=A()
            if(flag){return weak(x)}
            return observe(x)
        }
        make a=A()
        make w:Weak<A>=weak(a)
        if(true){
            make b=upgrade(w)
            a=A()
            show(alive(w))
        }
        show(alive(w),alive(temporary(true)),alive(temporary(false)),alive(observe(A())))
        make i=0
        while(i<4){
            make local=A()
            w=weak(local)
            i+=1
        }
        show(alive(w))
    ",
    );
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"true\nfalsefalsefalsefalse\nfalse\n");
}

#[test]
fn expired_weak_upgrade_traps_and_wrong_types_are_rejected() {
    let case = Case::new("class A{init(){}} make w=weak(A()) make x=upgrade(w)");
    let bytes = fs::read(case.build()).unwrap();
    for code in [
        format::Code::Downgrade,
        format::Code::Alive,
        format::Code::Construct,
    ] {
        let mut m = format::decode(&bytes).unwrap();
        let ops = &mut m.functions[0].blocks[0].ops;
        ops.iter_mut()
            .find(|op| op.code == format::Code::Upgrade)
            .unwrap()
            .code = code;
        assert!(verify(m).is_err());
    }
    let mut m = format::decode(&bytes).unwrap();
    let slots = &mut m.functions[0].slots;
    *slots
        .iter_mut()
        .find(|k| matches!(k, format::Kind::Weak(_)))
        .unwrap() = format::Kind::Weak(666);
    assert!(verify(m).is_err());
    failure(&case.compare(), "expired weak reference");
    for bad in [
        "weak(1)",
        "alive(A())",
        "upgrade(A())",
        "weak()",
        "make x:Weak<A>=weak(B())",
    ] {
        let src = format!("class A{{init(){{}}}} class B{{init(){{}}}} {bad}");
        let result = Case::new(&src).invoke(TARA, &["check", "input.tara"]);
        failure(
            &result,
            if bad.starts_with("make") {
                "E4001"
            } else {
                "E4100"
            },
        );
    }
}

#[test]
fn inheritance_keeps_one_identity_and_reuses_the_base_initializer() {
    let case = Case::new(
        r#"
class Player {
    private health:int32
    init(h:int32){self.health=h}
    public func damage(n:int32){health-=n}
    public func remaining():int32{return health}
}
class Hero: Player {
    public level:int32
    init(h:int32,l:int32){super(h) level=l}
}
class Knight: Hero {}
func hit(p:Player){p.damage(20)}
func player():Player {return Knight(50,2)}
make h=Knight(100,3)
hit(h)
show(h.remaining(),h.level)
make p:Player=h
p.damage(5)
show(h.remaining())
p=player()
show(p.remaining())
    "#,
    );
    let data = fs::read(case.build()).unwrap();
    let mut m = format::decode(&data).unwrap();
    assert_eq!(m.minor(), 6);
    m.hierarchy[2].supers = vec![1];
    assert!(verify(m).is_err());
    let mut m = format::decode(&data).unwrap();
    m.shapes[1][0] = format::Kind::Bool;
    assert!(verify(m).is_err());
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"803\n75\n50\n");
}

#[test]
fn inherited_initializers_preserve_lexical_scope_across_three_levels() {
    let case = Case::new(
        "
        func start():int {return 33}
        class Root {
            public total:int
            init(n:int) {
                make items=array(1,2)
                total=start()+len(items)+n
            }
        }
        func len(n:int):int {return n}
        class Middle:Root {init(start:int){super(start)}}
        class Leaf:Middle {init(start:int){super(start+1)}}
        make leaf=Leaf(6)
        show(leaf.total)
        ",
    );
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"42\n");
}

#[test]
fn inherited_privacy_and_type_boundaries() {
    let base = "class Base{private n:int init(n:int){self.n=n} public func get():int{return n}} ";
    for (bad, msg) in [
        ("class A:Base{init(){}}", "E4400"),
        ("class A:Base{init(){super(false)}}", "E4001"),
        ("class A:Base{init(){super(1) n=5}}", "E4301"),
        ("class A:Base{public func leak():int{return n}}", "E4301"),
        ("class A:Base{} make a=A(1) show(a.n)", "E4301"),
        ("class A:Base{public func get():int{return 2}}", "E4401"),
        ("class A:Base{} make a:A=Base(1)", "E4001"),
        ("class A:A{}", "previously declared"),
    ] {
        failure(
            &Case::new(&format!("{base}{bad}")).invoke(TARA, &["check", "input.tara"]),
            msg,
        );
    }
}

#[test]
fn abstract_calls_and_inherited_virtual_methods_dispatch_on_concrete_type() {
    let case = Case::new(
        r#"
abstract class Shape {
    public abstract func area(): int32
    public func twice():int32 {return self.area()*2}
    virtual func name():String {return "shape"}
}
class Square: Shape {
    private size:int32
    init(size:int32){ self.size=size }
    override func area():int32{return size*size}
    override func name():String{return "square"}
}
class Unit: Shape {
    override func area():int32{return 1}
}
func describe(s:Shape){show(s.name()," ",s.area()," ",s.twice())}
make s:Shape=Square(4)
describe(s)
s=Unit()
describe(s)
    make another=Square(3)
    s=another
    make w=weak(s)
    make original=upgrade(w)
    show(s==another,original.area())
    "#,
    );
    let bytes = fs::read(case.build()).unwrap();
    let decode = || format::decode(&bytes).unwrap();
    let mut m = decode();
    assert_eq!(m.dispatch.len(), 2);
    m.dispatch[0].targets.pop();
    assert!(verify(m).is_err());
    let mut m = decode();
    m.dispatch[0].targets[0].1 = m.dispatch[0].targets[1].1;
    assert!(verify(m).is_err());
    let mut m = decode();
    m.dispatch[0].result = format::Kind::Str;
    assert!(verify(m).is_err());
    let mut m = decode();
    m.dispatch[1].params.clear();
    assert!(verify(m).is_err());
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"square 16 32\nshape 1 2\ntrue9\n");
}

#[test]
fn monomorphic_virtual_calls_need_no_dispatch_table() {
    let case =
        Case::new("class A{virtual func n():int{return 3}} class B:A{} make a:A=B() show(a.n())");
    let m = format::decode(&fs::read(case.build()).unwrap()).unwrap();
    assert!(m.dispatch.is_empty());
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"3\n");
}

#[test]
fn invalid_overrides_are_rejected_before_execution() {
    for (source,err) in [
        ("abstract class A{} make a=A()","E4402"),
        ("abstract class A{abstract func f():int} class B:A{}","E4402"),
        ("class A{abstract func f():int}","E4401"),
        ("class A{override func f():int{return 1}}","E4401"),
        ("class A{private virtual func f():int{return 1}}","E4401"),
        ("class A{virtual func f():int{return 1}} class B:A{public func f():int{return 2}}","E4401"),
        ("abstract class A{abstract func f(n:int):int} class B:A{override func f(n:int32):int{return 1}}","E4401"),
        ("abstract class A{abstract func f():int} class B:A{override func f():bool{return false}}","E4401"),
    ]{
        failure(&Case::new(source).invoke(TARA,&["check","input.tara"]),err);
    }
}

#[test]
fn traits_combine_defaults_and_dynamic_arguments_with_single_inheritance() {
    let case = Case::new(
        "
        trait Measure {func get():int func doubled():int{return self.get()*2}}
        trait Reset {func reset():void}
        class A:Measure,Reset {
            private n:int
            init(n:int){self.n=n}
            public func get():int{return n}
            public func reset():void {n=0}
        }
        class B:A{}
        class C:Measure {
            public func get():int{return 8}
            public func doubled():int{return 21}
        }
        func clear(r:Reset){r.reset()}
        func observe(m:Measure):Weak<Measure>{return weak(m)}
        make b=B(4)
        make m:Measure=b
        make w=observe(m)
        show(m.doubled(),b==m)
        clear(b)
        m=C()
        make back=upgrade(w)
        show(m.doubled(),back.get(),back==b)
    ",
    );
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"8true\n210true\n");
}

#[test]
fn traits_reject_missing_or_ambiguous_implementations() {
    for (src, msg) in [
        ("trait A{func f():int} class B:A{}", "E4402"),
        (
            "trait A{func f():int} class B:A{func f():int{return 1}}",
            "E4403",
        ),
        (
            "trait A{func f():int} class B:A{public func f():bool{return false}}",
            "E4403",
        ),
        (
            "trait A{func f():int{return 1}} trait B{func f():int{return 2}} class C:A,B{}",
            "E4403",
        ),
        ("trait A{} make a=A()", "E4402"),
        ("class A{} class B{} class C:A,B{}", "one base"),
        ("trait A{} class B:A,A{}", "duplicate"),
    ] {
        failure(&Case::new(src).invoke(TARA, &["check", "input.tara"]), msg);
    }
}

#[test]
fn explicit_parameters_preserve_width_and_recursive_results() {
    let case = Case::new(
        r#"
        func choose<T>(left:T,right:T,first:bool):T {
            if(first){return left}
            return right
        }
        func bump<T>(x:T):T {make one:T=1 return x+one}
        func second<T,U>(a:T,b:U):U {return b}
        func repeat<T>(x:T,n:int):T {
            if(n==0){return x}
            return repeat(x,n-1)
        }
        make x:byte=20
        make y:int16=300
        make pick=choose
        show(pick(1,x,false)," ",choose(y,2,false))
        show(second("x",bump(x))," ",bump(y)," ",repeat("hi",5))
    "#,
    );
    let result = case.compare();
    success(&result);
    assert_eq!(result.stdout, b"20 2\n21 301 hi\n");
}

#[test]
fn generic_arrays_transfer_ownership_and_methods_infer_element_types() {
    let case = Case::new(
        "
        func append<T>(a:Array<T>, b:T):Array<T>{push(a,b) return a}
        func pair<T>(x:T):Array<T>{make a:Array<T>=array() push(a,x) return append(a,x)}
        struct Handler {func id<T>(v:T):T{return v}}
        class Base {public func keep<T>(v:T):T{return v}}
        class Derived:Base{}
        make x:byte=20
        make h=Handler()
        make d=Derived()
        make a=pair(h.id(x))
        make b:Array<byte>=d.keep(a)
        show(b)
    ",
    );
    let result = case.compare();
    success(&result);
    assert_eq!(result.stdout, b"[20, 20]\n");
}

#[test]
fn generic_signatures_diagnose_bad_bindings_and_ownership() {
    for (source, code) in [
        ("func f<T,T>(a:T){}", "E4500"),
        ("func f<T,U>(a:T){}", "E4500"),
        ("func f<T>(a:T,b:T){} f(true,1)", "E4501"),
        ("func f<T>(a:Array<T>){} f(true)", "E4501"),
        ("func f<T>(a:T):T{return true} f(1)", "E4001"),
        ("func f<T>(a:T,b:T){} make x:byte=1 f(256,x)", "E4006"),
        (
            "func f<T>(a:T):T{return a} make a=array(1) f(a) show(a)",
            "E4102",
        ),
        (
            "func f<T>(a:T){} make a=array(1) make v=view(a) f(v)",
            "E4101",
        ),
        ("class A {virtual func f<T>(a:T):T{return a}}", "E4500"),
        ("func f<T>(a:T){} make x:T=1", "E1001"),
    ] {
        failure(
            &Case::new(source).invoke(TARA, &["check", "input.tara"]),
            code,
        );
    }
}

#[test]
fn numeric_and_nominal_bounds_keep_the_concrete_type() {
    let case = Case::new(
        "
        trait Value { func get():int }
        trait Scale { func factor():int }
        class Base:Value { public func get():int{return 7} }
        class Item:Base,Scale {
            public func factor():int{return 3}
            public func extra():int{return 1}
        }
        func add<T:Number>(a:T,b:T):T {return a+b}
        func product<T:Value+Scale>(x:T):int {return x.get()*x.factor()}
        func keep<T:Base+Scale>(x:T):T {return x}
        func last<T:Integer>(xs:Array<T>):T {return get(xs,len(xs)-1)}
        make i=keep(Item())
        make xs:Array<uint16>=array(123,256)
        make v:float32=1.25
        show(product(i),i.extra())
        show(add(v,2.5))
        show(last(xs))
    ",
    );
    let result = case.compare();
    success(&result);
    assert_eq!(result.stdout, b"211\n3.75\n256\n");
}

#[test]
fn constraints_reject_invalid_inputs_even_if_unused_in_body() {
    for (s, err) in [
        ("func f<T:Number>(x:T){} f(true)", "E4502"),
        ("func f<T:Integer>(x:T){} f(1.5)", "E4502"),
        ("func f<T:Integer>(x:T){} f(float32(1.5))", "E4502"),
        ("func f<T:Missing>(x:T){}", "E4500"),
        ("trait A{} func f<T:A+A>(x:T){}", "E4500"),
        ("trait A{} func f<T:A+Integer>(x:T){}", "E4500"),
        ("class A{} class B{} func f<T:A+B>(x:T){}", "E4500"),
        (
            "trait A{} trait B{} class C:A{} func f<T:A+B>(x:T){} f(C())",
            "T requires B, got C",
        ),
        (
            "trait A{} class C{} func f<T:A>(x:T){} func g(x){f(x)} g(C())",
            "E4502",
        ),
    ] {
        failure(&Case::new(s).invoke(TARA, &["check", "input.tara"]), err);
    }
}

#[test]
fn explicit_arguments_support_nested_calls_and_comparisons() {
    let case = Case::new(
        r#"
        func pick<T>(a:T,b:T):T{return b}
        func chosen<T>(a:T):T{return pick<T>(a,a)}
        func last<T,U>(x:T,y:U):U {return y}
        make x=chosen<int32>(11)
        make y=chosen<int32>(12)
        show(x<y," ",x < int32(13)," ",last<int,String>(1,"hi"))
        show(chosen<uint128>(340282366920938463463374607431768211455))
    "#,
    );
    let output = case.compare();
    success(&output);
    assert_eq!(
        output.stdout,
        b"true true hi\n340282366920938463463374607431768211455\n"
    );
}

#[test]
fn explicit_arguments_select_shared_trait_and_packed_array_types() {
    let case = Case::new(
        "
        trait N {func get():int}
        class A:N {public func get():int{return 3}}
        class B:N {public func get():int{return 4}}
        class Helper {public func pick<T:N>(a:T,b:T):T{return b}}
        func id<T>(x:T):T{return x}
        make h=Helper()
        make item=h.pick<N>(A(),B())
        show(item.get())
        make list=id<Array<byte>>(array(255))
        show(list)
    ",
    );
    let output = case.compare();
    success(&output);
    assert_eq!(output.stdout, b"4\n[255]\n");
}

#[test]
fn type_arguments_check_arity_constraints_and_literal_ranges() {
    for (s, err) in [
        ("func f<T>(x:T){} f<byte>(256)", "E4006"),
        ("func f<T>(x:T){} f<int>(true)", "E4001"),
        ("func f<T>(x:T){} f<void>(nil)", "E4501"),
        ("func f<T:Number>(x:T){} f<String>(1)", "E4502"),
        ("func f<T,U>(x:T,y:U){} f<int>(1,2)", "E4501"),
        ("func f(x){} f<int>(1)", "E4501"),
        ("class A{} make a=A<int>()", "E4501"),
        ("make a=array<byte>(1)", "E4501"),
    ] {
        failure(&Case::new(s).invoke(TARA, &["check", "input.tara"]), err);
    }
}

#[test]
fn enum_payloads_match_once_and_keep_scope_and_ownership() {
    let case = Case::new(
        r#"
        enum Event { Idle, Value(int32), Name(String) }
        func next():Event {show("once") return Event.Value(42)}
        match next() {
            Event.Idle=>{}
            Event.Name(s)=>{show(s)}
            Event.Value(n)=>{show(n)}
        }
        make e=Event.Name("Tara")
        match e { Event.Name(s)=>{show(s)} _=>{} }
        match e { Event.Name(_)=>{show("again")} _=>{} }
        enum Packet { Bytes(Array<byte>), End }
        make b=Packet.Bytes(array(1,2))
        match b {Packet.Bytes(a)=>{push(a,3) show(a)} Packet.End=>{}}
    "#,
    );
    let result = case.compare();
    success(&result);
    assert_eq!(result.stdout, b"once\n42\nTara\nagain\n[1, 2, 3]\n");
}

#[test]
fn payload_patterns_enforce_shape_identity_and_moves() {
    let prefix = "enum E {A(int),B} enum F {A(int)} make e=E.A(7) ";
    for (s, err) in [
        ("make v=E.A", "E4600"),
        ("make v=E.B(1)", "E4600"),
        ("make v=E.A(false)", "E4001"),
        ("match e {E.A(2)=>{} _=>{}}", "E4204"),
        ("match e {E.A(x)=>{} E.A(y)=>{} _=>{}}", "E4204"),
        ("match e {E.A(x)=>{}}", "E4204"),
        ("match e {F.A(x)=>{} _=>{}}", "E4204"),
        ("match e {E.A(x)=>{} _=>{}} show(x)", "E2001"),
        (
            "enum P{Data(Text)} make p=P.Data(text(\"abc\")) make q=p match p{_=>{}}",
            "E4102",
        ),
    ] {
        failure(
            &Case::new(&format!("{prefix}{s}")).invoke(TARA, &["check", "input.tara"]),
            err,
        );
    }
}

#[test]
fn tbc17_validates_layouts_and_traps_wrong_case_before_extraction() {
    use format::{Code, Kind};
    let c = Case::new(
        "enum E{A(int),B(int)} make e=E.A(1) match e{E.A(n)=>{show(n)} E.B(x)=>{show(x)}}",
    );
    let data = fs::read(c.build()).unwrap();
    let module = || format::decode(&data).unwrap();
    assert_eq!(module().minor(), 7);
    let mut m = module();
    m.sums[0][0] = Kind::Sum(0);
    assert!(verify(m).is_err());
    let mut m = module();
    m.sums[0][1] = Kind::Text;
    assert!(verify(m).is_err());
    let mut m = module();
    m.sums[0][1] = Kind::Slice;
    assert!(verify(m).is_err());
    let mut m = module();
    let change = |m: &mut format::Module, tag| {
        m.functions[0]
            .blocks
            .iter_mut()
            .flat_map(|b| &mut b.ops)
            .find(|op| op.code == Code::Unpack)
            .unwrap()
            .c = tag;
    };
    change(&mut m, 3);
    assert!(verify(m).is_err());
    let mut m = module();
    change(&mut m, 1);
    let err = execute(&verify(m).unwrap(), Limits::default(), &mut std::io::sink()).unwrap_err();
    assert!(err.contains("tag mismatch"));
    check_mutations(&c);
}

#[test]
fn option_result_infer_payloads_and_specialize_generic_signatures() {
    let case = Case::new(
        r#"
        func first<T>(items:Array<T>):Option<T> {
            if(len(items)==0){return None}
            return Some(get(items,0))
        }
        func fallback<T>(item:Option<T>,other:T):T {
            match item {Some(value)=>{return value} None=>{return other}}
        }
        func recover<T,E>(r:Result<T,E>,other:T):T {
            match r{Ok(v)=>{return v} Err(_)=>{return other}}
        }
        make bytes:Array<byte>=array(255)
        make empty:Array<int32>=array()
        show(fallback(first(bytes),0)," ",fallback(first(empty),33))
        show(fallback(Some("Tara"),"empty"))
        make problem:Result<int32,byte>=Err(9)
        make full:Result<uint128>=Ok(340282366920938463463374607431768211455)
        show(recover(problem,7)," ",recover(full,0))
        make r:Result<void>=Ok()
        match r{Ok()=>{show("done")} Err(message)=>{show(message)}}
    "#,
    );
    let output = case.compare();
    success(&output);
    assert_eq!(
        output.stdout,
        b"255 33\nTara\n7 340282366920938463463374607431768211455\ndone\n"
    );
}

#[test]
fn optional_objects_keep_identity_and_results_move_owners() {
    let case = Case::new(
        r#"
        class Meter { public n:int init(){n=1} }
        func bytes():Result<Array<byte>> {return Ok(array(0,255))}
        make m=Meter()
        make saved=Some(m)
        match saved {Some(other)=>{other.n+=1 show(other==m)} None=>{}}
        show(m.n)
        match bytes(){Ok(b)=>{show(b)} Err(_)=>{}}
        make textResult:Result<Text>=Ok(text("tara"))
        match textResult{Ok(t)=>{push(t,"!") show(t)} Err(_)=>{}}
    "#,
    );
    let output = case.compare();
    success(&output);
    assert_eq!(output.stdout, b"true\n2\n[0, 255]\ntara!\n");
}

#[test]
fn required_annotations_and_payload_contracts_are_checked() {
    for (source, err) in [
        ("make x=None", "E4601"),
        ("make x=Err(1)", "E4601"),
        ("make x:Option<byte>=Some(256)", "E4006"),
        ("make x:Option<int>=Some(true)", "E4001"),
        ("make x:Result<int>=Err(1)", "E4001"),
        ("make x:Result<int>=Ok()", "E4600"),
        ("make x:Result<void>=Ok(1)", "E4600"),
        (
            "make x:Result<void>=Ok() match x{Ok(a)=>{} Err(_)=>{}}",
            "E4600",
        ),
        ("make x=Some(1) match x{Ok(a)=>{} _=>{}}", "E4204"),
        ("make x=Some(1) match x{Some(a)=>{}}", "E4204"),
        ("make a=array(1) make b=Some(view(a))", "E4600"),
        ("make x=Some(Some(1))", "E4600"),
        ("make x:Option<Option<int>>=None", "E1001"),
        ("make x:Option<int>=None show(x)", "E4201"),
    ] {
        failure(
            &Case::new(source).invoke(TARA, &["check", "input.tara"]),
            err,
        );
    }
}

#[test]
fn propagation_runs_once_changes_success_type_and_skips_remaining_work() {
    let case = Case::new(
        r#"
        enum Reason { Negative, Zero }
        func check(n:int):Result<int,Reason>{
            show("check ",n)
            if(n<0){return Err(Reason.Negative)}
            if(n==0){return Err(Reason.Zero)}
            return Ok(n)
        }
        func permit(n:int):Result<void,Reason>{
            make v=check(n)?
            show("pass ",v)
            return Ok()
        }
        func ready(n:int):Result<String,Reason>{
            permit(n)?
            return Ok("ready")
        }
        func report(n:int) {
            match ready(n) { Ok(msg)=>{show(msg)} Err(e)=>{show(e)} }
        }
        func forward<E>(r:Result<void,E>):Result<void,E>{ r? return Ok() }
        match forward(permit(0)){ Ok()=>{} Err(reason)=>{show(reason)} }
        report(4)
        report(0)
        report(-2)
        func twice<T:Number>(n:Option<T>):Option<T>{
            make v=n?
            return Some(v+v)
        }
        match twice(Some(3)){Some(x)=>{show(x)} None=>{}}
        match twice<int>(None){Some(x)=>{show(x)} None=>{show("empty")}}
    "#,
    );
    let out = case.compare();
    success(&out);
    assert_eq!(
        out.stdout,
        b"check 0\nZero\ncheck 4\npass 4\nready\ncheck 0\nZero\ncheck -2\nNegative\n6\nempty\n"
    );
}

#[test]
fn propagation_preserves_owners_and_short_circuit_order() {
    let case = Case::new(
        r#"
        func data(ok:bool):Result<Array<byte>>{
            if(ok){return Ok(array(41,42))}
            return Err("missing")
        }
        func total(ok:bool):Result<byte>{
            make a=data(ok)?
            return Ok(get(a,0)+get(a,1))
        }
        func check(flag:bool):Result<bool> {
            return Ok(flag and total(false)? > 0)
        }
        match total(true){ Ok(b)=>{show(b)} Err(msg)=>{show(msg)} }
        match total(false){ Ok(b)=>{show(b)} Err(msg)=>{show(msg)} }
        match check(false){ Ok(b)=>{show(b)} Err(msg)=>{show(msg)} }
        match check(true){ Ok(b)=>{show(b)} Err(msg)=>{show(msg)} }
    "#,
    );
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"83\nmissing\nfalse\nmissing\n");
}

#[test]
fn propagation_rejects_incompatible_boundaries() {
    for s in [
        "make x=Some(1)?",
        "func f():int{return Some(1)?}",
        "func f():Result<int>{return Ok(1?)}",
        "func f():Option<int>{return Some(Ok(1)?)}",
        "func f(v:Result<int,byte>):Result<int>{return Ok(v?)}",
        "enum E{A(int),B} func f():Option<int>{return Some(E.A(2)?)}",
    ] {
        failure(
            &Case::new(s).invoke(TARA, &["check", "input.tara"]),
            "E4602",
        );
    }
}

#[test]
fn match_releases_temporary_references_on_every_arm() {
    let out = Case::new(
        r#"
        class Player { public health:int init(){health=10} }
        make p=Player()
        make w=weak(p)
        match Ok(p) { Ok(v)=>{show(v.health)} Err(e)=>{show(e)} }
        p=Player()
        show(alive(w))
        make saved=Some(p)
        match saved { Some(_)=>{} None=>{} }
        match saved { Some(v)=>{show(v.health)} None=>{} }
    "#,
    )
    .compare();
    success(&out);
    assert_eq!(out.stdout, b"10\nfalse\n10\n");
}

impl Case {
    fn module(&self, path: &str, body: &str) {
        let file = self.0.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, body).unwrap();
    }
}

#[test]
fn modules_share_one_definition_across_diamond_imports_and_aliases() {
    let case = Case::new(
        r#"
        # Reuse the same declaration through three different paths.
        import util.ops
        from util.ops import offset, plus as add
        import left as a
        import right as b
        func helper(n:int32):int32 { return n }
        show(a.answer(), " ", b.answer(), " ", helper(add(offset)))
        show(util.ops.twice<int32>(-4))
    "#,
    );
    case.module(
        "util/ops.tara",
        r#"
        public const offset:int32 = -2
        func helper(n:int32):int32{return n+offset}
        public func plus(n:int32):int32{return helper(n)}
        public func twice<T:Number>(n:T):T{return n+n}
    "#,
    );
    case.module("left.tara","import util.ops as ops\nfunc helper():int32{return ops.plus(44)} public func answer():int32{return helper()}");
    case.module("right.tara","from util.ops import plus\nfunc helper():int32{return plus(12)} public func answer():int32{return helper()}");
    for mode in ["check", "ir"] {
        success(&case.invoke(TARA, &[mode, "input.tara"]));
    }
    let artifact = fs::read(case.build()).unwrap();
    let module = format::decode(&artifact).unwrap();
    assert_eq!(
        module
            .functions
            .iter()
            .filter(|f| f.name.ends_with("::plus"))
            .count(),
        1
    );
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"42 10 -4\n-8\n");
    for path in ["util/ops.tara", "left.tara", "right.tara"] {
        fs::remove_file(case.0.join(path)).unwrap();
    }
    assert_eq!(case.invoke(TVM, &["input.tbc"]).stdout, out.stdout);
}

#[test]
fn modules_preserve_type_identity_generics_ownership_and_visibility() {
    let case = Case::new(
        r#"
        import data.model as model
        from data.model import Player as Hero, State, Point
        import other
        class Guest: model.Player {}
        func health<T:model.Scored>(p:T):int32{return p.score()}
        make p:model.Player=Hero(40)
        make w:Weak<Hero>=weak(p)
        make q:Point=model.Point(2)
        match p.state() { State.Alive(n)=>{show(n+q.x)} model.State.Out=>{} }
        show(health<model.Player>(p),alive(w))
        make guest=Guest(50)
        show(health(guest))
        make o=other.Point(7)
        show(o.x)
        match model.data(){Ok(a)=>{show(a)} Err(e)=>{show(e)}}
    "#,
    );
    case.module(
        "data/model.tara",
        r#"
        public trait Scored {func score():int32}
        public enum State { Alive(int32), Out }
        public struct Point { x:int32 }
        public class Player:Scored {
            private n:int32
            init(value:int32){n=value}
            public func score():int32{return n}
            public func state():State{return State.Alive(n)}
        }
        public func data():Result<Array<byte>>{return Ok(array(1,2,3))}
    "#,
    );
    case.module("other.tara", "public struct Point { x:int }");
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"42\n40true\n50\n7\n[1, 2, 3]\n");
}

#[test]
fn modules_reject_cycles_private_access_and_import_conflicts() {
    for (main, lib, reason) in [
        ("import missing", "", "E4701"),
        ("import a", "import input", "E4702"),
        ("import a", "import b", "E4702"),
        (
            "import a show(a.hidden())",
            "func hidden(){return 4}",
            "E4703",
        ),
        ("from a import hidden", "class hidden{}", "E4703"),
        (
            "import a show(hidden())",
            "public func hidden(){return 4}",
            "E2001",
        ),
        ("import a import a", "", "E4704"),
        ("import a make a=1", "", "E4704"),
        ("from a import x as z, x as z", "public const x=1", "E4704"),
        ("from a import x func x(){}", "public const x=1", "E4704"),
        ("import a", "show(2)", "E4705"),
        ("import a", "public const x=1/0", "E4705"),
        ("show(1) import a", "", "E4700"),
        ("import a from a import x x=2", "public const x=1", "E4001"),
        (
            "import a make v=a.Box() show(v.n)",
            "public class Box{private n:int init(){n=1}}",
            "E4301",
        ),
        (
            "import a make v=a.Box(1) struct Box{x:int} make b:Box=v",
            "public struct Box{x:int}",
            "E4001",
        ),
    ] {
        let case = Case::new(main);
        case.module("a.tara", lib);
        case.module("b.tara", "import a");
        for mode in ["check", "run", "build"] {
            let out = case.invoke(TARA, &[mode, "input.tara"]);
            assert!(out.stdout.is_empty(), "{main}");
            failure(&out, reason);
        }
    }
}

#[test]
fn modules_report_the_original_file_line_and_column() {
    let case = Case::new("import lib\nlib.work()");
    for (body, reason) in [
        (
            "# Café\npublic func work(){\n    show(missing)\n}",
            "lib.tara:3:10: E2001",
        ),
        (
            "public func work(){\n make x:int=false\n}",
            "lib.tara:2:13: E4001",
        ),
        (
            "public func work(){\n make x=array(1) make y=x\n show(x)\n}",
            "lib.tara:3:7: E4102",
        ),
        ("public func work(){\n show(\n}", "lib.tara:3:1: E1001"),
    ] {
        case.module("lib.tara", body);
        failure(&case.invoke(TARA, &["check", "input.tara"]), reason);
    }
    case.module("lib.tara", "public func work(){}");
    case.module("input.tara", "import lib\n# Hello\nshow(missing)");
    failure(
        &case.invoke(TARA, &["check", "input.tara"]),
        "input.tara:3:6: E2001",
    );
}

#[cfg(unix)]
#[test]
fn modules_confine_symlinks_to_the_project_root() {
    use std::os::unix::fs::symlink;
    let case = Case::new("import sibling");
    let other = Case::new("public const x=3");
    symlink(other.0.join("input.tara"), case.0.join("sibling.tara")).unwrap();
    failure(&case.invoke(TARA, &["check", "input.tara"]), "E4701");
}

#[test]
fn modules_prune_unused_code_but_keep_recursive_and_virtual_targets() {
    let case = Case::new(
        r#"
        import players as p
        func report(x:p.Named){show(x.name())}
        report(p.A())
        report(p.B())
        show(p.count(5))
    "#,
    );
    case.module(
        "players.tara",
        r#"
        public func unused():String{return "large unused literal"}
        public trait Named {func name():String}
        public class A:Named { public func name():String{return "a"} }
        public class B:Named { public func name():String{return "b"} }
        public func count(n:int):int{if(n==0){return 0} return count(n-1)+1}
    "#,
    );
    let bytes = fs::read(case.build()).unwrap();
    let m = format::decode(&bytes).unwrap();
    assert_eq!(m.dispatch.len(), 1);
    assert!(!m.functions.iter().any(|f| f.name.ends_with("unused")));
    assert!(!bytes.windows(6).any(|s| s == b"unused"));
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"a\nb\n5\n");
}

#[test]
fn modules_example_builds_from_an_unrelated_directory() {
    let case = Case::new("");
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/modules/scoreboard.tara"
    );
    let expected = include_bytes!("expected/scoreboard.stdout");
    for args in [&[source][..], &["run", source]] {
        let out = case.invoke(TARA, args);
        success(&out);
        assert_eq!(out.stdout, expected);
    }
    success(&case.invoke(TARA, &["build", source, "-o", "board.tbc"]));
    let out = case.invoke(TVM, &["board.tbc"]);
    success(&out);
    assert_eq!(out.stdout, expected);
}

#[test]
fn readable_results_produce_identical_bytecode() {
    let readable = Case::new(
        r#"
        func divide(a:int,b:int):int throws {
            if(b==0){throw "zero"}
            return a/b
        }
        func double(n:int):int throws {
            make x=try divide(12,n)
            return x*2
        }
        func report(n:int){
            try double(n) as value {show(value)} catch message {show(message)}
        }
        report(3)
        report(0)
    "#,
    );
    let explicit = Case::new(
        r#"
        func divide(a:int,b:int):Result<int> {
            if(b==0){return Err("zero")}
            return Ok(a/b)
        }
        func double(n:int):Result<int> {
            make x=divide(12,n)?
            return Ok(x*2)
        }
        func report(n:int){
            match double(n){Ok(value)=>{show(value)} Err(message)=>{show(message)}}
        }
        report(3)
        report(0)
    "#,
    );
    assert_eq!(
        fs::read(readable.build()).unwrap(),
        fs::read(explicit.build()).unwrap()
    );
    let out = readable.compare();
    success(&out);
    assert_eq!(out.stdout, b"8\nzero\n");
}

#[test]
fn readable_results_handle_typed_errors_void_and_nested_functions() {
    let case = Case::new(
        r#"
        enum Problem { Empty, Negative }
        func validate(n:int):void throws Problem {
            if(n<0){throw Problem.Negative}
            if(n==0){throw Problem.Empty}
            if(n==1){return}
            show("valid")
        }
        func checked(n:int):int throws Problem {
            func twice(v:int):int{return v*2}
            try validate(n)
            return twice(n)
        }
        func old(n:int):Result<int,Problem>{return Ok(checked(n)?)}
        func test(n:int){
            try old(n) as doubled {show(doubled)} catch reason {show(reason)}
        }
        test(-1)
        test(0)
        test(1)
        test(2)
        try validate(0) catch {show("failed")}
        try validate(1) catch e {show(e)}
        make pending:Result<int,Problem>=checked(1)
        try pending as value {show(value)} catch problem {show(problem)}
    "#,
    );
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"Negative\nEmpty\n2\nvalid\n4\nfailed\n2\n");
}

#[test]
fn readable_results_compose_across_modules_methods_and_generic_calls() {
    let case = Case::new(
        r#"
        import values as api
        from values import Problem
        class Reader:api.Source {
            public func read(n:int):byte throws Problem {
                if(n<0){throw Problem.Missing}
                return 255
            }
        }
        func fetch(r:api.Source,n:int):byte throws Problem {
            return try api.unwrap(r.read(n))
        }
        make reader=Reader()
        try fetch(reader,1) as value {show(value)} catch reason {show(reason)}
        try fetch(reader,-1) catch message {show(message)}
    "#,
    );
    case.module(
        "values.tara",
        r#"
        public enum Problem { Missing }
        public trait Source {func read(n:int):byte throws Problem}
        public func unwrap<T,E>(item:Result<T,E>):T throws E {return try item}
    "#,
    );
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"255\nMissing\n");
}

#[test]
fn readable_results_preserve_single_evaluation_moves_and_short_circuiting() {
    let case = Case::new(
        r#"
        func data(valid:bool):Array<byte> throws {
            show("called")
            if(!valid){throw "invalid"}
            return array(10,20)
        }
        func positive(valid:bool):bool throws {
            make bytes=try data(valid)
            return get(bytes,0)>0
        }
        func check(flag:bool):bool throws {
            return flag and try positive(false)
        }
        try check(false) as v {show(v)} catch e {show(e)}
        try check(true) as v {show(v)} catch e {show(e)}
        try data(true) as bytes {push(bytes,30) show(bytes)} catch error {show(error)}
        try data(true) catch {show("unused")}
    "#,
    );
    let out = case.compare();
    success(&out);
    assert_eq!(
        out.stdout,
        b"false\ncalled\ninvalid\ncalled\n[10, 20, 30]\ncalled\n"
    );
}

#[test]
fn readable_results_diagnose_mistakes_at_the_boundary() {
    for (src, reason) in [
        ("throw \"error\"", "E4603"),
        ("func f():int{throw \"error\"}", "E4603"),
        ("func f():int throws{throw}", "throw needs an error value"),
        ("func f():int throws{return}", "return a success value"),
        ("func f():void throws{return 1}", "bare return"),
        ("func f():int throws{throw 1}", "error value: expected String, got int"),
        ("func f():int throws{}", "expected Result<int>"),
        ("func f():Result<int> throws{return 1}", "plain success type"),
        ("func f():int throws{return Ok(1)}","success value: expected int, got Result<int>"),
        ("func f():int throws{return 1} make n=try f()", "handle the error with catch"),
        ("func f():int throws{return 1} try f() as v {show(v)}", "expected catch"),
        ("func f():int throws{return 1} try f() as v {} catch e {show(v)}", "E2001"),
        ("func f():int throws{return 1} try f() as v {} catch e {} show(e)", "E2001"),
        ("func f():int throws{return 1} show(f())", "handle the Result"),
        ("func f():void throws{} try f() as x{} catch e{}", "no value to bind"),
        ("func f():int throws{return try Some(1)}", "try needs a Result"),
        ("func f():int throws byte{throw 1} func g():int throws{return try f()}", "same error type"),
        ("func f():int throws{func g():int{throw \"no\"} return g()}", "E4603"),
        ("func f():Array<int> throws{return array(1)} make a=f() try a as xs{} catch e{} try a catch{}", "E4102"),
    ] {
        failure(&Case::new(src).invoke(TARA,&["check","input.tara"]),reason);
    }
}

#[test]
fn readable_results_keep_existing_identifier_uses() {
    let case=Case::new("func try(x:int):int{return x+1} func throw(x:int):int{return try(x)} make catch=throw(2) make throws=3 show(catch+throws)");
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"6\n");
}

#[test]
fn native_declarations_use_module_aliases_and_require_runtime_trust() {
    let case = Case::new(
        r#"
        from math import square as squared, ping
        show("before")
        try squared(9) as answer { show(answer) } catch problem { show(problem) }
        ping()
    "#,
    );
    fs::write(
        case.0.join("math.tara"),
        r#"
        public native "unused" func unused(): int
        public native "numbers" func square(n: int32): int32 throws
        public native "numbers" func ping(): void
    "#,
    )
    .unwrap();
    success(&case.invoke(TARA, &["check", "input.tara"]));
    let ir = case.invoke(TARA, &["ir", "input.tara"]);
    success(&ir);
    assert!(String::from_utf8_lossy(&ir.stdout).contains("native numbers.square"));
    let path = case.build();
    let module = verify(format::read(&path).unwrap()).unwrap();
    assert_eq!(module.module().minor(), 8);
    let dump = case.invoke(TARA, &["disassemble", "input.tbc"]);
    success(&dump);
    let text = String::from_utf8_lossy(&dump.stdout);
    assert_eq!(text.matches("Native ").count(), 2);
    assert!(!text.contains("unused"));
    for out in [
        case.invoke(TARA, &["input.tara"]),
        case.invoke(TARA, &["run", "input.tara"]),
        case.invoke(TARA, &["run", "input.tbc"]),
        case.invoke(TVM, &["input.tbc"]),
    ] {
        failure(&out, "native package 'numbers' requires explicit trust");
        assert!(out.stdout.is_empty());
    }
    for mode in ["check", "build", "ir"] {
        failure(
            &case.invoke(TARA, &[mode, "input.tara", "--trust", "app.manifest"]),
            "Usage",
        );
    }
}

#[test]
fn native_is_contextual_and_unused_wrappers_are_removed() {
    for code in [
        "func native(x:int): int { return x } show(native(7))",
        "native \"unused\" func ping(): void show(7)",
        "make native=7 show(native)",
    ] {
        let case = Case::new(code);
        assert!(
            verify(format::read(&case.build()).unwrap())
                .unwrap()
                .module()
                .minor()
                < 8
        );
        let result = case.compare();
        success(&result);
        assert_eq!(result.stdout, b"7\n");
    }
}

#[test]
fn native_declarations_check_even_unused_signatures() {
    for declaration in [
        "native \"../pkg\" func f(): int",
        "native \"a.dll\" func f(): int",
        "native \"pkg\" func f(a): int",
        "native \"pkg\" func f(a: int)",
        "native \"pkg\" func f(a: int128): int",
        "native \"pkg\" func f(a: Array<int>): void",
        "native \"pkg\" func f(): Text",
        "native \"pkg\" func f(): void throws int",
        "native \"pkg\" func f(): int { return 1 }",
        "native \"pkg\" func f<T>(x:T): T",
        "native \"pkg\" func f(a:int,b:int,c:int,d:int,e:int,f:int,g:int,h:int,i:int,j:int,k:int,l:int,m:int,n:int,o:int,p:int,q:int):void",
    ] {
        failure(&Case::new(declaration).invoke(TARA,&["check","input.tara"]),"E4800");
    }
}

#[test]
fn standard_math_and_strings_are_portable_and_link_only_used_services() {
    let case = Case::new(
        r#"
        import Math
        from std.Math import Sqrt as root, Pow, Clamp
        import Strings as s
        show(Clamp(25, 0, 10), " ", Math.Min(8, 5), " ", Math.Max(2, 3))
        try root(144) as x { show(x) } catch e { show(e) }
        try Pow(2, 8) as x { show(x) } catch e { show(e) }
        try root(-1) as x { show(x) } catch e { show(e) }
        show(s.Upper(s.Trim(" Straße ")), " ", s.ByteCount("π"), " ", s.Length("π"))
        show(s.StartsWith("abc","a"), s.EndsWith("abc","c"), s.Contains("abc","b"))
        try s.ParseInt(" 42 ") as n {show(s.FromInt(n+1))} catch e {show(e)}
        try s.ParseInt("99999999999999999999") as n {show(n)} catch e {show(e)}
    "#,
    );
    let bytes = fs::read(case.build()).unwrap();
    assert_eq!(bytes[6], 9);
    let mut old = bytes.clone();
    old[6] = 8;
    assert!(format::decode(&old).is_err());
    let dump = case.invoke(TARA, &["disassemble", "input.tbc"]);
    success(&dump);
    let text = String::from_utf8_lossy(&dump.stdout);
    assert!(
        text.contains("Service") && !text.contains("Strings.Lower") && !text.contains("Native")
    );
    for (b, c) in [(65535, 0), (1, 1), (13, 0)] {
        let mut module = format::decode(&bytes).unwrap();
        let op = module
            .functions
            .iter_mut()
            .flat_map(|f| &mut f.blocks)
            .flat_map(|block| &mut block.ops)
            .find(|op| op.code == format::Code::Service && op.b == 1)
            .unwrap();
        op.b = b;
        op.c = c;
        assert!(verify(module).is_err());
    }
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout,b"10 5 3\n12\n256\nSquare root requires a nonnegative number\nSTRASSE 2 1\ntruetruetrue\n43\nExpected a signed 64-bit integer\n");
}

#[test]
fn standard_names_suggest_migrations_without_reserving_local_names() {
    for (source, hint) in [
        ("import console", "Use 'IO'"),
        ("import std.math", "Use 'std.Math'"),
        ("import IO as term\nterm.prompt(\"Name\")", "Use 'Input'"),
        ("from Strings import byteCount", "Use 'ByteCount'"),
        ("from Collections import sum", "Use 'Sum'"),
    ] {
        failure(
            &Case::new(source).invoke(TARA, &["check", "input.tara"]),
            hint,
        );
    }
    let case = Case::new(
        r#"
        import console
        import std.IO as Terminal
        from IO import Input as Ask
        Terminal.Write(console.prompt())
        if (false) { try Ask("?") as answer {show(answer)} catch e {show(e)} }
    "#,
    );
    fs::write(
        case.0.join("console.tara"),
        r#"public func prompt(): String { return "local" }"#,
    )
    .unwrap();
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"local");
}

#[test]
fn standard_imports_preserve_local_modules_and_resource_limits() {
    let case = Case::new("import Math\nfrom std.Math import Pi\nshow(Math.Pi, Pi>3.0)");
    fs::write(case.0.join("Math.tara"), "public const Pi=7").unwrap();
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"7true\n");
    let case = Case::new("from Strings import Upper\nshow(Upper(\"ßß\"))");
    let m = verify(format::read(&case.build()).unwrap()).unwrap();
    let limits = Limits {
        string_bytes: 3,
        ..Limits::default()
    };
    assert!(execute(&m, limits, &mut vec![])
        .unwrap_err()
        .contains("string limit"));
    failure(
        &Case::new("from Math import _sqrt").invoke(TARA, &["check", "input.tara"]),
        "E4703",
    );
}

#[test]
fn file_io_is_checked_atomic_and_cli_only() {
    let case = Case::new(
        r#"
        import File
        func update():void throws {
            try File.Write("log.txt","π")
            try File.Append("log.txt","!")
            show(File.Exists("log.txt"),try File.Read("log.txt"))
        }
        try update() catch message {show(message)}
    "#,
    );
    let program = verify(format::read(&case.build()).unwrap()).unwrap();
    assert!(execute(&program, Limits::default(), &mut vec![])
        .unwrap_err()
        .contains("disabled"));
    for output in [
        case.invoke(TARA, &["input.tara"]),
        case.invoke(TARA, &["run", "input.tara"]),
        case.invoke(TVM, &["input.tbc"]),
    ] {
        success(&output);
        assert_eq!(output.stdout, "trueπ!\n".as_bytes());
        assert_eq!(fs::read(case.0.join("log.txt")).unwrap(), "π!".as_bytes());
    }
    let bad = Case::new(
        r#"
        import File
        try File.Read("missing.txt") as data {show(data)} catch e {show("missing")}
        try File.Read("bad.txt") as data {show(data)} catch e {show(e)}
        try File.Write("../escape.txt","changed") catch e {show("refused")}
        try File.Read("large.txt") as data {show(data)} catch e {show(e)}
    "#,
    );
    fs::write(bad.0.join("bad.txt"), [255]).unwrap();
    fs::File::create(bad.0.join("large.txt"))
        .unwrap()
        .set_len(8 * 1024 * 1024 + 1)
        .unwrap();
    let out = bad.compare();
    success(&out);
    assert_eq!(
        out.stdout,
        b"missing\nFile is not valid UTF-8\nrefused\nFile exceeds the read limit\n"
    );
}

#[test]
fn io_uses_verified_services_without_an_external_adapter() {
    let case = Case::new(include_str!("../examples/standard/notes.tara"));
    case.build();
    let dump = case.invoke(TARA, &["disassemble", "input.tbc"]);
    success(&dump);
    let dump = String::from_utf8(dump.stdout).unwrap();
    for name in [
        "IO.Write",
        "IO.ReadLine",
        "File.Append",
        "File.Read",
        "Strings.Trim",
    ] {
        assert!(
            dump.lines()
                .any(|line| line.contains("Service ") && line.ends_with(name)),
            "{dump}"
        );
    }
    assert!(!dump.contains("Native "));
}

#[test]
fn io_preserves_blank_lines_and_handles_invalid_input_and_eof() {
    use std::{io::Write, process::Stdio};
    let case = Case::new(
        r#"
        import IO
        make i=0
        while(i<5) {
            try IO.Input("> ") as line {show(line)} catch e {show(e)}
            i+=1
        }
    "#,
    );
    let mut child = Command::new(TVM)
        .arg(case.build())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"\r\n\xff\n").unwrap();
    stdin.write_all(&vec![b'x'; 1024 * 1024 + 5]).unwrap();
    stdin.write_all(b"\nhello\r\n").unwrap();
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    success(&out);
    assert_eq!(out.stdout,b"> \n> Input is not valid UTF-8\n> Line exceeds the input limit\n> hello\n> End of input\n");
}

#[test]
fn collection_algorithms_preserve_width_borrows_and_mutate_only_the_view() {
    for ty in [
        "int8", "int16", "int32", "int64", "int128", "uint8", "uint16", "uint32", "uint64",
        "uint128", "float32", "float64",
    ] {
        let (values, needle) = if ty.starts_with("float") {
            ("7.0,4.0,1.0,3.0,8.0", "3.0")
        } else {
            ("7,4,1,3,8", "3")
        };
        let case = Case::new(&format!(
            r#"
            import Collections as c
            from Collections import Sum as total
            make a:Array<{ty}>=array({values})
            make v=view_mut(a,1,4)
            c.Sort(v)
            make n:{ty}=total(v)
            show(n,c.Contains(v,{needle}))
            c.Reverse(v)
            show(a)
            make part=view(a,1,3)
            show(total(part))
        "#
        ));
        let result = case.compare();
        success(&result);
        assert_eq!(result.stdout, b"8true\n[7, 4, 3, 1, 8]\n7\n", "{ty}");
    }
    let case = Case::new(
        r#"
        from Collections import Reverse, Contains, Sort, Sum, Range
        make a: Array<int8>=array(-2,1,-8)
        Sort(a)
        show(a)
        make b=array(true,false,true)
        Sort(b)
        show(b)
        make c=array('π','a','z')
        Sort(c)
        show(Contains(c,'a'),get(c,2))
        make d=Range(-3)
        show(Sum(d),d)
    "#,
    );
    let out = case.compare();
    success(&out);
    assert_eq!(
        out.stdout,
        "[-8, -2, 1]\n[false, true, true]\ntrueπ\n0[]\n".as_bytes()
    );
}

#[test]
fn collection_operations_enforce_types_loans_and_budgets() {
    for (code, reason) in [
        ("make a=array(1) make v=view(a) c.Reverse(v)", "E4100"),
        ("make a=array(1) make v=view(a) c.Sort(a) show(v)", "E4102"),
        ("make a=array(false) show(c.Sum(a))", "E4100"),
        ("make a=array(1) show(c.Contains(a,true))", "E4100"),
    ] {
        let case = Case::new(&format!("import Collections as c\n{code}"));
        failure(&case.invoke(TARA, &["check", "input.tara"]), reason);
    }
    let case =
        Case::new("from Collections import Sum\nmake a:Array<byte>=array(255,1) show(Sum(a))");
    failure(&case.compare(), "overflow");
    let case = Case::new("from Collections import Range, Sort\nmake a=Range(1000) Sort(a)");
    let m = verify(format::read(&case.build()).unwrap()).unwrap();
    for (fuel, buffer_bytes, reason) in
        [(2000, 8000, "instruction limit"), (100000, 7999, "buffer")]
    {
        let error = execute(
            &m,
            Limits {
                fuel,
                buffer_bytes,
                ..Limits::default()
            },
            &mut vec![],
        )
        .unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn test_command_discovers_suites_and_reports_all_failures() {
    let case = Case::new("from Testing import Equal\nEqual(2,2)");
    failure(&case.invoke(TARA, &["test"]), "no tests");
    success(&case.invoke(TARA, &["test", "input.tara"]));
    fs::create_dir(case.0.join("tests")).unwrap();
    fs::write(
        case.0.join("a_test.tara"),
        "import Testing\nTesting.Equal(2+2,5)",
    )
    .unwrap();
    fs::write(
        case.0.join("test_b.tara"),
        "import Testing\nTesting.Expect(false,\"expected name\")",
    )
    .unwrap();
    fs::write(
        case.0.join("tests/c_test.tara"),
        "from Testing import Equal\nEqual(\"abc\",\"abc\")",
    )
    .unwrap();
    fs::write(case.0.join("tests/d_test.tara"), "show(unknown)").unwrap();
    let out = case.invoke(TARA, &["test", "."]);
    failure(&out, "expected name");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("Expected 5, got 4") && stdout.contains("1 passed, 3 failed"),
        "{stdout}"
    );
    assert!(stdout.find("a_test.tara").unwrap() < stdout.find("test_b.tara").unwrap());
    assert!(!stdout.contains("input.tara"));
    failure(
        &Case::new("import Testing\nTesting.Equal(true,3)").invoke(TARA, &["check", "input.tara"]),
        "E4",
    );
}

#[test]
fn closures_escape_and_preserve_shared_bindings() {
    let case = Case::new(
        r#"
        func Counter(start:int, step:int){
            func Add(){start+=step}
            func Next(){Add() return start}
            return Next
        }
        func Twice(f) {show(f()," ",f())}
        make a=Counter(10,2)
        make b=Counter(5,1)
        make alias=a
        Twice(a)
        Twice(b)
        Twice(alias)
        func id(f){return f}
        func one(){return 1}
        make f=id(one)
        show(f, " ", f())
        func power(base){
            func call(n:int):int {if(n==0){return 1} return base*call(n-1)}
            return call
        }
        make two=power(2)
        show(two(8))
    "#,
    );
    let mut bytes = fs::read(case.build()).unwrap();
    let mut m = format::decode(&bytes).unwrap();
    assert_eq!(m.minor(), 10);
    bytes[6] = 9;
    assert!(format::decode(&bytes).is_err());
    // A closure graph cannot contain a strong cycle, even in forged bytecode.
    m.shapes[0][0] = format::Kind::Object(0);
    assert!(verify(m).is_err());
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"12 14\n6 7\n16 18\n<func> 1\n256\n");
}

#[test]
fn captured_operands_are_snapshots_and_views_cannot_escape() {
    let case = Case::new("make n=0 func inc(){n+=1 return n} show(n,inc(),n,inc(),n)");
    let out = case.compare();
    success(&out);
    assert_eq!(out.stdout, b"01122\n");
    for source in [
        "make a=array(1) func read(){return get(a,0)} show(read())",
        "make a=array(1) make v=view(a) func read(){return get(v,0)} show(read())",
    ] {
        let c = Case::new(source);
        failure(&c.invoke(TARA, &["check", "input.tara"]), "E4101");
    }
}

#[test]
fn lambda_forms_and_nested_lexical_scopes() {
    let c = Case::new(
        r#"
        func Apply(f,x){return f(x)}
        make factor=3
        make times=x => x*factor
        show(Apply(times,5))
        factor=4
        show(times(5))
        make add=(x,y)=>x+y
        show(add(3,2))
        make plus=x=>y=>x+y
        make inc=plus(1)
        show(inc(8))
        make typed=func(x:int):int{return x*2}
        show(typed(3)," ",Apply(x=>x*2,10))
        make count=()=>{factor+=1 return factor}
        show(count()," ",count())
    "#,
    );
    let out = c.compare();
    success(&out);
    assert_eq!(out.stdout, b"15\n20\n5\n9\n6 20\n5 6\n");
    for (source, diagnostic) in [
        ("make f=(x,x)=>x", "duplicate parameter"),
        ("make f=x=>unknown", "E2001"),
        ("make f=x=>x+1 f(false)", "E4001"),
        ("make f=()=>42 f(1)", "E4002"),
        ("make f=func(x:int):bool{return x}", "E4001"),
    ] {
        failure(
            &Case::new(source).invoke(TARA, &["check", "input.tara"]),
            diagnostic,
        );
    }
}

#[test]
fn pull_iterators_are_lazy_and_aliases_share_the_cursor() {
    let c = Case::new(
        r#"
        import Iter
        make calls=0
        make evens=Iter.Filter(Iter.Range(0,1000000000), n=>{calls+=1 return n%2==0})
        make alias=evens
        show(Iter.Count(Iter.Take(alias,0))," ",calls)
        make squares=Iter.Map(evens,n=>n*n)
        show(Iter.Collect(Iter.Take(squares,3))," ",calls)
        show(Iter.Sum(Iter.Take(alias,2))," ",calls)
        make a=array(2,3,4)
        make source=Iter.From(a)
        show(Iter.Fold(source,1,(product,n)=>product*n))
        show(Iter.Count(source))
        for word in Iter.Map(Iter.Range(1,3), n=>"hello") {show(word)}
        for n in Iter.Range(5,1) {show(1/0)}
    "#,
    );
    let out = c.compare();
    success(&out);
    assert_eq!(
        out.stdout,
        b"0 0\n[0, 4, 16] 5\n14 9\n24\n0\nhello\nhello\n"
    );
}

#[test]
fn for_in_evaluates_source_once_and_checks_callbacks() {
    let c = Case::new(
        r#"
        import Iter
        make starts=0
        func Source(){starts+=1 return Iter.Range(1,4)}
        make total=0
        for x in Source() {
            for y in Iter.Range(1,3) {total+=x*y}
        }
        show(starts," ",total)
    "#,
    );
    let out = c.compare();
    success(&out);
    assert_eq!(out.stdout, b"1 18\n");
    for (source, error) in [
        ("for n in 42 {show(n)}", "E4002"),
        ("for n in (()=>true) {show(n)}", "E4204"),
        ("Iter.Filter(Iter.Range(1,3),n=>n+1)", "E4001"),
        ("Iter.Map(Iter.Range(1,3),(a,b)=>a+b)", "E4002"),
        ("make a=array(1) make it=Iter.From(a) show(a)", "E410"),
    ] {
        let case = Case::new(&format!("import Iter\n{source}"));
        failure(&case.invoke(TARA, &["check", "input.tara"]), error);
    }
}

#[test]
fn tasks_schedule_fifo_and_move_results_across_suspension() {
    let c = Case::new(
        r#"
        func worker(n:int):int {
            show(n)
            yield()
            show(n+10)
            return n
        }
        func join(job) {return await job}
        make a=spawn worker(1)
        make b=spawn worker(2)
        show(join(b),await a)
        func chain(n:int):int {
            if(n==0){return 0}
            make child=spawn chain(n-1)
            return 1+await child
        }
        show(await spawn chain(1000))
        func late(){yield() show("done")}
        spawn late()
    "#,
    );
    let out = c.compare();
    success(&out);
    assert_eq!(out.stdout, b"1\n2\n11\n12\n21\n1000\ndone\n");
}

#[test]
fn tasks_support_generic_calls_owned_data_and_checked_errors() {
    let c = Case::new(
        r#"
        import Strings
        func copy<T>(v:T):T {return v}
        func append(values:Array<int>):Array<int> throws {
            push(values,3)
            return values
        }
        make a=spawn copy<int32>(4)
        make b=spawn append(array(1,2))
        make c=spawn Strings.ParseInt("bad")
        make d=spawn Strings.ParseInt("123")
        yield()
        show(await a)
        try await b as data {show(data)} catch message {show(message)}
        try await c as value {show(value)} catch message {show("caught")}
        try await d as n {show(n)} catch message {show(message)}
        make twice=x=>x*2
        show(await spawn twice(7))
    "#,
    );
    let out = c.compare();
    success(&out);
    assert_eq!(out.stdout, b"4\n[1, 2, 3]\ncaught\n123\n14\n");
}

#[test]
fn invalid_tasks_fail_before_any_code_executes() {
    for (src,message) in [
        ("make t=spawn id(1) show(await t) show(await t)","already awaited"),
        ("make t=spawn id(1) make u=t show(await t)","already awaited"),
        ("make t=spawn id(1) show(t)","await the task"),
        ("make x=1 show(await x)","await expects a task"),
        ("make x=1 make t=spawn x","spawn expects a function call"),
        ("make t=spawn id(array(2)) show(len(t))","E4100"),
        ("make xs=array(1) make t=spawn id(xs) show(xs)","use after move"),
        ("make xs=array(1) make s=view(xs) make t=spawn id(s)","view"),
        ("make n=1 func f(){return n} make t=spawn f()","avoid capturing"),
        ("class C { n:int init(n:int){self.n=n} } func getn(c:C){return 1} make t=spawn getn(C(1))","independent data"),
        ("yield(1)","yield() takes no arguments"),
    ] {
        let c=Case::new(&format!("func id(x){{return x}} show(999) {src}"));
        for mode in ["check","run","build"] {
            let out=c.invoke(TARA,&[mode,"input.tara"]);
            failure(&out,message);
            assert!(out.stdout.is_empty());
        }
    }
}

#[test]
fn task_limits_traps_and_fairness_are_program_wide() {
    let c = Case::new(
        r#"
        func spin():void {make i=0 while(i<10000){i+=1} show("end")}
        func quick():void {show("quick")}
        make first=spawn spin()
        make second=spawn quick()
        await first
        await second
    "#,
    );
    let module = verify(format::read(&c.build()).unwrap()).unwrap();
    let mut out = vec![];
    execute(&module, Limits::default(), &mut out).unwrap();
    assert_eq!(out, b"quick\nend\n");
    for (limits, reason) in [
        (
            Limits {
                frames: 2,
                ..Limits::default()
            },
            "frame limit",
        ),
        (
            Limits {
                slots: module.module().functions[0].slots.len(),
                ..Limits::default()
            },
            "slot limit",
        ),
        (
            Limits {
                fuel: 1000,
                ..Limits::default()
            },
            "instruction limit",
        ),
        (
            Limits {
                output_bytes: 7,
                ..Limits::default()
            },
            "output limit",
        ),
    ] {
        let err = execute(&module, limits, &mut Vec::new()).unwrap_err();
        assert!(err.contains(reason), "{err}");
    }
    let trap = Case::new("func fail(){return 1/0} spawn fail()");
    failure(&trap.compare(), "division by zero");
}

#[test]
fn task_bytecode_rejects_forged_handles_and_older_headers() {
    use format::{Code, Kind};
    let c = Case::new("func inc(n:int):int{return n+1} make t=spawn inc(3) show(await t)");
    let mut bytes = fs::read(c.build()).unwrap();
    let decode = || format::decode(&bytes).unwrap();
    assert_eq!(decode().minor(), 11);
    for code in [Code::Await, Code::Spawn] {
        let mut m = decode();
        let op = m.functions[0].blocks[0]
            .ops
            .iter_mut()
            .find(|op| op.code == code)
            .unwrap();
        op.b = format::NONE;
        assert!(verify(m).is_err());
    }
    for bad in [
        Kind::Int,
        Kind::Task(2),
        Kind::Task(7),
        Kind::Task(66),
        Kind::Task(0xffff),
    ] {
        let mut m = decode();
        let slot = m.functions[0]
            .slots
            .iter_mut()
            .find(|k| matches!(k, Kind::Task(_)))
            .unwrap();
        *slot = bad;
        assert!(verify(m).is_err());
    }
    bytes[6] = 10;
    assert!(format::decode(&bytes).is_err());
}

#[test]
fn task_timers_suspend_only_the_caller_and_charge_fuel() {
    let c = Case::new(
        r#"
        func later(n:int):int {sleep(2) show("woke") return n}
        func now():int {show("ready") return 3}
        make a=spawn later(4)
        make b=spawn now()
        sleep(0)
        show(await a + await b)
    "#,
    );
    let file = c.build();
    let module = verify(format::read(&file).unwrap()).unwrap();
    assert!(execute(&module, Limits::default(), &mut vec![])
        .unwrap_err()
        .contains("host timers are disabled"));
    failure(
        &c.invoke(TVM, &["input.tbc", "--fuel", "1000"]),
        "instruction limit",
    );
    let out = c.compare();
    success(&out);
    assert_eq!(out.stdout, b"ready\nwoke\n7\n");
    for n in ["-1", "60001"] {
        let c = Case::new(&format!("sleep({n})"));
        failure(&c.invoke(TARA, &["run", "input.tara"]), "0 to 60000");
    }
    let c = Case::new("sleep(1.5)");
    failure(&c.invoke(TARA, &["check", "input.tara"]), "milliseconds");
}

#[test]
fn json_documents_are_immutable_checked_and_versioned() {
    let case = Case::new(
        r#"
import JSON
import Dict
func Demo(): void throws {
    make before = Dict.New()
    make after = try Dict.Set(before, "key", JSON.FromString("Tara"))
    show(Dict.Has(before, "key"), Dict.Has(after, "key"))
    show(try Dict.Keys(after))
    show(try Dict.Remove(after, "key"))
    make items = try JSON.Add(JSON.NewArray(), JSON.Null())
    show(JSON.IsNull(try JSON.At(items, 0)))
    try JSON.At(items, -1) as unused { show("unexpected") } catch error { show("index") }
    try Dict.Get(before, "key") as unused { show("unexpected") } catch error { show("missing") }
    try JSON.AsInt(after) as unused { show("unexpected") } catch error { show("type") }
    try JSON.Parse("[") as unused { show("unexpected") } catch error { show("invalid") }
}
try Demo() catch error { show(error) }
"#,
    );
    let mut bytes = fs::read(case.build()).unwrap();
    assert_eq!(format::decode(&bytes).unwrap().minor(), 12);
    bytes[6] = 11;
    assert!(format::decode(&bytes).is_err());
    let out = case.compare();
    success(&out);
    assert_eq!(
        out.stdout,
        b"falsetrue\n[\"key\"]\n{}\ntrue\nindex\nmissing\ntype\ninvalid\n"
    );
}

#[test]
fn local_sockets_yield_to_peers_and_require_host_access() {
    let c = Case::new(include_str!("../examples/network/echo.tara"));
    let m = verify(format::decode(&fs::read(c.build()).unwrap()).unwrap()).unwrap();
    assert!(execute(&m, Limits::default(), &mut Vec::new())
        .unwrap_err()
        .contains("disabled"));
    let out = c.compare();
    success(&out);
    assert_eq!(out.stdout, b"Hello over TCP\nHello over UDP\n");
}

#[test]
fn socket_handles_reject_invalid_types_and_reuse() {
    let c = Case::new(
        r#"
import TCP
import UDP
func Check(): void throws {
    make sock = try UDP.Bind("127.0.0.1:0")
    try TCP.Close(sock) catch error { show("wrong kind") }
    try UDP.Close(sock)
    try UDP.Close(sock) catch error { show("closed") }
    try TCP.Connect("bad address") as unused { show("unexpected") } catch error { show("address") }
}
try Check() catch error { show(error) }
"#,
    );
    let out = c.compare();
    success(&out);
    assert_eq!(out.stdout, b"wrong kind\nclosed\naddress\n");
}

#[test]
fn http_client_returns_status_and_body_and_checks_invalid_urls() {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let c = Case::new(&format!(
        r#"
import HTTP
make request = spawn HTTP.Get("http://{addr}/missing")
try await request as response {{
    show(response.Status, response.Body)
}} catch error {{ show(error) }}
try HTTP.Get("invalid") as unexpected {{ show("unexpected") }} catch error {{ show("invalid") }}
"#
    ));
    let _ = c.build();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(&stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert!(line.starts_with("GET /missing "));
        loop {
            line.clear();
            assert!(reader.read_line(&mut line).unwrap() > 0);
            if line == "\r\n" {
                break;
            }
        }
        stream
            .write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnone",
            )
            .unwrap();
    });
    let out = c.invoke(TVM, &["input.tbc"]);
    success(&out);
    assert_eq!(out.stdout, b"404none\ninvalid\n");
    server.join().unwrap();
}

#[test]
fn http_routes_json_over_loopback() {
    let c = Case::new(include_str!("../examples/network/http.tara"));
    let out = c.compare();
    success(&out);
    assert_eq!(out.stdout, b"201 {\"language\":\"Tara\"}\n");
}

#[test]
fn local_json_api_round_trips_bound_sql_parameters() {
    let c = Case::new(include_str!("../examples/network/books.tara"));
    let out = c.compare();
    success(&out);
    assert_eq!(
        out.stdout,
        b"201 [{\"id\":1,\"title\":\"A Reader's Guide\"}]\n"
    );
}

#[test]
fn sqlite_transactions_persistence_and_checked_failures() {
    let c = Case::new(
        r#"
import SQLite
import JSON
func Demo(): void throws {
    make db = try SQLite.Open("notes.db")
    try SQLite.Execute(db, "CREATE TABLE notes (body TEXT)")
    try SQLite.Execute(db, "BEGIN")
    try SQLite.Execute(db, "INSERT INTO notes VALUES ('temporary')")
    try SQLite.Execute(db, "ROLLBACK")
    make args = try JSON.Add(JSON.NewArray(), JSON.FromString("Tara's guide"))
    show(try SQLite.ExecuteWith(db, "INSERT INTO notes VALUES (?)", args))
    try SQLite.Close(db)
    make other = try SQLite.Open("notes.db")
    show(try SQLite.QueryWith(other, "SELECT body FROM notes WHERE body = ?", args))
    try SQLite.Query(other, "DELETE FROM notes") as unused { show("unexpected") } catch error { show("readonly") }
    try SQLite.Execute(other, "ATTACH 'other.db' AS other") as unused { show("unexpected") } catch error { show("attach") }
    try SQLite.Execute(other, "DELETE FROM notes; DROP TABLE notes") as unused { show("unexpected") } catch error { show("multiple") }
    try SQLite.Query(other, "SELECT 1 AS x, 2 AS x") as unused { show("unexpected") } catch error { show("columns") }
    try SQLite.Open("../outside.db") as unused { show("unexpected") } catch error { show("path") }
    try SQLite.Close(other)
    try SQLite.Close(other) catch error { show("closed") }
}
try Demo() catch error { show(error) }
"#,
    );
    let _ = c.build();
    assert!(!c.0.join("notes.db").exists());
    let out = c.invoke(TVM, &["input.tbc"]);
    success(&out);
    assert_eq!(
        out.stdout,
        b"1\n[{\"body\":\"Tara's guide\"}]\nreadonly\nattach\nmultiple\ncolumns\npath\nclosed\n"
    );
    assert!(!c.0.join("other.db").exists());
}

#[test]
fn bundled_http_and_sqlite_dependencies_ignore_local_modules() {
    let c = Case::new(
        r#"
import std.HTTP as Web
import std.SQLite as DB
func Demo(): void throws {
    make db = try DB.Open(":memory:")
    show(try DB.Query(db, "SELECT 1 AS n"))
    try DB.Close(db)
    try Web.Get("invalid") as response { show(response.Status) } catch error { show("caught") }
}
try Demo() catch error { show(error) }
"#,
    );
    for name in ["Dict.tara", "JSON.tara"] {
        fs::write(c.0.join(name), "invalid local module").unwrap();
    }
    let out = c.compare();
    success(&out);
    assert_eq!(out.stdout, b"[{\"n\":1}]\ncaught\n");
}

#[test]
fn profile_preserves_output_and_reports_identical_source_and_tbc_counts() {
    let c = Case::new("func step(n:int):int{return n+1} make n=0 while(n<10){n=step(n)} show(n)");
    c.build();
    let mut baseline = None;
    for output in [
        c.invoke(TARA, &["profile", "input.tara", "--json"]),
        c.invoke(TARA, &["profile", "input.tbc", "--json"]),
        c.invoke(TVM, &["input.tbc", "--profile-json"]),
    ] {
        success(&output);
        assert_eq!(output.stdout, b"10\n");
        let mut data: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert!(data
            .as_object_mut()
            .unwrap()
            .remove("elapsed_ns")
            .unwrap()
            .is_number());
        assert_eq!(data["peak_frames"], 2);
        assert_eq!(data["functions"][1]["calls"], 10);
        assert_eq!(data["opcodes"]["AddI"], 10);
        assert_eq!(data["output_bytes_charged"], 3);
        let total: u64 = data["opcodes"]
            .as_object()
            .unwrap()
            .values()
            .map(|n| n.as_u64().unwrap())
            .sum();
        assert_eq!(data["instructions"], total);
        assert_eq!(baseline.get_or_insert(data.clone()), &data);
    }
    let human = c.invoke(TARA, &["profile", "input.tara"]);
    success(&human);
    assert!(String::from_utf8_lossy(&human.stderr).contains("Peak stack"));
    failure(
        &c.invoke(TVM, &["input.tbc", "--profile", "--fuel", "2"]),
        "instruction limit exceeded",
    );
}

#[test]
fn profile_counts_suspended_frames_and_budget_charges() {
    let c = Case::new(
        r#"import Collections
        func size(data:Array<int>):int {yield() return len(data)}
        make a=spawn size(Collections.Range(0,10))
        make b=spawn size(Collections.Range(0,20))
        show(await a + await b)"#,
    );
    let out = c.invoke(TARA, &["profile", "input.tara", "--json"]);
    success(&out);
    assert_eq!(out.stdout, b"30\n");
    let data: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(data["peak_frames"], 3);
    assert_eq!(data["buffer_bytes_charged"], 240);
    assert_eq!(data["opcodes"]["Spawn"], 2);
}

#[test]
fn range_sum_checks_prefix_overflow_and_preserves_other_uses() {
    let c = Case::new(
        r#"
        from Collections import Range as interval, Sum as total
        show(total(interval(-5,4)))
        show(total(interval(10)))
        show(total(interval(3,3)))
        show(total(interval(5,-2)))
        show(total(interval(0,1000000000)))
        make xs=interval(1,4)
        show(total(xs),xs)
    "#,
    );
    let mut bytes = fs::read(c.build()).unwrap();
    let mut m = format::decode(&bytes).unwrap();
    assert_eq!(m.minor(), 13);
    let op = m.functions[0]
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.ops)
        .find(|op| op.code == format::Code::SumRange)
        .unwrap();
    op.c = 1;
    assert!(verify(m).is_err());
    bytes[6] = 12;
    assert!(format::decode(&bytes).is_err());
    let out = c.compare();
    success(&out);
    assert_eq!(
        out.stdout,
        b"-9\n45\n0\n0\n499999999500000000\n6[1, 2, 3]\n"
    );
    for bounds in [
        "-5000000000,5000000001",
        "0,5000000000",
        "-9223372036854775808,-9223372036854775806",
    ] {
        let c = Case::new(&format!(
            "import Collections\nshow(Collections.Sum(Collections.Range({bounds})))"
        ));
        failure(&c.compare(), "integer overflow");
    }
}

#[test]
fn native_scalars_match_tvm_after_sources_are_removed() {
    for source in [
        include_str!("../examples/performance.tara"),
        r#"
        func Step(value:int):int {
            if(value%2==0){return value/2}
            return value*3+1
        }
        make n=27
        make steps=0
        while(n!=1 and steps<1000){ n=Step(n) steps+=1 }
        show("π \"{value}\" \\ ", steps," ",steps<=1000," ", 1.5/2.0, 'Ω')
        "#,
        "show(1) make x=9223372036854775807 show(x+1)",
        "make n=0 show(8/n)",
    ] {
        let c = Case::new(source);
        let tvm = c.invoke(TARA, &["run", "input.tara"]);
        let exe = c.0.join(format!("input{}", std::env::consts::EXE_SUFFIX));
        success(&c.invoke(TARA, &["native", "input.tara"]));
        failure(&c.invoke(TARA, &["native", "input.tara"]), "already exists");
        fs::remove_file(c.0.join("input.tara")).unwrap();
        let output = Command::new(exe).current_dir(&c.0).output().unwrap();
        assert_eq!(output.status.code(), tvm.status.code());
        assert_eq!(output.stdout, tvm.stdout);
        if !tvm.status.success() {
            let reason = String::from_utf8_lossy(&output.stderr);
            assert!(String::from_utf8_lossy(&tvm.stderr)
                .contains(reason.trim().strip_prefix("Tara: ").unwrap()));
        }
    }
}

#[test]
fn native_refuses_unsupported_programs_without_publishing_outputs() {
    for (source, reason) in [
        (
            "func recurse(n:int):int {if(n==0){return 0} return recurse(n-1)} show(recurse(2))",
            "acyclic",
        ),
        ("make a=array(1,2) show(a)", "unsupported native"),
        ("import IO\nIO.Write(\"skip\")", "unsupported native"),
    ] {
        let c = Case::new(source);
        let output = c.invoke(TARA, &["native", "input.tara", "-o", "program.exe"]);
        failure(&output, reason);
        assert!(!c.0.join("program.exe").exists());
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn inspect_verifies_without_execution_or_loading_adapters() {
    let c = Case::new(
        r#"
import File
native "Reviews" func Rate(value:int):int
show("should never run")
try File.Write("untouched", "private constant") catch error { show(error) }
show(Rate(5))
"#,
    );
    c.build();
    let mut previous = None;
    for output in [
        c.invoke(TARA, &["inspect", "input.tara", "--json"]),
        c.invoke(TARA, &["inspect", "input.tbc", "--json"]),
        c.invoke(TVM, &["input.tbc", "--inspect-json"]),
    ] {
        success(&output);
        let data: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(data["permissions"], serde_json::json!(["write", "native"]));
        assert_eq!(data["native_packages"], serde_json::json!(["Reviews"]));
        assert_eq!(data["services"], serde_json::json!(["File.Write"]));
        assert_eq!(previous.get_or_insert(data.clone()), &data);
        assert!(!data.to_string().contains("private constant"));
        assert!(!c.0.join("untouched").exists());
    }
    let mut bytes = fs::read(c.0.join("input.tbc")).unwrap();
    bytes[6] = 0;
    fs::write(c.0.join("input.tbc"), bytes).unwrap();
    let invalid = c.invoke(TVM, &["input.tbc", "--inspect"]);
    assert!(!invalid.status.success());
    assert!(invalid.stdout.is_empty());
}

#[test]
fn inspect_reports_host_calls_in_tasks_and_library_helpers() {
    let c = Case::new(include_str!("../examples/network/books.tara"));
    let out = c.invoke(TARA, &["inspect", "input.tara", "--json"]);
    success(&out);
    let info: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        info["permissions"],
        serde_json::json!(["network", "sqlite"])
    );
    assert_eq!(info["tbc"], "1.12");
    for exe in [TARA, TVM] {
        let version = c.invoke(exe, &["--version"]);
        success(&version);
        assert!(String::from_utf8_lossy(&version.stdout).contains(env!("CARGO_PKG_VERSION")));
    }
}

#[test]
fn restricted_execution_precedes_all_program_effects() {
    let c = Case::new(
        r#"
import File
import IO
show("start")
try File.Write("audit.txt","ok") catch error {show(error)}
if(false) { try IO.ReadLine() as line {show(line)} catch error {show(error)} }
"#,
    );
    c.build();
    for denied in [
        c.invoke(TARA, &["run", "input.tara", "--allow", "write"]),
        c.invoke(TARA, &["profile", "input.tbc", "--allow", "stdin"]),
        c.invoke(TVM, &["input.tbc", "--allow", "none", "--profile-json"]),
    ] {
        failure(&denied, "host access denied before execution");
        assert!(denied.stdout.is_empty());
        assert!(!c.0.join("audit.txt").exists());
    }
    let allowed = c.invoke(TVM, &["input.tbc", "--allow", "write,stdin"]);
    success(&allowed);
    assert_eq!(allowed.stdout, b"start\n");
    assert_eq!(fs::read(c.0.join("audit.txt")).unwrap(), b"ok");
}

#[test]
fn explicit_permissions_do_not_replace_native_trust() {
    let c = Case::new("native \"missing\" func test():int show(test())");
    failure(
        &c.invoke(TARA, &["run", "input.tara", "--allow", "none"]),
        "host access denied",
    );
    failure(
        &c.invoke(
            TARA,
            &[
                "run",
                "input.tara",
                "--allow",
                "none",
                "--trust",
                "missing.manifest",
            ],
        ),
        "--trust requires native",
    );
    failure(
        &c.invoke(TARA, &["run", "input.tara", "--allow", "native"]),
        "requires explicit trust",
    );
}

#[test]
fn run_and_profile_share_resource_limits_and_permission_syntax() {
    let c = Case::new("make xs=array(1,2,3) show(xs)");
    c.build();
    for (flag, n, reason) in [
        ("--frames", "0", "entry frame"),
        ("--slots", "0", "entry frame"),
        ("--fuel", "1", "instruction limit"),
        ("--buffer-bytes", "23", "buffer limit"),
        ("--output-bytes", "3", "output limit"),
        ("--allow", "net", "unknown permission"),
        ("--allow", "none,read", "unknown permission"),
        ("--allow", "read,read", "duplicate permission"),
    ] {
        failure(&c.invoke(TARA, &["run", "input.tara", flag, n]), reason);
        failure(&c.invoke(TVM, &["input.tbc", "--profile", flag, n]), reason);
    }
    let result = c.invoke(
        TARA,
        &[
            "profile",
            "input.tara",
            "--json",
            "--buffer-bytes",
            "24",
            "--allow",
            "none",
        ],
    );
    success(&result);
    assert_eq!(result.stdout, b"[1, 2, 3]\n");
    failure(
        &c.invoke(TVM, &["input.tbc", "--allow", "none", "--allow", "read"]),
        "duplicate option",
    );
    let text = Case::new("show(\"T\"+\"ara\")");
    failure(
        &text.invoke(TARA, &["run", "input.tara", "--string-bytes", "3"]),
        "string limit",
    );
}

#[test]
fn network_and_sqlite_are_separate_and_optional() {
    let c = Case::new(include_str!("../examples/network/books.tara"));
    c.build();
    for (allowed, missing) in [("network", "sqlite"), ("sqlite", "network")] {
        let out = c.invoke(TVM, &["input.tbc", "--allow", allowed]);
        failure(&out, &format!("denied before execution: {missing}"));
        assert!(out.stdout.is_empty());
    }
    let result = c.invoke(TVM, &["input.tbc", "--allow", "network,sqlite"]);
    success(&result);
    assert!(result.stdout.starts_with(b"201 "));
}

#[test]
fn archived_tbc_versions_keep_their_behavior() {
    let mut seen = std::collections::BTreeSet::new();
    for file in fs::read_dir("tests/compatibility").unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "tbc") {
            continue;
        }
        let (version, name) = path
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .split_once('-')
            .unwrap();
        let bytes = fs::read(&path).unwrap();
        let (module, minor) = format::read_versioned(&path).unwrap();
        assert!(seen.insert(minor));
        assert_eq!(format!("1.{minor}"), version);
        let verified = verify(module).unwrap();
        assert_eq!(format::encode(verified.module()).unwrap(), bytes);
        let c = Case::new("");
        fs::write(c.0.join("old.tbc"), bytes).unwrap();
        let inspected = c.invoke(TVM, &["old.tbc", "--inspect-json"]);
        success(&inspected);
        let report: serde_json::Value = serde_json::from_slice(&inspected.stdout).unwrap();
        assert_eq!(report["tbc"], version);
        if minor == 8 {
            assert_eq!(report["permissions"], serde_json::json!(["native"]));
            failure(
                &c.invoke(TVM, &["old.tbc", "--allow", "none"]),
                "host access denied",
            );
            continue;
        }
        let out = c.invoke(
            TVM,
            &[
                "old.tbc",
                "--allow",
                if minor == 11 { "timer" } else { "none" },
            ],
        );
        success(&out);
        assert_eq!(
            out.stdout,
            fs::read(format!("tests/expected/{name}.stdout")).unwrap()
        );
    }
    assert_eq!(seen, (0..=13).collect());
}

#[test]
fn target_version_rejects_incompatible_builds_before_publishing() {
    let c = Case::new(include_str!("../examples/performance.tara"));
    fs::write(c.0.join("saved.tbc"), b"previous").unwrap();
    failure(
        &c.invoke(
            TARA,
            &[
                "build",
                "input.tara",
                "-o",
                "saved.tbc",
                "--target-tbc",
                "1.12",
            ],
        ),
        "requires TBC 1.13",
    );
    assert_eq!(fs::read(c.0.join("saved.tbc")).unwrap(), b"previous");
    for v in ["1.14", "0.1", "1.01", "1", ""] {
        failure(
            &c.invoke(TARA, &["build", "input.tara", "--target-tbc", v]),
            "invalid TBC target",
        );
    }
    let simple = Case::new("show(42)");
    success(&simple.invoke(
        TARA,
        &[
            "build",
            "input.tara",
            "--target-tbc",
            "1.9",
            "-o",
            "old.tbc",
        ],
    ));
    let path = simple.0.join("old.tbc");
    assert_eq!(format::read_versioned(&path).unwrap().1, 0);
    let mut b = fs::read(&path).unwrap();
    b[6] = 2;
    fs::write(path, b).unwrap();
    let out = simple.invoke(TARA, &["inspect", "old.tbc", "--json"]);
    success(&out);
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["tbc"], "1.2");
    assert_eq!(report["minimum_tbc"], "1.0");
}

#[test]
fn test_suites_enforce_controls_in_each_child() {
    let c = Case::new("");
    fs::write(
        c.0.join("audit_test.tara"),
        r#"import File
try File.Write("marker","ran") catch error { show(error) }"#,
    )
    .unwrap();
    for exe in [TARA, TVM] {
        let help = c.invoke(exe, &["--help"]);
        success(&help);
        let text = String::from_utf8(help.stdout).unwrap();
        assert!(text.contains("inspect") && text.contains("--allow"));
    }
    failure(
        &c.invoke(TARA, &["test", "--allow", "none"]),
        "host access denied",
    );
    failure(
        &c.invoke(TARA, &["test", ".", "--trust", "lib"]),
        "invalid test option",
    );
    failure(
        &c.invoke(TARA, &["run", "audit_test.tara", "--trust", "--allow"]),
        "needs a value",
    );
    failure(
        &c.invoke(TARA, &["test", ".", "--fuel", "0"]),
        "instruction limit exceeded",
    );
    assert!(!c.0.join("marker").exists());
    success(&c.invoke(TARA, &["test", ".", "--allow", "write"]));
    assert_eq!(fs::read(c.0.join("marker")).unwrap(), b"ran");
}
