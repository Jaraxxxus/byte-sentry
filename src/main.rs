mod walk;

use byte_sentry::Database;
use std::env;
use std::fs;
use std::io::{self, Write};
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
    let mut failure = None;
    walk::walk(root, |entry| {
        if let walk::Entry::File(path, file) = entry {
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
                failure = Some(error);
                return false;
            }
            match result {
                Ok(()) => summary.scanned += 1,
                Err(error) => summary.error(&path, error),
            }
        } else if let walk::Entry::Error(path, error) = entry {
            summary.error(&path, error);
        } else {
            summary.skipped += 1;
        }
        true
    });
    if let Some(error) = failure {
        return Err(error);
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
