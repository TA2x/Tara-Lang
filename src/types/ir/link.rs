//! Trim compiled projects after checking all declarations, including unused
//! functions. Follow dispatch targets as well as direct calls. Type and shape
//! IDs remain stable. Compact the other pools in their original order.
use tara::{
    format::{Code, Id, NONE},
    verify, Verified,
};

struct Live(Vec<Id>);

impl Live {
    fn new(len: usize) -> Self {
        Self(vec![NONE; len])
    }

    fn mark(&mut self, index: Id) -> bool {
        std::mem::replace(&mut self.0[index as usize], 0) == NONE
    }

    fn compact<T>(&mut self, pool: &mut Vec<T>) {
        let mut next = 0;
        let mut indices = self.0.iter_mut();
        pool.retain(|_| {
            let id = indices.next().unwrap();
            if *id == NONE {
                return false;
            }
            *id = next;
            next += 1;
            true
        });
    }

    fn remap(&self, index: &mut Id) {
        *index = self.0[*index as usize];
    }
}

pub(super) fn trim(verified: Verified) -> Result<Verified, String> {
    let module = verified.module();
    let mut functions = Live::new(module.functions.len());
    let mut dispatch = Live::new(module.dispatch.len());
    let mut constants = Live::new(module.constants.len());
    let mut pending = vec![0];
    functions.mark(0);
    while let Some(index) = pending.pop() {
        let mut enqueue = |target| {
            if functions.mark(target) {
                pending.push(target)
            }
        };
        for op in module.functions[index as usize]
            .blocks
            .iter()
            .flat_map(|b| &b.ops)
        {
            match op.code {
                Code::Spawn | Code::Call | Code::Invoke => enqueue(op.b),
                Code::Dispatch if dispatch.mark(op.b) => {
                    for &(_, target) in &module.dispatch[op.b as usize].targets {
                        enqueue(target);
                    }
                }
                Code::Native => {
                    constants.mark(op.b);
                    constants.mark(op.c);
                }
                Code::Const => {
                    constants.mark(op.b);
                }
                _ => {}
            }
        }
    }
    if !functions.0.contains(&NONE) {
        return Ok(verified);
    }
    let mut module = verified.into_module();
    functions.compact(&mut module.functions);
    constants.compact(&mut module.constants);
    dispatch.compact(&mut module.dispatch);
    for table in &mut module.dispatch {
        for (_, target) in &mut table.targets {
            functions.remap(target);
        }
    }
    for op in module
        .functions
        .iter_mut()
        .flat_map(|f| &mut f.blocks)
        .flat_map(|b| &mut b.ops)
    {
        match op.code {
            Code::Spawn | Code::Call | Code::Invoke => functions.remap(&mut op.b),
            Code::Dispatch => dispatch.remap(&mut op.b),
            Code::Native => {
                constants.remap(&mut op.b);
                constants.remap(&mut op.c);
            }
            Code::Const => constants.remap(&mut op.b),
            _ => {}
        }
    }
    verify(module)
}
