//! Closure conversion over concrete IR. Definitions identify the code,
//! so only the lexical state crosses a call boundary. Siblings share a
//! binding's cell and a one-binding closure is just that cell.
use super::*;

#[derive(Default)]
pub(super) struct Captures {
    pub shapes: Vec<Vec<Kind>>,
    pub cells: BTreeMap<Place, Kind>,
    pub free: BTreeMap<usize, Vec<Place>>,
    pub handles: HashMap<usize, Kind>,
    pub declarations: HashMap<usize, Place>,
}

impl Captures {
    pub fn kind(&self, ty: Ty) -> Result<Kind, String> {
        match ty {
            Ty::Function(d) => Ok(self.handles.get(&d).copied().unwrap_or(Kind::Nil)),
            _ => kind(ty),
        }
    }
    pub fn erased(&self, ty: Ty) -> bool {
        matches!(ty,Ty::Function(d) if !self.handles.contains_key(&d))
    }
    fn shape(&mut self, base: usize, fields: Vec<Kind>) -> Result<Kind, String> {
        let index = id(base + self.shapes.len())?;
        self.shapes.push(fields);
        Ok(Kind::Object(index))
    }
    pub fn analyze(plan: &Checked, module: &Module) -> Result<Self, String> {
        let mut result = Self::default();
        let mut owner = vec![None; plan.scopes.len()];
        for f in module.values() {
            owner[f.root] = f.definition;
        }
        // Parent scopes always precede their children.
        for (i, s) in plan.scopes.iter().enumerate() {
            if let Some(p) = s.parent {
                if owner[i].is_none() {
                    owner[i] = owner[p];
                }
            }
        }
        let ty = |p: Place| plan.scopes[p.scope].slots[p.slot];
        let mut free = BTreeMap::<usize, BTreeSet<Place>>::new();
        let mut writes = BTreeSet::new();
        for f in module.values() {
            for (block, b) in f.blocks.iter().enumerate() {
                for (i, inst) in b.instructions.iter().enumerate() {
                    let p = match inst {
                        Instruction::Store(p, r) => {
                            if let Some(Instruction::Let(src, Op::Closure(d))) =
                                i.checked_sub(1).and_then(|j| b.instructions.get(j))
                            {
                                if src == r {
                                    result.declarations.insert(*d, *p);
                                }
                            }
                            if !f.bindings.contains(&(block, i)) {
                                writes.insert(*p);
                            }
                            *p
                        }
                        Instruction::Let(
                            _,
                            Op::Load(p)
                            | Op::Take(p, _)
                            | Op::Access(p)
                            | Op::Field(p, ..)
                            | Op::Update(p, ..),
                        ) => *p,
                        _ => continue,
                    };
                    let mut current = f.definition;
                    while current != owner[p.scope] {
                        let d = current.ok_or("invalid capture scope")?;
                        if !free.entry(d).or_default().insert(p) {
                            break;
                        }
                        current = owner[plan.definitions[d].parent];
                    }
                }
            }
        }
        // A reference to another stateless definition is just a code
        // identity. Propagate state to dependents with a bounded worklist.
        let mut users = HashMap::<usize, Vec<usize>>::new();
        let mut active = BTreeSet::new();
        for (&d, places) in &free {
            for &p in places {
                if let Ty::Function(other) = ty(p) {
                    users.entry(other).or_default().push(d);
                } else {
                    active.insert(d);
                }
            }
        }
        let mut queue: Vec<_> = active.iter().copied().collect();
        while let Some(d) = queue.pop() {
            for &user in users.get(&d).into_iter().flatten() {
                if active.insert(user) {
                    queue.push(user);
                }
            }
        }
        let mut shapes = HashMap::new();
        for d in active.iter().copied() {
            let def = plan.definitions[d];
            let error = |why: &str| format!("E4101: '{}' {why}", def.name);
            if def.name.contains('.') || def.name.ends_with("#init") {
                return Err(error(
                    "cannot capture outer state in a method. Use a field or parameter",
                ));
            }
            let mut fields = vec![];
            let mut places = vec![];
            for &p in &free[&d] {
                let k = match ty(p) {
                    Ty::Function(other)
                        if !active.contains(&other) || result.declarations.get(&d) == Some(&p) =>
                    {
                        continue
                    }
                    Ty::Function(other) => {
                        if writes.contains(&p) {
                            return Err(error(
                                "cannot capture a reassigned function. Pass it as a parameter",
                            ));
                        }
                        *result
                            .handles
                            .get(&other)
                            .ok_or_else(|| error("has a cyclic closure environment"))?
                    }
                    Ty::Object(t) => {
                        if writes.contains(&p) {
                            return Err(error(
                                "cannot capture a reassigned object. Update its fields instead",
                            ));
                        }
                        Kind::Object(t)
                    }
                    Ty::Record(..) | Ty::Sum(..) | Ty::Nil | Ty::Unknown => {
                        return Err(error("cannot capture this value. Pass it as a parameter"))
                    }
                    t if t.collection() => {
                        return Err(error(
                            "cannot capture an owner or a view. Pass an owned value explicitly",
                        ))
                    }
                    t => {
                        let scalar = kind(t)?;
                        let cell = if let Some(&k) = shapes.get(&scalar) {
                            k
                        } else {
                            let k = result.shape(plan.records.len(), vec![scalar])?;
                            shapes.insert(scalar, k);
                            k
                        };
                        result.cells.insert(p, cell);
                        cell
                    }
                };
                fields.push(k);
                places.push(p);
            }
            let handle = match fields.as_slice() {
                [] => return Err(error("has a cyclic closure environment")),
                [k] => *k,
                _ => result.shape(plan.records.len(), fields)?,
            };
            result.handles.insert(d, handle);
            result.free.insert(d, places);
        }
        Ok(result)
    }
}
