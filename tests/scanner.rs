use byte_sentry::{Database, BLOCK_SIZE};
use std::io::{self, Read};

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
            ("b".into(), start + 1),
            ("a".into(), start + 2),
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
        "byte-sentry-v1\na ?g",
        "byte-sentry-v1\na ???",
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

#[test]
fn finds_suffixes_and_duplicate_patterns() {
    let database = Database::parse("byte-sentry-v1\nx 616261\ny 6261\nz 616261\n").unwrap();
    let mut hits = Vec::new();
    database
        .scan(&b"ababa"[..], |id, offset| {
            hits.push((id, offset));
            Ok(())
        })
        .unwrap();
    hits.sort_unstable();
    assert_eq!(
        hits,
        [("x", 0), ("x", 2), ("y", 1), ("y", 3), ("z", 0), ("z", 2)]
    );
}

#[test]
fn finds_masked_matches_across_blocks() {
    let database = Database::parse("byte-sentry-v1\na A??F??\nb ????\nc 0F\n").unwrap();
    let mut data = vec![0x11; BLOCK_SIZE - 1];
    data.extend_from_slice(&[0xAB, 0x0F, 0xA0, 0xFF, 0x00]);
    let mut hits = Vec::new();
    database
        .scan(data.as_slice(), |id, offset| {
            if id != "b" || offset >= (BLOCK_SIZE - 1) as u64 {
                hits.push((id, offset));
            }
            Ok(())
        })
        .unwrap();
    hits.sort_unstable();
    let start = (BLOCK_SIZE - 1) as u64;
    assert_eq!(
        hits,
        [
            ("a", start),
            ("a", start + 2),
            ("b", start),
            ("b", start + 1),
            ("b", start + 2),
            ("b", start + 3),
            ("c", start + 1),
        ]
    );
}

#[test]
fn finds_long_masked_patterns_with_short_reads() {
    let pattern = format!("{}A?{}", "11".repeat(63), "22".repeat(66));
    let database = Database::parse(&format!("byte-sentry-v1\na {pattern}\n")).unwrap();
    let mut bytes = vec![0x11; 64];
    bytes.push(0xAB);
    bytes.extend_from_slice(&[0x22; 66]);
    struct ShortReads<'a>(&'a [u8]);
    impl Read for ShortReads<'_> {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            let count = output.len().min(7);
            self.0.read(&mut output[..count])
        }
    }
    let mut hits = Vec::new();
    database
        .scan(ShortReads(&bytes), |id, offset| {
            hits.push((id, offset));
            Ok(())
        })
        .unwrap();
    assert_eq!(hits, [("a", 1)]);
}
