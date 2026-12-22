//! A task owns its stack. Only the completion cell crosses stacks, and
//! only one handle can consume it. Keep waiters outside the cells so
//! dropping a long chain of suspended tasks never recurses in Rust.
use super::*;
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    rc::Rc,
};

type Completion = Rc<RefCell<Option<Value>>>;

#[derive(Default)]
pub(super) struct Stack {
    pub pc: Frame,
    pub slots: Vec<Value>,
    pub callers: Vec<(Frame, Id, Option<Id>)>,
    completion: Option<Completion>,
}

impl Stack {
    // Bound the slack retained by sleeping stacks after a deep call.
    fn suspend(&mut self) {
        if self.slots.capacity() > 256.max(4 * self.slots.len()) {
            self.slots.shrink_to_fit();
        }
        if self.callers.capacity() > 16.max(4 * self.callers.len()) {
            self.callers.shrink_to_fit();
        }
    }
}

#[derive(Default)]
pub(super) struct Scheduler {
    ready: VecDeque<Stack>,
    // The producer owns the Rc until completion. Its address is stable and
    // used only for identity, never dereferenced.
    waiting: HashMap<*const RefCell<Option<Value>>, (Stack, usize)>,
    deadline: u64,
    // Cache at most one small, empty stack for a spawn/await loop.
    spare: Stack,
}

impl Scheduler {
    const QUANTUM: u64 = 256;

    pub fn spawn(
        &mut self,
        target: Id,
        frame: &mut [Value],
        args: &[Id],
        size: usize,
        result: Kind,
        fuel: u64,
    ) -> Value {
        let mut child = std::mem::take(&mut self.spare);
        child.slots.reserve(size);
        for &arg in args {
            child.slots.push(buffer::transfer(&mut frame[arg as usize]));
        }
        child.slots.resize(size, Value::Nil);
        let completion = child
            .completion
            .get_or_insert_with(Default::default)
            .clone();
        if self.ready.is_empty() {
            self.deadline = fuel.saturating_sub(Self::QUANTUM);
        }
        child.pc = Frame {
            function: target as usize,
            ..Frame::default()
        };
        self.ready.push_back(child);
        let Kind::Task(id) = result else {
            unreachable!("verified task handle")
        };
        Value::Task(id, completion)
    }

    #[inline]
    pub fn tick(&mut self, current: &mut Stack, fuel: u64) {
        if fuel <= self.deadline && !self.ready.is_empty() {
            self.rotate(current, fuel);
        }
    }

    pub fn rotate(&mut self, current: &mut Stack, fuel: u64) {
        if let Some(next) = self.ready.pop_front() {
            current.suspend();
            self.ready.push_back(std::mem::replace(current, next));
            self.deadline = fuel.saturating_sub(Self::QUANTUM);
        }
    }

    pub fn join(&mut self, current: &mut Stack, dst: Id, src: Id, fuel: u64) -> Result<(), String> {
        let base = current.pc.base;
        let Value::Task(_, cell) =
            std::mem::replace(&mut current.slots[base + src as usize], Value::Nil)
        else {
            unreachable!("verified task handle")
        };
        let dest = base + dst as usize;
        if let Some(result) = cell.borrow_mut().take() {
            current.slots[dest] = result;
        } else {
            let next = self.ready.pop_front().ok_or("no runnable task")?;
            current.suspend();
            let suspended = std::mem::replace(current, next);
            self.waiting.insert(Rc::as_ptr(&cell), (suspended, dest));
            self.deadline = fuel.saturating_sub(Self::QUANTUM);
        }
        Ok(())
    }

    pub fn finish(&mut self, current: &mut Stack, r: Id, fuel: u64) -> Result<bool, String> {
        if let Some(cell) = current.completion.take() {
            let result = if r == NONE {
                Value::Nil
            } else {
                std::mem::replace(&mut current.slots[r as usize], Value::Nil)
            };
            if let Some((mut parent, dest)) = self.waiting.remove(&Rc::as_ptr(&cell)) {
                parent.slots[dest] = result;
                self.ready.push_back(parent);
            } else if Rc::strong_count(&cell) > 1 {
                *cell.borrow_mut() = Some(result);
            }
            if Rc::strong_count(&cell) == 1 {
                current.completion = Some(cell);
            }
        }
        if let Some(next) = self.ready.pop_front() {
            let mut finished = std::mem::replace(current, next);
            if finished.slots.capacity() <= 256 && finished.callers.capacity() <= 16 {
                finished.slots.clear();
                self.spare = finished;
            }
            self.deadline = fuel.saturating_sub(Self::QUANTUM);
            Ok(true)
        } else if self.waiting.is_empty() {
            Ok(false)
        } else {
            Err("no runnable task".into())
        }
    }
}
