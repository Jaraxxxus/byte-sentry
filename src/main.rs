mod walk;

use byte_sentry::Database;
use crossbeam_channel::{bounded, Receiver, Sender};
use std::env;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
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
    Match(Arc<Path>, &'a str, u64),
    Scanned,
    Skipped,
    Error(Arc<Path>, io::Error),
}

fn scan_files<'a>(
    database: &'a Database,
    files: Receiver<(PathBuf, File)>,
    events: Sender<Event<'a>>,
) {
    for (path, file) in files {
        let path: Arc<Path> = path.into();
        let mut disconnected = false;
        let result = database.scan(file, |id, offset| {
            disconnected = events.send(Event::Match(path.clone(), id, offset)).is_err();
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
            Err(error) => Event::Error(path, error),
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
        let (file_tx, file_rx) = bounded(jobs * 2);
        let (event_tx, event_rx) = bounded(jobs * 8);
        for _ in 0..jobs {
            let files = file_rx.clone();
            let events = event_tx.clone();
            thread::Builder::new().spawn_scoped(scope, move || {
                scan_files(database, files, events);
            })?;
        }
        drop(file_rx);
        thread::Builder::new().spawn_scoped(scope, move || {
            walk::walk(root, |entry| match entry {
                walk::Entry::File(path, file) => file_tx.send((path, file)).is_ok(),
                walk::Entry::Skipped => event_tx.send(Event::Skipped).is_ok(),
                walk::Entry::Error(path, error) => {
                    event_tx.send(Event::Error(path.into(), error)).is_ok()
                }
            });
        })?;

        let mut summary = Summary::default();
        for event in event_rx {
            match event {
                Event::Match(path, id, offset) => {
                    writeln!(output, "СОВПАДЕНИЕ {:?} {} {}", path, id, offset)?;
                    summary.matches += 1;
                }
                Event::Scanned => summary.scanned += 1,
                Event::Skipped => summary.skipped += 1,
                Event::Error(path, error) => {
                    summary.errors += 1;
                    eprintln!("ОШИБКА {:?} — {}", path, error);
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
