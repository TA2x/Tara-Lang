mod common;

use std::{
    fs,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

fn run(source: &str) -> Output {
    invoke(&[], source)
}

fn invoke(args: &[&str], source: &str) -> Output {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "tara-{}-{}.tara",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_Tara"))
        .args(args)
        .arg(&path)
        .output()
        .unwrap();
    fs::remove_file(path).unwrap();
    output
}

fn expect(source: &str, expected: &str) {
    let out = run(source);
    assert!(
        out.status.success(),
        "{source}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
}

fn rejects(source: &str, message: &str) {
    let out = run(source);
    let error = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(1), "{error}");
    assert!(error.contains(message), "{source}: {error}");
}

#[test]
fn control_flow_keywords_and_identifiers() {
    expect("make when=0 make otherwise=1 make during=2 while(when<during){when=when+otherwise} if(when==2){show(when)}else{show(0)}","2\n");
    for source in ["when(true){}", "if(false){} otherwise{}", "during(false){}"] {
        rejects(source, "ParseError");
    }
}

#[test]
fn malformed_source_fails_before_execution() {
    rejects(
        "show(1)\nmake x = \"oops",
        "line 2, col 10] unterminated string",
    );
    rejects("show(\"🎉\") @", "line 1, col 11");
    rejects("if(false){return 3}", "return outside");
    rejects("func f(x,x){}", "duplicate parameter");
    rejects("func f(x:void){}", "cannot have type void");
    rejects("show(18446744073709551616)", "literal out of range");
    rejects("show(9223372036854775808)", "literal out of range");
    rejects(
        &format!("show({}.1)", "9".repeat(400)),
        "float literal out of range",
    );
}

#[test]
fn arithmetic_and_short_circuiting() {
    expect(
        "show(10-2*3-1,\",\",10%3,\",\",2+1.5) show(true or 1/0==0) show(false && 1/0==0)",
        "3,1,3.5\ntrue\nfalse\n",
    );
    expect("show(-9223372036854775808)", "-9223372036854775808\n");
    for expr in [
        "9223372036854775807+1",
        "-9223372036854775808-1",
        "9223372036854775807*2",
        "-9223372036854775808/-1",
        "-9223372036854775808%-1",
        "--9223372036854775808",
    ] {
        rejects(expr, "integer overflow");
    }
    rejects("1/0", "division by zero");
    rejects("1%0", "modulo by zero");
}

#[test]
fn annotations_and_arity_are_checked() {
    rejects("func f(x:int){} f(false)", "argument 'x': expected int");
    rejects("func int f(){return true} f()", "return: expected int");
    rejects("func String f(){} f()", "expected String, got nil");
    rejects("func void f(){return 1} f()", "expected nil, got int");
    rejects("func f(x:float){x=false} f(1.0)", "expected float");
    rejects("func f(x){} f()", "expects 1 arg");
    expect("func id(a){ return a } show(id(\"π\"),id(1))", "π1\n");
}

#[test]
fn functions_see_definitions_and_never_unrelated_callers() {
    rejects(
        "func f(){return x} func g(x){return f()} g(5)",
        "undefined variable 'x'",
    );
    expect("make x=1 func read(){return x} func f(x){func local(){return x} show(read(),local())} f(2) show(x)", "12\n1\n");
    expect(
        "make x=1 func f(){make x=2} f() show(x) func g(){x=3} g() show(x)",
        "1\n3\n",
    );
    rejects(
        "func f(x){func get(){return x} return get} make g=f(1) func h(x){return g()} h(2)",
        "scope of 'g' has expired",
    );
}

#[test]
fn loops_preserve_outer_bindings_and_unwind_on_return() {
    expect(
        "make i=8 make sum=0 for(make i=0;i<4;i=i+1){sum=sum+i} show(i,sum)",
        "86\n",
    );
    expect(
        "func int f(){for(;;){while(true){return 7}}} show(f())",
        "7\n",
    );
}

#[test]
fn excessive_nesting_reports_an_error() {
    rejects(
        "func int recurse(){return recurse()} recurse()",
        "execution nesting limit",
    );
    rejects(&format!("{}0", "!".repeat(10000)), "syntax nesting limit");
    rejects(
        &format!("{}0", "1+".repeat(10000)),
        "binary expression too long",
    );
}

#[test]
fn bundled_programs_run() {
    for path in common::programs() {
        let source = fs::read_to_string(&path).unwrap();
        let check = invoke(&["check"], &source);
        assert!(
            check.status.success(),
            "{}: {}",
            path.display(),
            String::from_utf8_lossy(&check.stderr)
        );
        let out = run(&source);
        assert!(
            out.status.success(),
            "{}: {}",
            path.display(),
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert!(!stdout.contains("FAIL:"), "{stdout}");
        if path.ends_with("functions_test.tara") {
            assert_eq!(stdout.matches("PASS:").count(), 19);
        }
    }
}

#[test]
fn v0_1_expression_boundaries() {
    expect(
        "make a=0 make b=0 a=b=5 show(a,b) show(9\n-2-1) show(-7/3, -7%3) show(1==1.0)",
        "55\n6\n-2-1\nfalse\n",
    );
    expect(r#"show("π\t#\q", "\\", "\"") # comment"#, "π\t#\\q\\\"\n");
    expect("func empty(){return; show(1)} show(empty())", "nil\n");
    for (source, expected, diagnostic) in [
        ("show(7) show(", "", "ParseError"),
        ("show(7) show(3 / 0)", "7\n", "division by zero"),
    ] {
        let out = run(source);
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
        assert!(String::from_utf8(out.stderr).unwrap().contains(diagnostic));
    }
}

#[test]
fn diagnostics_locate_nested_failures_and_eof() {
    let out = run("func f(){\r\n  show(\"π\", 3 / 0)\r\n}\r\nf()");
    let error = String::from_utf8(out.stderr).unwrap();
    assert!(error.contains(".tara:2:15: E3001"), "{error}");
    assert!(
        error.ends_with("  show(\"π\", 3 / 0)\n              ^\n"),
        "{error}"
    );
    rejects("show(\n", ".tara:2:1: E1001");
    rejects("1 = 3", ".tara:1:1: E1001");
}

#[test]
fn v0_2_declarations_never_mutate_existing_bindings() {
    rejects("make n=1 make n=2", "Use `n = ...`");
    rejects("make n=1 while(n>0){make n=n-1}", "already declared");
    rejects("func f(a){make a=9} f(3)", "already declared");
    rejects("make f=2 func f(){}", "already declared");
    expect(
        "make i=2 for(make i=i;i>0;i=i-1){show(i)} show(i)",
        "2\n1\n2\n",
    );
}

#[test]
fn v0_2_resolution_precedes_side_effects() {
    for invalid in [
        "make x=x",
        "x = 1",
        "show(true or missing)",
        "if(false){missing()}",
        "func unused(){return x} make x=1",
        "if(true){make x=1} show(x)",
        "for(make i=0;i<1;i=i+1){} show(i)",
    ] {
        let out = run(&format!("show(7)\n{invalid}"));
        assert!(out.stdout.is_empty(), "{invalid}");
        assert_eq!(out.status.code(), Some(1));
        assert!(
            String::from_utf8(out.stderr).unwrap().contains("E2001"),
            "{invalid}"
        );
    }
    rejects("make a=1\nmake a=2", ".tara:1:1: previous declaration");
    rejects("make a=1\nmake a=2", ".tara:2:1: E2002");
}

#[test]
fn v0_2_slots_follow_lexical_parents_across_calls() {
    expect("make x=8 func outer(x){func inc(){x=x+1} func invoke(x){inc() show(x)} invoke(5) return x} show(outer(1),x)", "5\n28\n");
    expect(
        "make x=1 func outer(){func read(){return x} make x=2 show(read(),x)} outer()",
        "12\n",
    );
    expect("if(false){make a=1} make b=3 for(make i=b;i>0;i=i-1){make c=i func f(){return c} show(f())}", "3\n2\n1\n");
    expect(
        "func sum(n){if(n==0){return 0} return n+sum(n-1)} make alias=sum show(alias(5))",
        "15\n",
    );
}

#[test]
fn check_validates_without_executing() {
    let out = invoke(&["check"], "show(1) show(3/0)");
    assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
    for (source, code) in [
        ("show(", "E1001"),
        ("show(1) missing()", "E2001"),
        ("make a=1 make a=2", "E2002"),
    ] {
        let out = invoke(&["check"], source);
        assert!(out.stdout.is_empty());
        assert_eq!(out.status.code(), Some(1));
        assert!(String::from_utf8(out.stderr).unwrap().contains(code));
    }
    assert!(!invoke(&["unknown"], "show(1)").status.success());
}

#[test]
fn v0_2_conditions_require_boolean_values() {
    for source in [
        "if(1){}",
        "while(0){}",
        "for(;nil;){}",
        "show(!2)",
        "show(true and 1)",
        "show(false || \"\")",
        "show(0 && true)",
    ] {
        rejects(source, "expected bool");
    }
    rejects("if(1){}", ".tara:1:4:");
    expect(
        "make x=0 show(true or (x=1)==1) show(false && (x=2)==2) show(x)",
        "true\nfalse\n0\n",
    );
}

#[test]
fn static_errors_stop_all_output_in_both_modes() {
    for (invalid, code) in [
        ("func int f(x:int){return x} f(false)", "E4001"),
        ("func int f(x:int){if(x>0){return 1}}", "E4001"),
        ("func f(x){if(x){return 1} else{return false}}", "E4001"),
        ("func void f(){return 1}", "E4001"),
        ("make x=2 func update(){x=false}", "E4001"),
        ("make x=1 x=1.0", "E4001"),
        ("show(true or 1/0)", "E4001"),
        ("func f(){return f()}", "E4004"),
        ("func add(x,y){return x+y} if(false){add(1,true)}", "E4001"),
        ("make x=1 x()", "E4002"),
        ("func f(a){} make g=f g()", "E4002"),
    ] {
        for args in [&[][..], &["check"][..]] {
            let out = invoke(args, &format!("show(42)\n{invalid}"));
            let err = String::from_utf8(out.stderr).unwrap();
            assert!(out.stdout.is_empty(), "{invalid}");
            assert_eq!(out.status.code(), Some(1), "{invalid}: {err}");
            assert!(err.contains(code), "{invalid}: {err}");
        }
    }
}

#[test]
fn specialization_preserves_generic_and_captured_types() {
    expect(
        r#"func id(v){return v} func twice(x){return id(x)+id(x)}
        func apply(f,x){return f(x)}
        show(apply(twice,3),apply(twice,"ha"))"#,
        "6haha\n",
    );
    expect(
        "func outer(x){func get(){return x} return get()} show(outer(5),outer(true))",
        "5true\n",
    );
    rejects(
        "func id(v){return v} make n=id(1) n=id(false)",
        "expected int",
    );
    rejects("func int pick(x){return x} pick(false)", "expected int");
    expect(
        "func int choose(x:bool){if(x){return 1}else{return 0}} show(choose(false))",
        "0\n",
    );
}

#[test]
fn check_validates_control_flow_and_specializations() {
    for source in [
        "func int f(n:int){if(n<2){return 1}else{return n*f(n-1)}} show(f(4))",
        "func int f(){for(;;){while(true){return 2}}} show(f())",
        "make a=true make b=false show(3, a && (b || !a), (a or b) and b)",
        "func outer(x){func inner(){return x} return inner()} show(outer(1),outer(true))",
        "func id(x){return x} func apply(f,x){return f(x)} show(apply(id,1),apply(id,false))",
        "for(make x=0;x<4;x=x+1){while(x<2 && x!=0){x=x+1}}",
    ] {
        let out = invoke(&["check"], source);
        assert!(
            out.status.success() && out.stdout.is_empty(),
            "{source}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

fn dump(source: &str) -> String {
    let out = invoke(&["ir"], source);
    assert!(
        out.status.success() && out.stderr.is_empty(),
        "{source}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn ir_specializes_once_per_signature_and_checks_multiplication() {
    let source = r#"func int square(n:int){return n*n}
        func identity(v){return v}
        show(square(identity(7)),identity("π"),identity(2))"#;
    let ir = dump(source);
    assert_eq!(ir, dump(source));
    assert!(ir.contains("mul.checked.i64 r0, r1"));
    let identities: Vec<_> = ir.lines().filter(|l| l.contains(" identity(")).collect();
    assert_eq!(identities.len(), 2);
    assert!(identities[0].contains(": int) -> int"));
    assert!(identities[1].contains(": String) -> String"));
    assert!(!ir.contains('?'));
    assert!(!ir.contains("49π2"));
    expect(source, "49π2\n");
}

#[test]
fn ir_exposes_lazy_edges_back_edges_and_recursive_calls() {
    let ir = dump("show(false && 1/0==0)");
    assert!(ir.contains("branch r0, bb1, bb2(r0)\nbb1:"));
    assert!(ir.contains("div.checked.i64"));
    assert!(ir.contains("jump bb2(r5)\nbb2(r6: bool):"));
    let ir=dump("func int fact(n:int){if(n<2){return 1}return n*fact(n-1)} for(make i=0;i<3;i=i+1){show(fact(i))}");
    assert_eq!(ir.matches("call @1 ").count(), 2);
    assert_eq!(ir.matches("jump bb1\n").count(), 2);
    assert!(ir.contains("add.checked.i64"));
    let out = invoke(&["ir"], "show(1) func int bad(){return false}");
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8(out.stderr).unwrap().contains("E4001"));
}

#[test]
fn return_annotations_follow_the_parameter_list() {
    expect("make health=100 public func damage(amount: int): void { health -= amount } damage(15) show(health)", "85\n");
    expect(
        "public func fact(n:int):int { if(n<2){return 1} return n*fact(n-1) } show(fact(5))",
        "120\n",
    );
    expect("make x=3 x+=(x=4) x*=3 x/=2 x%=6 show(x)", "4\n");
    rejects("func int f():int{return 1}", "duplicate return type");
    rejects("func f():void{return 1}", "expected nil");
    rejects("func f():int{}", "expected int");
    rejects("func f(){public func g(){}}", "file scope");
    rejects("public make x=1", "expected 'func'");
}

#[test]
fn annotated_bindings_and_lexical_constants() {
    expect(
        "const limit:int=3 make total:int=0 for(make i:int=0;i<limit;i+=1){total+=i} show(total)",
        "3\n",
    );
    expect(
        "const flag:bool=true const s:String=\"ok\" if(flag){show(s)}",
        "ok\n",
    );
    expect(
        "const x=1 func f(x:int):int { x+=1 return x } show(f(5),x)",
        "61\n",
    );
    rejects("make a:int=false", "expected int");
    rejects("const a:void=nil", "binding cannot have type void");
    rejects("const x=3 x+=2", "cannot assign to constant");
    rejects("const x=3 func update(){x=2}", "cannot assign to constant");
    rejects("const a=array(1)", "const requires a scalar");
}

#[test]
fn public_damage_uses_typed_capture_and_compound_assignment() {
    let source = "make health: int32 = 100
public func damage(amount: int32): void {
    health -= amount
}
damage(25)
show(health)";
    expect(source, "75\n");
    assert!(invoke(&["check"], source).status.success());
    rejects(
        "func f(x:int32):int32{return x} make x:int8=1 f(x)",
        "expected int32, got int8",
    );
    rejects("func f():int32 {return false}", "return: expected int32");
    rejects("make x:int8=10 x-=200", "out of range for int8");
    rejects("make x:uint8=-1", "out of range for uint8");
    rejects(
        "make a:uint64=18446744073709551616",
        "out of range for uint64",
    );
    rejects(
        "make a:int128=170141183460469231731687303715884105728",
        "out of range for int128",
    );
    rejects(
        "make a:uint128=340282366920938463463374607431768211456",
        "literal out of range",
    );
    rejects("make a:int8=1 make b:int16=2 show(a+b)", "cannot apply Add");
    rejects("make a:uint8=1 show(-a)", "cannot negate uint8");
    rejects("show(int32(true))", "cannot convert bool");
    rejects("show(byte(256))", "out of range for uint8");
    rejects(
        "show(1) make a:float32=99999999999999999999999999999999999999999.0",
        "out of range for float32",
    );
    rejects("make a:int32=1 make b:int=a", "expected int, got int32");
}

#[test]
fn cast_literal_checks_respect_signs_and_grouping() {
    for literal in [
        "uint8(-1.0)",
        "int8((128.0))",
        "uint8(-(2.5))",
        "int8(-(-128.0))",
    ] {
        let source = format!("show({literal})");
        let out = invoke(&["check"], &source);
        assert_eq!(out.status.code(), Some(1), "{literal}");
        assert!(String::from_utf8(out.stderr).unwrap().contains("E4006"));
    }
    expect("show(int8(-(128.0)), uint8(-(-1.0)))", "-1281\n");
}
