//! Opt-in execution counters. Normal dispatch specializes Trace to ().
use super::*;
use serde::Serialize;
use std::collections::BTreeMap;

pub(crate) trait Trace {
    fn enter(&mut self, _function: usize, _limits: &Limits) {}
    fn block(&mut self, _pc: Frame) {}
    fn op(&mut self, _pc: Frame, _code: Option<Code>) {}
}
impl Trace for () {}

#[derive(Serialize)]
pub struct FunctionProfile {
    pub id: usize,
    pub name: String,
    pub calls: u64,
    pub instructions: u64,
    pub block_entries: Vec<u64>,
}

#[derive(Serialize)]
pub struct Profile {
    pub elapsed_ns: u128,
    pub instructions: u64,
    pub fuel_used: u64,
    pub peak_frames: usize,
    pub peak_slots: usize,
    pub slot_bytes: usize,
    pub buffer_bytes_charged: usize,
    pub string_bytes_charged: usize,
    pub output_bytes_charged: usize,
    pub functions: Vec<FunctionProfile>,
    pub opcodes: BTreeMap<String, u64>,
}

pub(crate) struct Counters {
    start: Limits,
    funcs: Vec<FunctionProfile>,
    counts: [u64; 256],
    peak_frames: usize,
    peak_slots: usize,
}

impl Counters {
    pub fn new(m: &Module, start: Limits) -> Self {
        Self {
            start,
            funcs: m
                .functions
                .iter()
                .enumerate()
                .map(|(id, f)| FunctionProfile {
                    id,
                    name: f.name.clone(),
                    calls: 0,
                    instructions: 0,
                    block_entries: vec![0; f.blocks.len()],
                })
                .collect(),
            counts: [0; 256],
            peak_frames: 0,
            peak_slots: 0,
        }
    }

    pub fn finish(self, left: Limits, elapsed_ns: u128) -> Profile {
        let opcodes = self
            .counts
            .iter()
            .enumerate()
            .filter(|(_, n)| **n > 0)
            .map(|(tag, &n)| {
                let label = if tag == 255 {
                    "Terminator".into()
                } else {
                    format!("{:?}", Code::try_from(tag as u8).unwrap())
                };
                (label, n)
            })
            .collect();
        Profile {
            elapsed_ns,
            instructions: self.counts.iter().sum(),
            fuel_used: self.start.fuel - left.fuel,
            peak_frames: self.peak_frames,
            peak_slots: self.peak_slots,
            slot_bytes: std::mem::size_of::<Value>(),
            buffer_bytes_charged: self.start.buffer_bytes - left.buffer_bytes,
            string_bytes_charged: self.start.string_bytes - left.string_bytes,
            output_bytes_charged: self.start.output_bytes - left.output_bytes,
            functions: self.funcs,
            opcodes,
        }
    }
}

impl Trace for Counters {
    fn enter(&mut self, function: usize, limits: &Limits) {
        self.funcs[function].calls += 1;
        self.peak_frames = self.peak_frames.max(self.start.frames - limits.frames);
        self.peak_slots = self.peak_slots.max(self.start.slots - limits.slots);
    }
    fn block(&mut self, pc: Frame) {
        if pc.ip == 0 {
            self.funcs[pc.function].block_entries[pc.block] += 1;
        }
    }
    fn op(&mut self, pc: Frame, code: Option<Code>) {
        self.funcs[pc.function].instructions += 1;
        self.counts[code.map_or(255, Code::tag) as usize] += 1;
    }
}

impl Profile {
    pub fn report(&self, mut out: impl Write, json: bool) -> std::io::Result<()> {
        if json {
            serde_json::to_writer(&mut out, self)?;
            return writeln!(out);
        }
        writeln!(
            out,
            "TVM profile  {:.3} ms  {} instructions  {} fuel",
            self.elapsed_ns as f64 / 1e6,
            self.instructions,
            self.fuel_used
        )?;
        writeln!(
            out,
            "Peak stack  {} frames  {} slots ({} bytes of values)",
            self.peak_frames,
            self.peak_slots,
            self.peak_slots * self.slot_bytes
        )?;
        writeln!(
            out,
            "Budget charged  {} buffer bytes  {} string bytes  {} output bytes",
            self.buffer_bytes_charged, self.string_bytes_charged, self.output_bytes_charged
        )?;
        let mut hot: Vec<_> = self.functions.iter().filter(|f| f.calls > 0).collect();
        hot.sort_by_key(|f| std::cmp::Reverse(f.instructions));
        writeln!(
            out,
            "Instructions        Calls    Hottest block    Function"
        )?;
        for f in hot.into_iter().take(10) {
            let (bb, n) = f
                .block_entries
                .iter()
                .enumerate()
                .max_by_key(|(_, n)| *n)
                .unwrap();
            writeln!(
                out,
                "{:>12} {:>12}    bb{} ({})    @{} {:?}",
                f.instructions, f.calls, bb, n, f.id, f.name
            )?;
        }
        let mut ops: Vec<_> = self.opcodes.iter().collect();
        ops.sort_by_key(|(_, n)| std::cmp::Reverse(**n));
        write!(out, "Most frequent")?;
        for (op, count) in ops.into_iter().take(8) {
            write!(out, "  {op} {count}")?;
        }
        writeln!(out)
    }
}
