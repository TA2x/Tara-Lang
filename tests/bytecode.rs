use std::{
    fs,
    path::{Path, PathBuf},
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
    let mut count = 0;
    for file in fs::read_dir(Path::new("examples")).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_some_and(|e| e == "tara") {
            success(&Case::new(&fs::read_to_string(path).unwrap()).compare());
            count += 1;
        }
    }
    assert!(count >= 7);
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
    let case = Case::new(
        "func int f(x:int){return x*2} for(make i=0;i<3;i=i+1){if(i==0 || i>1){show(f(i))}}",
    );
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
