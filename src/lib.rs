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
    bytes: Vec<u8>,
    prefix: Vec<usize>,
}

pub struct Database {
    signatures: Vec<Signature>,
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
            if hex.len() % 2 != 0 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(error("hex-сигнатура должна состоять из полных пар цифр"));
            }
            if !ids.insert(id) {
                return Err(error("повтор идентификатора"));
            }
            let bytes: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|start| u8::from_str_radix(&hex[start..start + 2], 16))
                .collect::<Result<_, _>>()
                .map_err(|_| error("неверная hex-сигнатура"))?;

            // prefix[i] stores the longest proper prefix that ends at i.
            let mut prefix = vec![0; bytes.len()];
            let mut matched = 0;
            for index in 1..bytes.len() {
                while matched > 0 && bytes[index] != bytes[matched] {
                    matched = prefix[matched - 1];
                }
                if bytes[index] == bytes[matched] {
                    matched += 1;
                }
                prefix[index] = matched;
            }
            signatures.push(Signature {
                id: id.into(),
                bytes,
                prefix,
            });
        }
        if signatures.is_empty() {
            return Err(DatabaseError {
                line: 1,
                message: "база не содержит сигнатур",
            });
        }
        Ok(Self { signatures })
    }

    /// Reports each occurrence, including overlapping ones, with a zero-based offset.
    pub fn scan<'a>(
        &'a self,
        mut input: impl Read,
        mut report: impl FnMut(&'a str, u64) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut block = [0; BLOCK_SIZE];
        let mut states = vec![0; self.signatures.len()];
        let mut offset = 0;
        loop {
            let count = match input.read(&mut block) {
                Ok(0) => return Ok(()),
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            for (signature, matched) in self.signatures.iter().zip(&mut states) {
                for (index, &byte) in block[..count].iter().enumerate() {
                    while *matched > 0 && byte != signature.bytes[*matched] {
                        *matched = signature.prefix[*matched - 1];
                    }
                    if byte == signature.bytes[*matched] {
                        *matched += 1;
                    }
                    if *matched == signature.bytes.len() {
                        report(&signature.id, offset + index as u64 + 1 - *matched as u64)?;
                        *matched = signature.prefix[*matched - 1];
                    }
                }
            }
            offset += count as u64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_overlaps_and_binary_matches_across_blocks() {
        let database = Database::parse("byte-sentry-v1\na 006100\nb 6100\n").unwrap();
        let mut data = vec![b'x'; BLOCK_SIZE - 1];
        data.extend_from_slice(b"\0a\0a\0");
        let mut hits = Vec::new();
        database
            .scan(data.as_slice(), |id, offset| {
                hits.push((id.to_owned(), offset));
                Ok(())
            })
            .unwrap();
        let start = (BLOCK_SIZE - 1) as u64;
        assert_eq!(
            hits,
            [
                ("a".into(), start),
                ("a".into(), start + 2),
                ("b".into(), start + 1),
                ("b".into(), start + 3)
            ]
        );
    }

    #[test]
    fn rejects_invalid_databases() {
        for source in [
            "",
            "byte-sentry-v1",
            "byte-sentry-v1\na",
            "byte-sentry-v1\na 0",
            "byte-sentry-v1\na gg",
            "byte-sentry-v1\na 00\na ff",
        ] {
            assert!(Database::parse(source).is_err(), "{source:?}");
        }
    }

    #[test]
    fn distinguishes_no_match_from_read_error() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("read failed"))
            }
        }
        let database = Database::parse("byte-sentry-v1\na 0001\n").unwrap();
        let no_hit = |_: &str, _: u64| panic!("unexpected match");
        assert!(database.scan(&b"abc"[..], no_hit).is_ok());
        assert!(database.scan(Broken, no_hit).is_err());
    }
}
