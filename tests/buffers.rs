use tara::{execute, format::*, verify, Limits};

fn op(code: Code, a: Id, b: Id) -> Op {
    Op { code, a, b, c: 0 }
}

fn program(ops: Vec<Op>) -> Module {
    Module {
        sums: vec![],
        dispatch: vec![],
        hierarchy: vec![],
        shapes: vec![],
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

fn packed() -> Module {
    use Code::*;
    let mut m = program(vec![
        op(Const, 0, 0),
        op(NewArray, 1, 0),
        op(Push, 3, 7),
        op(BorrowMut, 6, 1),
        op(CopyBuffer, 2, 8),
        op(Show, 3, 0),
    ]);
    m.constants[0] = Value::Fixed(tara::number::Number::integer(Kind::U8, false, 255).unwrap());
    let f = &mut m.functions[0];
    f.slots[0] = Kind::U8;
    f.slots[1] = Kind::ArrayU8;
    f.slots[2] = Kind::ArrayU8;
    f.slots.push(Kind::MutSliceU8);
    f.lists.extend([vec![1, 0], vec![6]]);
    m
}

#[test]
fn packed_wire_tags_and_exact_byte_budget() {
    let mut bytes = encode(&packed()).unwrap();
    assert_eq!(bytes[6], 3);
    let verified = verify(decode(&bytes).unwrap()).unwrap();
    bytes[6] = 2;
    assert!(decode(&bytes).unwrap_err().contains("requires TBC 1.3"));
    let mut limits = Limits {
        buffer_bytes: 4,
        ..Limits::default()
    };
    let mut out = vec![];
    execute(&verified, limits, &mut out).unwrap();
    assert_eq!(out, b"[255, 255]\n");
    limits.buffer_bytes -= 1;
    assert!(execute(&verified, limits, &mut out)
        .unwrap_err()
        .contains("buffer limit"));
}

#[test]
fn verifier_keeps_element_type_and_access_mode_across_loans_and_copies() {
    for (slot, kind) in [
        (1, Kind::ArrayI8),
        (1, Kind::SliceU8),
        (2, Kind::ArrayU16),
        (6, Kind::MutSliceI8),
        (6, Kind::SliceU8),
        (6, Kind::MutSlice),
    ] {
        let mut m = packed();
        m.functions[0].slots[slot] = kind;
        assert!(verify(decode(&encode(&m).unwrap()).unwrap()).is_err());
    }
    // An empty constructor takes its type from the destination. A later
    // write must still match, even when the value has the same byte width.
    let mut m = packed();
    m.functions[0].lists[0].clear();
    m.functions[0].slots[0] = Kind::I8;
    m.constants[0] = Value::Fixed(tara::number::Number::integer(Kind::I8, false, 1).unwrap());
    assert!(verify(m).err().unwrap().contains("Push"));
}
