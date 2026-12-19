//! Where a `read` run writes its readings.
//!
//! Stdout and `-o FILE` are open before the first reading. A bare `-o` names
//! its file after the meter, the mode and the moment the run started — the
//! same name [`dmm-gui`'s Export… opens on](dmm_shared::export::default_name)
//! — so it cannot be created until a reading has arrived, and the header waits
//! in memory until then. A `--marked-only` run waits the same way, on every
//! destination, for its first marked reading: one that marks nothing writes
//! nothing, and leaves a FILE that is there as it was.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use dmm_shared::export::Rows;

/// How many names a self-named file may step through before giving up:
/// itself, then `-2` up to `-99`. The name has second resolution, so this is
/// a run started every second for a minute and a half.
const MOST_SAME_NAME: u32 = 99;

/// What `-o` asked for.
pub(crate) enum Destination {
    /// No `-o`: the readings go to stdout.
    Stdout,
    /// `-o FILE`.
    Path(PathBuf),
    /// `-o` with no file name: the run names the file itself, with the
    /// extension of the format it writes.
    Auto { extension: &'static str },
}

/// The stream a run writes through.
pub(crate) struct Writer {
    sink: Sink,
    /// Set for a bare `-o` only.
    auto: Option<Auto>,
    /// The reader at the other end of a pipe went away, as `head` does once
    /// it has its lines: what is written from then on goes nowhere.
    reader_gone: bool,
}

enum Sink {
    Open(Box<dyn Write>),
    /// Nothing opened before the first reading written: the header waits
    /// here, for the destination to open then.
    Waiting(Vec<u8>, Later),
}

/// What a waiting sink opens at the first reading written.
enum Later {
    Stdout,
    Path(PathBuf),
    /// A bare `-o`, named after that reading.
    Auto,
}

/// A file the run names itself.
struct Auto {
    /// The meter, and the extension of the format being written.
    meter: String,
    extension: &'static str,
    /// Whether the file holds the marked readings only, which its name says.
    rows: Rows,
    /// What the first reading settled, once one has arrived.
    named: Option<Named>,
}

/// Where a finished run's readings ended up.
pub(crate) enum Wrote {
    /// Stdout, or the file named on the command line: the user typed it, so
    /// there is nothing to tell them.
    AsAsked,
    /// The file the run named itself.
    Named(PathBuf),
    /// No reading was written: a bare `-o` whose run never got one, which
    /// had nothing to name a file after, or a `--marked-only` run that
    /// marked none. No file was created and nothing reached stdout.
    Nothing,
}

struct Named {
    path: PathBuf,
    start: SystemTime,
    /// The mode `path` carries: `None` when the run opened on a word the
    /// meter shows instead of a reading, which names no mode.
    in_name: Option<String>,
    /// The mode of the first reading, and whether every reading since has
    /// stayed in it — a run that crossed a function switch is no one mode's,
    /// so the name loses that segment when the run ends.
    mode: Option<String>,
    one_mode: bool,
}

impl Named {
    /// The mode the finished file should be named after.
    fn final_mode(&self) -> Option<&str> {
        self.mode.as_deref().filter(|_| self.one_mode)
    }
}

impl Writer {
    /// Open the stream. `meter` names the meter the readings come from, for a
    /// file the run has to name itself. With [`Rows::Marked`] nothing opens
    /// until the first reading written.
    pub(crate) fn new(destination: Destination, meter: &str, rows: Rows) -> io::Result<Self> {
        let wait = rows == Rows::Marked;
        let (sink, auto) = match destination {
            Destination::Stdout if !wait => (Sink::Open(Box::new(io::stdout().lock())), None),
            Destination::Stdout => (Sink::Waiting(Vec::new(), Later::Stdout), None),
            Destination::Path(path) if !wait => (Sink::Open(Box::new(create(&path)?)), None),
            Destination::Path(path) => {
                check_writable(&path)?;
                (Sink::Waiting(Vec::new(), Later::Path(path)), None)
            }
            Destination::Auto { extension } => {
                if wait {
                    // The name waits for a marked reading; whether this
                    // folder takes a file is known now.
                    let now = SystemTime::now();
                    let name = dmm_shared::export::default_name(meter, None, now, extension, rows);
                    check_writable(Path::new(&name))?;
                }
                (
                    Sink::Waiting(Vec::new(), Later::Auto),
                    Some(Auto {
                        meter: meter.to_string(),
                        extension,
                        rows,
                        named: None,
                    }),
                )
            }
        };
        Ok(Self {
            sink,
            auto,
            reader_gone: false,
        })
    }

    /// Whether the reader of a pipe this run writes into has gone away, so
    /// the run can stop as if it had been asked to.
    pub(crate) fn reader_gone(&self) -> bool {
        self.reader_gone
    }

    /// `result`, or nothing wrong once the pipe's reader went away.
    fn unless_reader_gone<T>(&mut self, result: io::Result<T>, gone: T) -> io::Result<T> {
        match result {
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => {
                self.reader_gone = true;
                Ok(gone)
            }
            other => other,
        }
    }

    /// Take in a reading before it is written: the first one opens what
    /// waited for it, naming a bare `-o`'s file, and a later one in another
    /// mode drops the mode from that name.
    ///
    /// `mode` is `None` for a word the meter shows instead of a reading
    /// ("Auto" with the probes lifted): its mode is that word, not a
    /// function switch, so it neither names the file nor unnames it — as the
    /// GUI's export leaves it out of the name it picks.
    pub(crate) fn saw(&mut self, mode: Option<&str>, at: SystemTime) -> io::Result<()> {
        let opening = match &mut self.sink {
            Sink::Waiting(pending, Later::Stdout) => Some((std::mem::take(pending), None)),
            Sink::Waiting(pending, Later::Path(path)) => {
                Some((std::mem::take(pending), Some(path.clone())))
            }
            _ => None,
        };
        if let Some((pending, path)) = opening {
            let (open, wrote): (Box<dyn Write>, io::Result<()>) = match path {
                None => {
                    let mut out = io::stdout().lock();
                    let wrote = out.write_all(&pending);
                    (Box::new(out), wrote)
                }
                Some(path) => {
                    let mut file = create(&path)?;
                    let wrote = file.write_all(&pending).map_err(|e| at_path(&path, e));
                    (Box::new(file), wrote)
                }
            };
            self.sink = Sink::Open(open);
            return self.unless_reader_gone(wrote, ());
        }
        let Some(auto) = &mut self.auto else {
            return Ok(());
        };
        let Some(named) = &mut auto.named else {
            let (path, file) = create_new(&PathBuf::from(dmm_shared::export::default_name(
                &auto.meter,
                mode,
                at,
                auto.extension,
                auto.rows,
            )))?;
            let mut file = BufWriter::new(file);
            if let Sink::Waiting(pending, _) = &self.sink {
                file.write_all(pending).map_err(|e| at_path(&path, e))?;
            }
            self.sink = Sink::Open(Box::new(file));
            auto.named = Some(Named {
                path,
                start: at,
                in_name: mode.map(str::to_string),
                mode: mode.map(str::to_string),
                one_mode: true,
            });
            return Ok(());
        };
        let Some(mode) = mode else {
            return Ok(());
        };
        match &named.mode {
            Some(first) => named.one_mode &= first == mode,
            None => named.mode = Some(mode.to_string()),
        }
        Ok(())
    }

    /// Close the run and say where the readings ended up.
    pub(crate) fn finish(self) -> io::Result<Wrote> {
        let Self {
            sink,
            auto,
            reader_gone,
        } = self;
        let waiting = matches!(sink, Sink::Waiting(..));
        // Closed before the rename below: Windows refuses to rename a file
        // that is still open.
        if let Sink::Open(mut open) = sink {
            if !reader_gone {
                open.flush()?;
            }
            drop(open);
        }
        let Some(auto) = auto else {
            return Ok(if waiting {
                Wrote::Nothing
            } else {
                Wrote::AsAsked
            });
        };
        let Auto {
            meter,
            extension,
            rows,
            named: Some(named),
        } = auto
        else {
            return Ok(Wrote::Nothing);
        };
        let mode = named.final_mode();
        if mode == named.in_name.as_deref() {
            return Ok(Wrote::Named(named.path));
        }
        let target = PathBuf::from(dmm_shared::export::default_name(
            &meter,
            mode,
            named.start,
            extension,
            rows,
        ));
        // The name is taken before the rename, not just tested: `fs::rename`
        // replaces whatever is at the target, and a run started in the same
        // second as this one is what would be there.
        let (renamed, _) = create_new(&target)?;
        std::fs::rename(&named.path, &renamed).map_err(|e| at_path(&renamed, e))?;
        Ok(Wrote::Named(renamed))
    }
}

impl Write for Writer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.reader_gone {
            return Ok(buf.len());
        }
        let wrote = match &mut self.sink {
            Sink::Open(open) => open.write(buf),
            Sink::Waiting(pending, _) => pending.write(buf),
        };
        self.unless_reader_gone(wrote, buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.reader_gone {
            return Ok(());
        }
        let flushed = match &mut self.sink {
            Sink::Open(open) => open.flush(),
            // Nothing to flush to yet: it opens at the first reading written.
            Sink::Waiting(..) => Ok(()),
        };
        self.unless_reader_gone(flushed, ())
    }
}

fn create(path: &Path) -> io::Result<BufWriter<File>> {
    File::create(path)
        .map(BufWriter::new)
        .map_err(|e| at_path(path, e))
}

/// Create a file the run named itself, stepping aside rather than writing
/// over one that is there: the name has second resolution, so two runs
/// started in the same second ask for it, and the second would truncate the
/// first's readings away. An `-o FILE` the user typed still overwrites — they
/// named that file.
pub(crate) fn create_new(path: &Path) -> io::Result<(PathBuf, File)> {
    for n in 1..=MOST_SAME_NAME {
        let candidate = if n == 1 {
            path.to_path_buf()
        } else {
            beside(path, n)
        };
        match File::options()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(at_path(&candidate, e)),
        }
    }
    Err(at_path(
        path,
        io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!(
                "this and the {} names beside it are taken",
                MOST_SAME_NAME - 1
            ),
        ),
    ))
}

/// The `n`th name to try once `path` is taken: `…-2.csv`, then `…-3.csv`.
fn beside(path: &Path, n: u32) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    match path.extension() {
        Some(extension) => {
            path.with_file_name(format!("{stem}-{n}.{}", extension.to_string_lossy()))
        }
        None => path.with_file_name(format!("{stem}-{n}")),
    }
}

/// Refuse an output file the run could not write, before a `--marked-only` run
/// starts: the file itself opens at the first marked reading, which may be
/// hours in. A file that is not there is created and removed again, as a run
/// that marks nothing writes nothing; `create_new` follows no symlink, so a
/// dangling one is neither replaced nor given an empty target. A regular
/// file that is there is opened for writing, without truncating, and left
/// as it was. Anything else (a pipe, a device, a dangling symlink) is not
/// probed: opening a pipe would hand its reader an end of file.
fn check_writable(path: &Path) -> io::Result<()> {
    use std::fs::{self, OpenOptions};
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(_) => return fs::remove_file(path).map_err(|e| at_path(path, e)),
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(at_path(path, e)),
        Err(_) => {}
    }
    match fs::metadata(path) {
        Ok(meta) if meta.is_dir() => Err(at_path(
            path,
            io::Error::new(io::ErrorKind::IsADirectory, "is a folder"),
        )),
        Ok(meta) if meta.is_file() => OpenOptions::new()
            .write(true)
            .open(path)
            .map(drop)
            .map_err(|e| at_path(path, e)),
        _ => Ok(()),
    }
}

/// Name the file in an io failure: "permission denied" on its own says
/// nothing about which file the run could not write.
pub(crate) fn at_path(path: &Path, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Once the name and the 98 beside it are taken, a self-named file gives
    /// up, naming the one the run asked for.
    #[test]
    fn a_self_named_file_gives_up_once_every_name_beside_it_is_taken() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.csv");
        File::create(&path).unwrap();
        for n in 2..=MOST_SAME_NAME {
            File::create(beside(&path, n)).unwrap();
        }
        let e = create_new(&path).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(
            e.to_string(),
            format!(
                "{}: this and the 98 names beside it are taken",
                path.display()
            )
        );
    }

    /// A self-named file that can't be created for any other reason fails at
    /// once, naming it, instead of stepping through the names beside it.
    #[test]
    fn a_self_named_file_that_cannot_be_created_fails_at_once() {
        let dir = tempfile::tempdir().unwrap();
        // A file where its folder should be: refused even to root.
        let parent = dir.path().join("not-a-folder");
        File::create(&parent).unwrap();
        let path = parent.join("x.csv");
        let e = create_new(&path).unwrap_err();
        assert_ne!(e.kind(), io::ErrorKind::AlreadyExists);
        let message = e.to_string();
        assert!(
            message.starts_with(&format!("{}: ", path.display())),
            "{message}"
        );
        assert!(!message.contains("taken"), "{message}");
    }

    /// A bare `-o` is named after its first reading, so a run that never gets
    /// one has no file to report — the caller says so rather than leaving the
    /// user looking for a path the reference promised.
    ///
    /// The file cases are exercised end to end in `tests/replay.rs`: a
    /// self-named file lands in the working directory, which a test process
    /// of its own is the only way to pin down.
    #[test]
    fn a_run_with_no_reading_names_no_file() {
        let writer = Writer::new(Destination::Auto { extension: "csv" }, "UT61E+", Rows::All)
            .expect("the writer opens");
        assert!(
            matches!(writer.finish().expect("the run closes"), Wrote::Nothing),
            "a bare -o that saw nothing wrote nothing"
        );

        // Stdout and a file the user named are theirs to know about.
        let writer =
            Writer::new(Destination::Stdout, "UT61E+", Rows::All).expect("the writer opens");
        assert!(matches!(
            writer.finish().expect("the run closes"),
            Wrote::AsAsked
        ));
    }

    /// A `--marked-only` run that marks nothing writes nothing anywhere: no
    /// header on stdout, and a FILE named on the command line, there or
    /// not, stays as it was.
    #[test]
    fn a_marked_only_run_with_nothing_marked_opens_nothing() {
        let mut writer =
            Writer::new(Destination::Stdout, "UT61E+", Rows::Marked).expect("the writer opens");
        writer
            .write_all(b"timestamp,mode\n")
            .expect("the header waits");
        assert!(matches!(
            writer.finish().expect("the run closes"),
            Wrote::Nothing
        ));

        let dir = tempfile::tempdir().expect("a temporary folder");
        let missing = dir.path().join("marked.csv");
        let writer = Writer::new(Destination::Path(missing.clone()), "UT61E+", Rows::Marked)
            .expect("the writer opens");
        assert!(matches!(
            writer.finish().expect("the run closes"),
            Wrote::Nothing
        ));
        assert!(!missing.exists(), "no file was created");

        let there = dir.path().join("there.csv");
        std::fs::write(&there, "earlier run\n").expect("a file to keep");
        let mut writer = Writer::new(Destination::Path(there.clone()), "UT61E+", Rows::Marked)
            .expect("the writer opens");
        writer
            .write_all(b"timestamp,mode\n")
            .expect("the header waits");
        writer.finish().expect("the run closes");
        assert_eq!(std::fs::read_to_string(&there).unwrap(), "earlier run\n");
    }

    /// The first marked reading opens a FILE named on the command line, with
    /// the header that waited ahead of its row.
    #[test]
    fn a_marked_only_file_opens_at_its_first_marked_reading() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let path = dir.path().join("marked.csv");
        let mut writer = Writer::new(Destination::Path(path.clone()), "UT61E+", Rows::Marked)
            .expect("the writer opens");
        writer.write_all(b"header\n").expect("the header waits");
        assert!(!path.exists());
        writer
            .saw(Some("DC V"), SystemTime::now())
            .expect("the file opens");
        writer.write_all(b"row\n").expect("the row is written");
        assert!(matches!(
            writer.finish().expect("the run closes"),
            Wrote::AsAsked
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "header\nrow\n");
    }

    /// A folder that is not there fails before the run, not at the first
    /// marked reading hours later.
    #[test]
    fn a_marked_only_file_in_a_missing_folder_is_refused_at_once() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let path = dir.path().join("no-such-folder").join("marked.csv");
        assert!(Writer::new(Destination::Path(path), "UT61E+", Rows::Marked).is_err());
    }

    /// A FILE that is a folder is refused up front too, and a FILE that is
    /// not there yet is checked without being left behind.
    #[test]
    fn a_marked_only_file_that_cannot_be_written_is_refused_at_once() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        assert!(Writer::new(Destination::Path(dir.path().into()), "UT61E+", Rows::Marked).is_err());
        let fresh = dir.path().join("marked.csv");
        Writer::new(Destination::Path(fresh.clone()), "UT61E+", Rows::Marked)
            .expect("a file the run can write");
        assert!(!fresh.exists(), "the check left no empty file");
    }

    /// A symlink to a file not there yet stays a symlink, and its target
    /// is not created by the check.
    #[cfg(unix)]
    #[test]
    fn a_marked_only_check_leaves_a_dangling_symlink_alone() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let target = dir.path().join("target.csv");
        let link = dir.path().join("link.csv");
        std::os::unix::fs::symlink(&target, &link).expect("a symlink");
        Writer::new(Destination::Path(link.clone()), "UT61E+", Rows::Marked)
            .expect("the run may write through the link later");
        assert!(link.symlink_metadata().expect("the link").is_symlink());
        assert!(!target.exists(), "the check created no target");
    }

    /// A pipe whose reader has gone away, as `head` closes its end.
    struct ClosedPipe;

    impl Write for ClosedPipe {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }

    /// The reader going away is the end of the run, not a failure: the
    /// writer says so and takes the rest without error, and the run still
    /// closes.
    #[test]
    fn a_closed_pipe_ends_the_run_without_an_error() {
        let mut writer = Writer {
            sink: Sink::Open(Box::new(ClosedPipe)),
            auto: None,
            reader_gone: false,
        };
        assert!(!writer.reader_gone());
        writer.write_all(b"1.6109 V\n").expect("no error");
        assert!(writer.reader_gone());
        writer.write_all(b"1.6110 V\n").expect("still none");
        writer.flush().expect("nor on a flush");
        assert!(matches!(writer.finish().expect("closes"), Wrote::AsAsked));
    }

    /// Any other write error is still one.
    #[test]
    fn a_full_disk_is_still_an_error() {
        struct Full;
        impl Write for Full {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::StorageFull.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut writer = Writer {
            sink: Sink::Open(Box::new(Full)),
            auto: None,
            reader_gone: false,
        };
        assert!(writer.write_all(b"1.6109 V\n").is_err());
        assert!(!writer.reader_gone());
    }

    /// A writer whose file is already named after `in_name`, without
    /// touching the disk.
    fn named(in_name: Option<&str>) -> Writer {
        Writer {
            reader_gone: false,
            sink: Sink::Waiting(Vec::new(), Later::Auto),
            auto: Some(Auto {
                meter: "UT61E+".to_string(),
                extension: "csv",
                rows: Rows::All,
                named: Some(Named {
                    path: PathBuf::from("unused.csv"),
                    start: SystemTime::now(),
                    in_name: in_name.map(str::to_string),
                    mode: in_name.map(str::to_string),
                    one_mode: true,
                }),
            }),
        }
    }

    fn final_mode(writer: &Writer) -> Option<&str> {
        writer.auto.as_ref()?.named.as_ref()?.final_mode()
    }

    /// A word the meter shows instead of a reading ("Auto" with the probes
    /// lifted) is no function switch: the file keeps the mode either side.
    #[test]
    fn a_no_reading_keeps_the_mode_in_the_name() {
        let mut writer = named(Some("DC V"));
        let at = SystemTime::now();
        writer.saw(None, at).expect("no disk access");
        writer.saw(Some("DC V"), at).expect("no disk access");
        assert_eq!(final_mode(&writer), Some("DC V"));
        writer.saw(Some("AC V"), at).expect("no disk access");
        assert_eq!(final_mode(&writer), None);
    }

    /// A run that opened on a word takes its mode from the first reading.
    #[test]
    fn a_run_opened_on_a_no_reading_takes_the_first_readings_mode() {
        let mut writer = named(None);
        let at = SystemTime::now();
        assert_eq!(final_mode(&writer), None);
        writer.saw(Some("DC V"), at).expect("no disk access");
        writer.saw(None, at).expect("no disk access");
        assert_eq!(final_mode(&writer), Some("DC V"));
    }

    /// The names a taken one steps aside to, in order.
    #[test]
    fn a_taken_name_steps_aside_by_number() {
        assert_eq!(
            beside(Path::new("measurements-UT61E+-2026-09-15_14-30-05.csv"), 2),
            Path::new("measurements-UT61E+-2026-09-15_14-30-05-2.csv")
        );
        // A name with no extension keeps its shape too.
        assert_eq!(beside(Path::new("readings"), 3), Path::new("readings-3"));
    }
}
