use byte_sentry::Database;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Default)]
struct Summary {
    scanned: u64,
    matches: u64,
    skipped: u64,
    errors: u64,
}

impl Summary {
    fn error(&mut self, path: &Path, error: impl std::fmt::Display) {
        self.errors += 1;
        eprintln!("ОШИБКА {:?} — {}", path, error);
    }
}

fn scan(database: &Database, root: PathBuf, output: &mut impl Write) -> io::Result<Summary> {
    let mut summary = Summary::default();
    let mut pending = vec![root];
    while let Some(path) = pending.pop() {
        let kind = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata.file_type(),
            Err(error) => {
                summary.error(&path, error);
                continue;
            }
        };
        if kind.is_dir() {
            match fs::read_dir(&path) {
                Ok(entries) => {
                    for entry in entries {
                        match entry {
                            Ok(entry) => pending.push(entry.path()),
                            Err(error) => summary.error(&path, error),
                        }
                    }
                }
                Err(error) => summary.error(&path, error),
            }
        } else if kind.is_file() {
            // Refuse a final-component symlink and avoid waiting on a replaced FIFO.
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(&path)
                .and_then(|file| {
                    if file.metadata()?.is_file() {
                        Ok(file)
                    } else {
                        Err(io::Error::other("путь больше не указывает на обычный файл"))
                    }
                });
            let file = match file {
                Ok(file) => file,
                Err(error) => {
                    summary.error(&path, error);
                    continue;
                }
            };
            let mut output_error = None;
            let result = database.scan(file, |id, offset| {
                if let Err(error) = writeln!(output, "СОВПАДЕНИЕ {:?} {} {}", path, id, offset)
                {
                    let kind = error.kind();
                    output_error = Some(error);
                    return Err(kind.into());
                }
                summary.matches += 1;
                Ok(())
            });
            if let Some(error) = output_error {
                return Err(error);
            }
            match result {
                Ok(()) => summary.scanned += 1,
                Err(error) => summary.error(&path, error),
            }
        } else {
            summary.skipped += 1;
        }
    }
    Ok(summary)
}

const USAGE: &str = "Использование: byte-sentry scan <база.db> <файл-или-каталог>";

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
    let (Some(database_path), Some(root), None) = (args.next(), args.next(), args.next()) else {
        return Err(USAGE.into());
    };
    if command.as_deref().and_then(|s| s.to_str()) != Some("scan") {
        return Err(USAGE.into());
    }
    let database = Database::parse(&fs::read_to_string(database_path)?)?;
    let mut output = io::BufWriter::new(io::stdout().lock());
    let summary = scan(&database, root.into(), &mut output)?;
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
