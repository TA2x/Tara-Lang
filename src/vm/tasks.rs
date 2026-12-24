//! A task owns its stack. Only the completion cell crosses stacks, and
//! only one handle can consume it. Keep waiters outside the cells so
//! dropping a long chain of suspended tasks never recurses in Rust.
use super::*;
use standard::host::{Job, Reply};
use std::sync::mpsc;
const MAX_WORKERS: usize = 8;
type CompletionMessage = (usize, Result<Reply, String>);

struct Workers {
    senders: Vec<mpsc::Sender<Job>>,
    pending: HashMap<usize, Stack>,
    tx: mpsc::Sender<CompletionMessage>,
    rx: mpsc::Receiver<CompletionMessage>,
}

impl Workers {
    fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            senders: Vec::new(),
            pending: HashMap::new(),
            tx,
            rx,
        }
    }

    fn submit(&mut self, job: Job, current: &mut Stack) -> Result<(), String> {
        let id = (0..MAX_WORKERS)
            .find(|i| !self.pending.contains_key(i))
            .ok_or("too many concurrent I/O operations")?;
        if id == self.senders.len() {
            let (jobs, inbox) = mpsc::channel::<Job>();
            let tx = self.tx.clone();
            std::thread::Builder::new()
                .name("tara-io".into())
                .spawn(move || {
                    while let Ok(run) = inbox.recv() {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
                            .unwrap_or_else(|_| Err("I/O worker failed".into()));
                        if tx.send((id, result)).is_err() {
                            break;
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
            self.senders.push(jobs);
        }
        self.senders[id]
            .send(job)
            .map_err(|_| "I/O worker stopped")?;
        current.suspend();
        // Replay only the service opcode to pack the result on the TVM thread.
        current.pc.ip -= 1;
        self.pending.insert(id, std::mem::take(current));
        Ok(())
    }
    fn complete(&mut self, (id, reply): CompletionMessage) -> Stack {
        let mut stack = self.pending.remove(&id).expect("pending operation");
        stack.reply = Some(Box::new(reply));
        stack
    }
}

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, VecDeque},
    rc::Rc,
    time::{Duration, Instant},
};

type Completion = Rc<RefCell<Option<Value>>>;

#[derive(Default)]
pub(super) struct Stack {
    pub reply: Option<Box<Result<Reply, String>>>,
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
    workers: Option<Box<Workers>>,
    ready: VecDeque<Stack>,
    // The producer owns the Rc until completion. Its address is stable and
    // used only for identity, never dereferenced.
    waiting: HashMap<*const RefCell<Option<Value>>, (Stack, usize)>,
    // Remaining fuel strictly decreases, so its inverse breaks ties in
    // insertion order even with a low-resolution monotonic clock.
    timers: BTreeMap<(Instant, u64), Stack>,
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

    pub fn io_full(&self) -> bool {
        self.workers
            .as_ref()
            .is_some_and(|w| w.pending.len() == MAX_WORKERS)
    }

    pub fn submit(&mut self, job: Job, current: &mut Stack, fuel: u64) -> Result<(), String> {
        let workers = self.workers.get_or_insert_with(|| Box::new(Workers::new()));
        workers.submit(job, current)?;
        *current = self.next().expect("pending I/O");
        self.deadline = fuel.saturating_sub(Self::QUANTUM);
        Ok(())
    }

    fn wake(&mut self) {
        if let Some(w) = &mut self.workers {
            while let Ok(message) = w.rx.try_recv() {
                self.ready.push_back(w.complete(message));
            }
        }
        if self.timers.is_empty() {
            return;
        }
        let now = Instant::now();
        while self
            .timers
            .first_key_value()
            .is_some_and(|((at, _), _)| *at <= now)
        {
            self.ready.push_back(self.timers.pop_first().unwrap().1);
        }
    }

    // Only park the VM thread if no task can run. Yield never waits here.
    fn next(&mut self) -> Option<Stack> {
        loop {
            self.wake();
            if let Some(next) = self.ready.pop_front() {
                return Some(next);
            }
            let wait = self
                .timers
                .first_key_value()
                .map(|((at, _), _)| at.saturating_duration_since(Instant::now()));
            if let Some(w) = self.workers.as_mut().filter(|w| !w.pending.is_empty()) {
                let message = match wait {
                    Some(duration) => w.rx.recv_timeout(duration).ok(),
                    None => w.rx.recv().ok(),
                };
                if let Some(message) = message {
                    return Some(w.complete(message));
                }
            } else {
                std::thread::sleep(wait?);
            }
        }
    }

    pub fn sleep(
        &mut self,
        current: &mut Stack,
        ms: i64,
        limits: &mut Limits,
    ) -> Result<(), String> {
        if !(0..=60_000).contains(&ms) {
            return Err("sleep expects 0 to 60000 milliseconds".into());
        }
        if ms == 0 {
            self.rotate(current, limits.fuel);
            return Ok(());
        }
        // A loop of short timers must also respect a finite execution budget.
        limits.fuel = limits
            .fuel
            .checked_sub(ms as u64 * 1000)
            .ok_or("instruction limit exceeded")?;
        let at = Instant::now() + Duration::from_millis(ms as u64);
        current.suspend();
        self.timers
            .insert((at, !limits.fuel), std::mem::take(current));
        *current = self.next().expect("a timer was just inserted");
        self.deadline = limits.fuel.saturating_sub(Self::QUANTUM);
        Ok(())
    }

    #[inline]
    pub fn tick(&mut self, current: &mut Stack, fuel: u64) {
        if fuel <= self.deadline
            && (!self.ready.is_empty()
                || !self.timers.is_empty()
                || self.workers.as_ref().is_some_and(|w| !w.pending.is_empty()))
        {
            self.rotate(current, fuel);
        }
    }

    pub fn rotate(&mut self, current: &mut Stack, fuel: u64) {
        self.wake();
        self.deadline = fuel.saturating_sub(Self::QUANTUM);
        if let Some(next) = self.ready.pop_front() {
            current.suspend();
            self.ready.push_back(std::mem::replace(current, next));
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
            let next = self.next().ok_or("no runnable task")?;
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
        if let Some(next) = self.next() {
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
