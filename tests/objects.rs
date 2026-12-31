use byte_sentry::object::{ObjectName, ScanObject};
use byte_sentry::Database;
use std::ffi::OsStr;
use std::io::Cursor;
use std::thread;

#[test]
fn scans_an_in_memory_object_on_a_worker() {
    let name = ObjectName::new("download")
        .member("archive.zip")
        .member("entry");
    let object = ScanObject::new(name.clone(), Cursor::new(b"testABCtest"));
    assert_eq!(object.name(), &name);

    let (scanned, hits) = thread::spawn(move || {
        let database = Database::parse("byte-sentry-v1\na 414243\n").unwrap();
        let (name, input) = object.into_parts();
        let mut hits = Vec::new();
        database
            .scan(input, |id, offset| {
                hits.push((id.to_owned(), offset));
                Ok(())
            })
            .unwrap();
        (name, hits)
    })
    .join()
    .unwrap();

    assert_eq!(scanned, name);
    assert_eq!(hits, [("a".to_owned(), 4)]);
}

#[test]
fn keeps_container_names_separate() {
    let parent = ObjectName::new("root.zip");
    let child = parent.member("dir/file");
    assert_eq!(child.root(), OsStr::new("root.zip"));
    assert_eq!(child.members().len(), 1);
    assert_eq!(child.members()[0].as_os_str(), OsStr::new("dir/file"));
    assert!(parent.members().is_empty());
    assert_eq!(format!("{parent:?}"), "\"root.zip\"");
    assert_eq!(format!("{child:?}"), "\"root.zip\"!\"dir/file\"");
}
