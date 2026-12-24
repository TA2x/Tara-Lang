//! First ahead-of-time backend. Only verified, compiler-produced programs
//! reach this emitter. Generated identifiers are numeric and independent of
//! all source names. No imports, adapters or Tara files are loaded at runtime.
use std::{fmt::Write, fs, path::Path, process::Command};
use tara::{format::*, Limits, Verified};

type Result<T> = std::result::Result<T, String>;

fn ty(kind: Kind) -> Result<&'static str> {
    Ok(match kind {
        Kind::Int => "i64",
        Kind::Bool => "bool",
        Kind::Char => "char",
        Kind::Float => "f64",
        Kind::Str => "&'static str",
        // A fused range may leave a cleanup-only array slot. Any real array
        // construction or access is rejected by the instruction selector.
        Kind::Nil | Kind::Array => "()",
        _ => return Err(format!("unsupported native type {kind:?}")),
    })
}

// Keep the generated program within a small, statically bounded call stack.
// Compute longest paths once and stop before recursing down a long chain.
fn depth(m: &Module, id: usize, left: usize, memo: &mut [Option<usize>]) -> Result<usize> {
    if left == 0 {
        return Err("native calls require an acyclic call graph of depth at most 64".into());
    }
    if let Some(depth) = memo[id] {
        return Ok(depth);
    }
    let mut n = 1;
    for op in m.functions[id].blocks.iter().flat_map(|b| &b.ops) {
        if op.code == Code::Call {
            n = n.max(1 + depth(m, op.b as usize, left - 1, memo)?);
        }
    }
    if n > 64 {
        return Err("native call depth exceeds 64".into());
    }
    memo[id] = Some(n);
    Ok(n)
}

fn edge(out: &mut String, f: &Function, e: Edge) {
    if e.value != NONE {
        let dst = f.blocks[e.target as usize].param;
        writeln!(out, "r{dst}=r{};", e.value).unwrap();
    }
    writeln!(out, "block={};", e.target).unwrap();
}

fn op(out: &mut String, m: &Module, f: &Function, op: Op) -> Result<()> {
    use Code::*;
    let Op { code, a, b, c } = op;
    let args = |id: Id| &f.lists[id as usize];
    let extra = match code {
        Call => m.functions[b as usize].slots.len(),
        Show => args(a).len(),
        SumRange => args(b).len(),
        _ => 0,
    };
    writeln!(out, "rt.charge({});", extra + 1).unwrap();
    let expr = match code {
        Const => match &m.constants[b as usize] {
            Value::Int(n) => format!("{n}i64"),
            Value::Bool(v) => v.to_string(),
            Value::Char(ch) => format!("'{}'", ch.escape_default()),
            Value::Float(v) => format!("f64::from_bits({})", v.to_bits()),
            Value::Str(s) => format!("\"{}\"", s.escape_default()),
            Value::Nil => "()".into(),
            _ => return Err("unsupported native literal".into()),
        },
        Move => format!("r{b}"),
        Not => format!("!r{b}"),
        NegI => format!("rt.checked(r{b}.checked_neg())"),
        NegF => format!("-r{b}"),
        ToFloat => format!("r{b} as f64"),
        AddI | SubI | MulI | DivI | RemI => {
            let method = match code {
                AddI => "add",
                SubI => "sub",
                MulI => "mul",
                DivI => "div",
                _ => "rem",
            };
            if matches!(code, DivI | RemI) {
                let error = if code == DivI {
                    "integer division by zero"
                } else {
                    "modulo by zero"
                };
                writeln!(out, "if r{c}==0 {{rt.trap({error:?})}}").unwrap();
            }
            format!("rt.checked(r{b}.checked_{method}(r{c}))")
        }
        Eq | Ne if f.slots[b as usize] != f.slots[c as usize] => (code == Ne).to_string(),
        Eq | Ne | LtI | LeI | GtI | GeI | LtF | LeF | GtF | GeF | AddF | SubF | MulF | DivF
        | RemF => {
            let operator = match code {
                Eq => "==",
                Ne => "!=",
                LtI | LtF => "<",
                LeI | LeF => "<=",
                GtI | GtF => ">",
                GeI | GeF => ">=",
                AddF => "+",
                SubF => "-",
                MulF => "*",
                DivF => "/",
                _ => "%",
            };
            if matches!(code, DivF | RemF) {
                let error = if code == DivF {
                    "float division by zero"
                } else {
                    "modulo by zero"
                };
                writeln!(out, "if r{c}==0.0 {{rt.trap({error:?})}}").unwrap();
            }
            format!("r{b} {operator} r{c}")
        }
        Call => {
            let mut call = format!("f{b}(rt");
            for r in args(c) {
                write!(call, ",r{r}").unwrap();
            }
            call.push(')');
            call
        }
        Show => {
            for &r in args(a) {
                if f.slots[r as usize] == Kind::Nil {
                    out.push_str("rt.part(\"nil\");\n");
                } else {
                    writeln!(out, "rt.part(r{r});").unwrap();
                }
            }
            out.push_str("rt.newline();\n");
            return Ok(());
        }
        SumRange => match args(b).as_slice() {
            [end] => format!("rt.range_sum(0,r{end})"),
            [start, end] => format!("rt.range_sum(r{start},r{end})"),
            _ => unreachable!("verified range sum"),
        },
        Drop if f.slots[a as usize] == Kind::Array => return Ok(()),
        _ => return Err(format!("unsupported native instruction {code:?}")),
    };
    writeln!(out, "r{a}={expr};").unwrap();
    Ok(())
}

fn emit(program: &Verified) -> Result<String> {
    let m = program.module();
    let mut memo = vec![None; m.functions.len()];
    let mut out = String::from(include_str!("aot/runtime.rs"));
    for (id, f) in m.functions.iter().enumerate() {
        depth(m, id, 64, &mut memo)?;
        if f.slots.len() > 256 || f.arity > 64 {
            return Err("native functions support 256 slots and 64 arguments".into());
        }
        write!(out, "fn f{id}(rt:&mut Runtime").unwrap();
        for (r, &kind) in f.slots[..f.arity as usize].iter().enumerate() {
            write!(out, ",mut r{r}:{}", ty(kind)?).unwrap();
        }
        writeln!(out, ")->{} {{", ty(f.result)?).unwrap();
        for (r, &kind) in f.slots.iter().enumerate().skip(f.arity as usize) {
            writeln!(out, "let mut r{r}:{}=Default::default();", ty(kind)?).unwrap();
        }
        out.push_str("let mut block=0usize;\nloop {match block {\n");
        for (bb, block) in f.blocks.iter().enumerate() {
            writeln!(out, "{bb}=>{{").unwrap();
            for (i, &instruction) in block.ops.iter().enumerate() {
                op(&mut out, m, f, instruction)
                    .map_err(|e| format!("function {id} block {bb} instruction {i}: {e}"))?;
                if out.len() > 8 * 1024 * 1024 {
                    return Err("native output exceeds 8 MiB".into());
                }
            }
            out.push_str("rt.charge(1);\n");
            match block.end {
                End::Return(NONE) => out.push_str("return ();\n"),
                End::Return(r) => writeln!(out, "return r{r};").unwrap(),
                End::Jump(e) => edge(&mut out, f, e),
                End::Branch(r, y, n) => {
                    writeln!(out, "if r{r} {{").unwrap();
                    edge(&mut out, f, y);
                    out.push_str("} else {\n");
                    edge(&mut out, f, n);
                    out.push_str("}\n");
                }
            }
            out.push_str("}\n");
        }
        out.push_str("_=>unreachable!(),\n}}}\n");
    }
    let limits = Limits::default();
    writeln!(
        out,
        r#"fn main(){{
    let mut rt=Runtime{{
        fuel:{}, remaining:{}, line:String::new(),
        output:std::io::BufWriter::new(std::io::stdout().lock())
    }};
    f0(&mut rt);
    if rt.output.flush().is_err(){{rt.trap("output error")}}
}}"#,
        limits.fuel, limits.output_bytes
    )
    .unwrap();
    Ok(out)
}

pub fn build(program: &Verified, dest: &Path) -> Result<()> {
    let source =
        emit(program).map_err(|e| format!("{e}. Use Tara build for portable TVM execution"))?;
    if dest.try_exists().map_err(|e| e.to_string())? {
        return Err(format!(
            "{} already exists. Choose another name with -o",
            dest.display()
        ));
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let tmp = tempfile::tempdir_in(parent).map_err(|e| e.to_string())?;
    let input = tmp.path().join("program.rs");
    let output = tmp
        .path()
        .join(format!("program{}", std::env::consts::EXE_SUFFIX));
    fs::write(&input, source).map_err(|e| e.to_string())?;
    let result = Command::new("rustc")
        .args([
            "--edition=2021",
            "--crate-name",
            "tara_program",
            "-C",
            "opt-level=3",
            "-C",
            "panic=abort",
            "-C",
            "strip=symbols",
        ])
        .arg(&input)
        .arg("-o")
        .arg(&output)
        .output()
        .map_err(|e| format!("cannot start rustc. Install stable Rust and check PATH ({e})"))?;
    if !result.status.success() {
        return Err(format!(
            "rustc failed: {}",
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    // Atomic no-clobber publication. Temporary and final files share a volume.
    fs::hard_link(output, dest).map_err(|e| format!("{}: {e}", dest.display()))
}
