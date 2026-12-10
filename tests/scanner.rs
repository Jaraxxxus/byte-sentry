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
