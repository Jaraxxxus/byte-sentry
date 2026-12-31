mod walk;

use byte_sentry::object::{ObjectName, ScanObject};
use byte_sentry::Database;
use crossbeam_channel::{bounded, Receiver, Sender};
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::thread;

#[derive(Default)]
struct Summary {
    scanned: u64,
    matches: u64,
    skipped: u64,
    errors: u64,
}

enum Event<'a> {
    Match(Arc<ObjectName>, &'a str, u64),
    Scanned,
    Skipped,
    Error(Arc<ObjectName>, io::Error),
}

fn scan_objects<'a>(
    database: &'a Database,
    objects: Receiver<ScanObject>,
    events: Sender<Event<'a>>,
) {
    for object in objects {
        let (name, input) = object.into_parts();
        let name = Arc::new(name);
        let mut disconnected = false;
        let result = database.scan(input, |id, offset| {
            disconnected = events.send(Event::Match(name.clone(), id, offset)).is_err();
            if disconnected {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            Ok(())
        });
        if disconnected {
            return;
        }
        let event = match result {
            Ok(()) => Event::Scanned,
            Err(error) => Event::Error(name, error),
        };
        if events.send(event).is_err() {
            return;
        }
    }
}

fn scan(
    database: &Database,
    root: PathBuf,
    jobs: usize,
    output: &mut impl Write,
) -> io::Result<Summary> {
    thread::scope(|scope| {
        let (object_tx, object_rx) = bounded(jobs * 2);
        let (event_tx, event_rx) = bounded(jobs * 8);
        for _ in 0..jobs {
            let objects = object_rx.clone();
            let events = event_tx.clone();
            thread::Builder::new().spawn_scoped(scope, move || {
                scan_objects(database, objects, events);
            })?;
        }
        drop(object_rx);
        thread::Builder::new().spawn_scoped(scope, move || {
            walk::walk(root, |entry| match entry {
                walk::Entry::Object(object) => object_tx.send(object).is_ok(),
                walk::Entry::Skipped => event_tx.send(Event::Skipped).is_ok(),
                walk::Entry::Error(path, error) => event_tx
                    .send(Event::Error(Arc::new(ObjectName::new(path)), error))
                    .is_ok(),
            });
        })?;

        let mut summary = Summary::default();
        for event in event_rx {
            match event {
                Event::Match(name, id, offset) => {
                    writeln!(output, "СОВПАДЕНИЕ {:?} {} {}", name, id, offset)?;
                    summary.matches += 1;
                }
                Event::Scanned => summary.scanned += 1,
                Event::Skipped => summary.skipped += 1,
                Event::Error(name, error) => {
                    summary.errors += 1;
                    eprintln!("ОШИБКА {:?} — {}", name, error);
                }
            }
        }
        Ok(summary)
    })
}

const MAX_JOBS: usize = 256;
const USAGE: &str = "Использование: byte-sentry scan [--jobs N] [--] <база.db> <файл-или-каталог>\nN: 1–256, по умолчанию 1";

fn run() -> Result<u8, Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let command = args.next();
    if matches!(
        command.as_deref().and_then(|s| s.to_str()),
        Some("-h" | "--help")
    ) && args.next().is_none()
    {
        println!("{USAGE}");
        return Ok(0);
    }
    if command.as_deref().and_then(|s| s.to_str()) != Some("scan") {
        return Err(USAGE.into());
    }
    let mut args = args.peekable();
    let jobs = if args.next_if(|arg| arg == "--jobs").is_some() {
        args.next()
            .and_then(|arg| arg.to_str()?.parse::<usize>().ok())
            .filter(|jobs| (1..=MAX_JOBS).contains(jobs))
            .ok_or("--jobs ожидает целое число от 1 до 256")?
    } else {
        1
    };
    args.next_if(|arg| arg == "--");
    let (Some(database_path), Some(root), None) = (args.next(), args.next(), args.next()) else {
        return Err(USAGE.into());
    };
    let database = Database::parse(&fs::read_to_string(database_path)?)?;
    let mut output = io::BufWriter::new(io::stdout().lock());
    let summary = scan(&database, root.into(), jobs, &mut output)?;
    writeln!(
        output,
        "Проверено: {} | Совпадений: {} | Пропущено: {} | Ошибок: {}",
        summary.scanned, summary.matches, summary.skipped, summary.errors
    )?;
    output.flush()?;
    Ok(if summary.errors > 0 || summary.skipped > 0 {
        2
    } else {
        u8::from(summary.matches > 0)
    })
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code.into(),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}
