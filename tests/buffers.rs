use tara::{execute, format::*, verify, Limits};

fn op(code: Code, a: Id, b: Id) -> Op {
    Op { code, a, b, c: 0 }
}

fn program(ops: Vec<Op>) -> Module {
    Module {
        constants: vec![Value::Int(0), Value::Str("π".into())],
        functions: vec![Function {
            name: "entry".into(),
            arity: 0,
            result: Kind::Nil,
            slots: vec![
                Kind::Int,
                Kind::Array,
                Kind::Array,
                Kind::Nil,
                Kind::Str,
                Kind::Text,
            ],
            lists: vec![
                vec![0],
                vec![1],
                vec![2, 0],
                vec![2],
                vec![4],
                vec![5, 4],
                vec![5],
            ],
            blocks: vec![Block {
                param: NONE,
                ops,
                end: End::Return(NONE),
            }],
        }],
    }
}

#[test]
fn transfers_and_budget() {
    use Code::*;
    let module = program(vec![
        op(Const, 0, 0),
        op(NewArray, 1, 0),
        op(Take, 2, 1),
        op(Push, 3, 2),
        op(Show, 3, 0),
        op(Drop, 1, 0),
        op(Drop, 2, 0),
        op(Const, 4, 1),
        op(NewText, 5, 4),
        op(Push, 3, 5),
        op(Show, 6, 0),
    ]);
    let mut bytes = encode(&module).unwrap();
    assert_eq!(bytes[6], 1);
    let verified = verify(decode(&bytes).unwrap()).unwrap();
    bytes[6] = 0;
    assert!(decode(&bytes).is_err());
    let mut out = vec![];
    execute(&verified, Limits::default(), &mut out).unwrap();
    assert_eq!(out, "[0, 0]\nππ\n".as_bytes());
    let limits = Limits {
        buffer_bytes: 15,
        ..Limits::default()
    };
    assert!(execute(&verified, limits, &mut out)
        .unwrap_err()
        .contains("buffer limit"));
}

#[test]
fn rejects_illegal_copies_and_invalid_reads() {
    use Code::*;
    for bad in [
        op(Move, 2, 1),
        op(Take, 2, 0),
        op(Drop, 0, 0),
        op(NewText, 5, 0),
        op(Push, 3, 1),
        op(Len, 0, 99),
    ] {
        assert!(verify(program(vec![op(Const, 0, 0), op(NewArray, 1, 0), bad])).is_err());
    }
    let mut m = program(vec![
        op(Const, 0, 0),
        op(NewArray, 1, 0),
        op(Take, 2, 1),
        op(Show, 1, 0),
    ]);
    assert!(verify(decode(&encode(&m).unwrap()).unwrap())
        .err()
        .unwrap()
        .contains("use after move"));
    m.constants
        .push(Value::Owned(Box::new(Buffer::Array(vec![]))));
    assert!(encode(&m).is_err());
    assert!(verify(m).is_err());
}

#[test]
fn bytecode_cannot_forge_or_reuse_loans() {
    use Code::*;
    for (exclusive, conflict) in [
        (false, op(Drop, 1, 0)),
        (false, op(NewArray, 1, 0)),
        (false, op(Take, 2, 1)),
        (false, op(Push, 3, 8)),
        (false, op(BorrowMut, 7, 1)),
        (true, op(Borrow, 8, 1)),
        (true, op(Len, 0, 1)),
        (true, op(Show, 1, 0)),
    ] {
        let borrow = if exclusive { BorrowMut } else { Borrow };
        let mut m = program(vec![
            op(Const, 0, 0),
            op(NewArray, 1, 0),
            op(borrow, 6, 1),
            conflict,
            op(Show, 7, 0),
        ]);
        let f = &mut m.functions[0];
        f.slots.extend([
            if exclusive {
                Kind::MutSlice
            } else {
                Kind::Slice
            },
            Kind::MutSlice,
            Kind::Slice,
        ]);
        f.lists.extend([vec![6], vec![1, 0]]);
        let err = verify(decode(&encode(&m).unwrap()).unwrap()).err().unwrap();
        assert!(err.contains("invalidated"), "{err}");
        m.functions[0].blocks[0].ops.pop();
        verify(m).unwrap();
    }
}
