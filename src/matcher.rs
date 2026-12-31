use std::collections::{HashMap, VecDeque};
use std::io;

#[derive(Default)]
struct Node {
    edges: HashMap<u8, usize>,
    failure: usize,
    output: Option<usize>,
    matches: Vec<usize>,
}

pub(crate) struct Automaton {
    nodes: Vec<Node>,
}

impl Automaton {
    pub(crate) fn new() -> Self {
        Self {
            nodes: vec![Node::default()],
        }
    }

    pub(crate) fn insert(&mut self, bytes: &[u8], index: usize) {
        let mut state = 0;
        for &byte in bytes {
            state = match self.nodes[state].edges.get(&byte) {
                Some(&next) => next,
                None => {
                    let next = self.nodes.len();
                    self.nodes.push(Node::default());
                    self.nodes[state].edges.insert(byte, next);
                    next
                }
            };
        }
        self.nodes[state].matches.push(index);
    }

    pub(crate) fn build(&mut self) {
        let mut queue: VecDeque<_> = self.nodes[0].edges.values().copied().collect();
        while let Some(state) = queue.pop_front() {
            let edges: Vec<_> = self.nodes[state]
                .edges
                .iter()
                .map(|(&byte, &next)| (byte, next))
                .collect();
            for (byte, next) in edges {
                let failure = self.advance(self.nodes[state].failure, byte);
                self.nodes[next].failure = failure;
                self.nodes[next].output = if self.nodes[failure].matches.is_empty() {
                    self.nodes[failure].output
                } else {
                    Some(failure)
                };
                queue.push_back(next);
            }
        }
    }

    pub(crate) fn advance(&self, mut state: usize, byte: u8) -> usize {
        loop {
            if let Some(&next) = self.nodes[state].edges.get(&byte) {
                return next;
            }
            if state == 0 {
                return 0;
            }
            state = self.nodes[state].failure;
        }
    }

    pub(crate) fn report(
        &self,
        state: usize,
        mut emit: impl FnMut(usize) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut next = Some(state);
        while let Some(state) = next {
            for &index in &self.nodes[state].matches {
                emit(index)?;
            }
            next = self.nodes[state].output;
        }
        Ok(())
    }
}

#[derive(Default)]
struct WordMasks {
    high: [u64; 16],
    low: [u64; 16],
}

// Shift-And over arbitrarily long patterns, with one mask per nibble value.
pub(crate) struct MaskedPattern {
    pub(crate) index: usize,
    words: Vec<WordMasks>,
    last_bit: u64,
}

impl MaskedPattern {
    pub(crate) fn new(index: usize, pattern: &[(Option<u8>, Option<u8>)]) -> Self {
        let mut words = Vec::with_capacity(pattern.len().div_ceil(64));
        for chunk in pattern.chunks(64) {
            let mut masks = WordMasks::default();
            for (pos, &(high, low)) in chunk.iter().enumerate() {
                let bit = 1u64 << pos;
                for value in 0..16u8 {
                    if high.is_none_or(|nibble| nibble == value) {
                        masks.high[value as usize] |= bit;
                    }
                    if low.is_none_or(|nibble| nibble == value) {
                        masks.low[value as usize] |= bit;
                    }
                }
            }
            words.push(masks);
        }
        Self {
            index,
            words,
            last_bit: 1u64 << ((pattern.len() - 1) % 64),
        }
    }

    pub(crate) fn state(&self) -> Vec<u64> {
        vec![0; self.words.len()]
    }

    pub(crate) fn advance(&self, state: &mut [u64], byte: u8) -> bool {
        let mut carry = 1;
        for (word, masks) in state.iter_mut().zip(&self.words) {
            let shifted = (*word << 1) | carry;
            carry = *word >> 63;
            *word = shifted & masks.high[(byte >> 4) as usize] & masks.low[(byte & 15) as usize];
        }
        state[state.len() - 1] & self.last_bit != 0
    }
}
