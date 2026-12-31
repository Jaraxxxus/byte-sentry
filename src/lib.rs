mod matcher;

use matcher::{Automaton, MaskedPattern};
use std::collections::HashSet;
use std::fmt;
use std::io::{self, Read};

pub const BLOCK_SIZE: usize = 64 * 1024;

#[derive(Debug)]
pub struct DatabaseError {
    pub line: usize,
    pub message: &'static str,
}

impl fmt::Display for DatabaseError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(output, "строка {}: {}", self.line, self.message)
    }
}

impl std::error::Error for DatabaseError {}

struct Signature {
    id: String,
    len: usize,
}

pub struct Database {
    signatures: Vec<Signature>,
    automaton: Automaton,
    masked: Vec<MaskedPattern>,
}

impl Database {
    pub fn parse(source: &str) -> Result<Self, DatabaseError> {
        let mut lines = source.lines();
        if lines.next() != Some("byte-sentry-v1") {
            return Err(DatabaseError {
                line: 1,
                message: "ожидается заголовок byte-sentry-v1",
            });
        }
        let mut signatures = Vec::new();
        let mut ids = HashSet::new();
        let mut automaton = Automaton::new();
        let mut masked = Vec::new();
        for (index, line) in lines.enumerate() {
            let error = |message| DatabaseError {
                line: index + 2,
                message,
            };
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut fields = line.split_ascii_whitespace();
            let id = fields
                .next()
                .ok_or_else(|| error("ожидается идентификатор"))?;
            let hex = fields
                .next()
                .ok_or_else(|| error("ожидается hex-сигнатура"))?;
            if fields.next().is_some()
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                return Err(error("ожидается строка ID HEX"));
            }
            if !hex.len().is_multiple_of(2) {
                return Err(error("hex-сигнатура должна состоять из полных пар цифр"));
            }
            if !ids.insert(id) {
                return Err(error("повтор идентификатора"));
            }
            let pattern: Vec<_> = hex
                .as_bytes()
                .chunks_exact(2)
                .map(|pair| {
                    Some((parse_nibble(pair[0])?, parse_nibble(pair[1])?))
                })
                .collect::<Option<_>>()
                .ok_or_else(|| error("неверная hex-сигнатура"))?;

            let index = signatures.len();
            if let Some(bytes) = pattern
                .iter()
                .map(|&(hi, lo)| Some((hi? << 4) | lo?))
                .collect::<Option<Vec<_>>>()
            {
                automaton.insert(&bytes, index);
            } else {
                masked.push(MaskedPattern::new(index, &pattern));
            }
            signatures.push(Signature {
                id: id.into(),
                len: pattern.len(),
            });
        }
        if signatures.is_empty() {
            return Err(DatabaseError {
                line: 1,
                message: "база не содержит сигнатур",
            });
        }
        automaton.build();
        Ok(Self {
            signatures,
            automaton,
            masked,
        })
    }

    /// Reports every occurrence, including overlaps, in increasing end-offset order.
    /// The order of matches ending at the same byte is unspecified.
    pub fn scan<'a>(
        &'a self,
        mut input: impl Read,
        mut report: impl FnMut(&'a str, u64) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut block = [0; BLOCK_SIZE];
        let mut state = 0;
        let mut masked_states: Vec<_> = self.masked.iter().map(MaskedPattern::state).collect();
        let mut offset = 0u64;
        let mut emit = |index: usize, end: u64| {
            let signature = &self.signatures[index];
            report(&signature.id, end - signature.len as u64)
        };
        loop {
            let count = match input.read(&mut block) {
                Ok(0) => return Ok(()),
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            for &byte in &block[..count] {
                offset += 1;
                state = self.automaton.advance(state, byte);
                self.automaton.report(state, |index| emit(index, offset))?;
                for (pattern, state) in self.masked.iter().zip(&mut masked_states) {
                    if pattern.advance(state, byte) {
                        emit(pattern.index, offset)?;
                    }
                }
            }
        }
    }
}

fn parse_nibble(byte: u8) -> Option<Option<u8>> {
    if byte == b'?' {
        Some(None)
    } else {
        (byte as char).to_digit(16).map(|value| Some(value as u8))
    }
}
