//! The daily rolling log file writer. It runs on the `tracing-appender` worker thread: every file
//! open, write and prune happens there, never on the thread that logs.

use std::fs::{self, OpenOptions, Permissions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::date::Date;
use super::spec::{Binary, FULL_LINE, FileSpec, KEEP_FILES};

/// The time source for the file date (a fake in tests).
pub trait Clock: Send + 'static {
    /// The current time.
    fn now(&self) -> SystemTime;
}

/// The system clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// An open day file: the writer, its size in bytes and whether it already ends with
/// [`FULL_LINE`].
pub(crate) struct Opened {
    pub(crate) writer: Box<dyn Write + Send>,
    pub(crate) size: u64,
    pub(crate) ends_full: bool,
}

/// Opens (or creates) one day's file with `mode`.
pub(crate) type Opener = fn(&Path, u32) -> io::Result<Opened>;

struct Day {
    date: Date,
    /// `None` with `full` false: the last open failed and the next write tries again. `None` with
    /// `full` true: a non-file is planted at the day's name, so the day's lines are dropped.
    writer: Option<Box<dyn Write + Send>>,
    size: u64,
    full: bool,
}

/// Writes each line to `<dir>/<binary>.log.<UTC date>`, opening the date's file when the date
/// changes (forward or backward), keeping the file within the cap and pruning old files.
///
/// `write` always returns `Ok(buf.len())`, so a failing disk can't stop the app. What is dropped:
/// a line whose open or write fails (the next line opens or writes again); every line after the
/// day's `log file full` line; every line of a day whose file name holds a symlink, directory or
/// other non-file.
pub struct RollingFile<C: Clock> {
    dir: PathBuf,
    binary: Binary,
    file_mode: u32,
    cap: u64,
    clock: C,
    opener: Opener,
    day: Option<Day>,
}

impl<C: Clock> RollingFile<C> {
    /// A writer for `spec`'s files. Nothing is opened until the first write.
    #[must_use]
    pub fn new(spec: &FileSpec, clock: C) -> Self {
        RollingFile {
            dir: spec.dir.clone(),
            binary: spec.binary,
            file_mode: spec.file_mode,
            cap: spec.cap_bytes,
            clock,
            opener: open_log_file,
            day: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_opener(mut self, opener: Opener) -> Self {
        self.opener = opener;
        self
    }

    fn open_day(&mut self, date: Date) -> Day {
        let mut day = Day {
            date,
            writer: None,
            size: 0,
            full: false,
        };
        self.try_open(&mut day);
        prune(&self.dir, self.binary, date);
        day
    }

    /// Opens `day`'s file. A planted non-file at its name marks the day full (its lines are
    /// dropped, G5); a failed `lstat` or open leaves `writer` empty and the day not full, so the
    /// next write tries again.
    fn try_open(&self, day: &mut Day) {
        let path = self.dir.join(file_name(self.binary, day.date));
        match fs::symlink_metadata(&path) {
            Ok(meta) if !meta.file_type().is_file() => {
                day.full = true;
                return;
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return,
        }
        if let Ok(opened) = (self.opener)(&path, self.file_mode) {
            let marker = FULL_LINE.len() as u64;
            day.full = opened.ends_full || opened.size + marker > self.cap;
            day.size = opened.size;
            day.writer = Some(opened.writer);
        }
    }
}

impl<C: Clock> Write for RollingFile<C> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let date = Date::from_system_time(self.clock.now());
        let new_day = self.day.as_ref().is_none_or(|d| d.date != date);
        if new_day {
            // Close the previous day's file before opening the next.
            self.day = None;
            self.day = Some(self.open_day(date));
        }
        let cap = self.cap;
        let Some(mut day) = self.day.take() else {
            return Ok(buf.len());
        };
        if !new_day && day.writer.is_none() && !day.full {
            // The last open failed: try again for this line.
            self.try_open(&mut day);
        }
        let day = self.day.insert(day);
        if day.full {
            return Ok(buf.len());
        }
        let Some(writer) = day.writer.as_mut() else {
            return Ok(buf.len());
        };
        let marker = FULL_LINE.len() as u64;
        let len = buf.len() as u64;
        if day.size.saturating_add(len).saturating_add(marker) <= cap {
            if writer.write_all(buf).is_ok() {
                day.size += len;
            }
        } else {
            day.full = true;
            if writer.write_all(FULL_LINE.as_bytes()).is_ok() {
                day.size += marker;
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(writer) = self.day.as_mut().and_then(|d| d.writer.as_mut()) {
            // A failed flush drops lines, like a failed write.
            let _ = writer.flush();
        }
        Ok(())
    }
}

/// `<binary>.log.<YYYY-MM-DD>`.
#[must_use]
pub fn file_name(binary: Binary, date: Date) -> String {
    format!("{}.log.{date}", binary.prefix())
}

/// The date in `name` when it is exactly `<binary>.log.<YYYY-MM-DD>` with a real date.
fn dated_name(binary: Binary, name: &str) -> Option<Date> {
    name.strip_prefix(binary.prefix())?
        .strip_prefix(".log.")
        .and_then(Date::parse_strict)
}

/// Removes this binary's oldest dated files so that `current`'s file plus the newest
/// `KEEP_FILES - 1` others remain. Only regular files (by `lstat`) named exactly
/// `<binary>.log.<YYYY-MM-DD>` with a real date are candidates; every other entry stays.
fn prune(dir: &Path, binary: Binary, current: Date) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut dated: Vec<(Date, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let date = dated_name(binary, entry.file_name().to_str()?)?;
            let path = entry.path();
            let is_file = fs::symlink_metadata(&path).ok()?.file_type().is_file();
            (is_file && date != current).then_some((date, path))
        })
        .collect();
    dated.sort_by_key(|d| std::cmp::Reverse(d.0));
    for (_, path) in dated.into_iter().skip(KEEP_FILES - 1) {
        // A failed removal leaves one more file; logging goes on.
        let _ = fs::remove_file(path);
    }
}

/// Opens `path` for appending, creating it with `mode`, and sets exactly `mode` on an existing
/// file with another one.
fn open_log_file(path: &Path, mode: u32) -> io::Result<Opened> {
    let mut file = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .mode(mode)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.file_type().is_file() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    if meta.mode() & 0o7777 != mode {
        file.set_permissions(Permissions::from_mode(mode))?;
    }
    let size = meta.len();
    let marker = FULL_LINE.len() as u64;
    let mut ends_full = false;
    if size >= marker {
        let mut tail = [0u8; FULL_LINE.len()];
        file.seek(SeekFrom::Start(size - marker))?;
        file.read_exact(&mut tail)?;
        ends_full = tail == *FULL_LINE.as_bytes();
    }
    Ok(Opened {
        writer: Box::new(file),
        size,
        ends_full,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::logging::spec::MAX_FILE_BYTES;
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, UNIX_EPOCH};

    /// A clock the test moves by hand.
    #[derive(Clone)]
    pub(crate) struct FakeClock(pub(crate) Arc<Mutex<SystemTime>>);

    impl FakeClock {
        pub(crate) fn at(date: &str) -> FakeClock {
            FakeClock(Arc::new(Mutex::new(time_of(date))))
        }
        pub(crate) fn set(&self, date: &str) {
            *self.0.lock().unwrap() = time_of(date);
        }
    }

    impl Clock for FakeClock {
        fn now(&self) -> SystemTime {
            *self.0.lock().unwrap()
        }
    }

    /// Noon UTC of `date` (`YYYY-MM-DD`).
    pub(crate) fn time_of(date: &str) -> SystemTime {
        let want = Date::parse_strict(date).unwrap();
        let days = (0..200_000u64)
            .find(|d| Date::from_unix_days(*d) == want)
            .unwrap();
        UNIX_EPOCH + Duration::from_secs(days * 86_400 + 43_200)
    }

    fn spec(dir: &Path, cap: u64) -> FileSpec {
        FileSpec {
            dir: dir.to_path_buf(),
            binary: Binary::Agent,
            dir_mode: 0o700,
            file_mode: 0o600,
            dir_owner: None,
            cap_bytes: cap,
        }
    }

    fn names(dir: &Path) -> BTreeSet<String> {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    fn read(dir: &Path, name: &str) -> String {
        fs::read_to_string(dir.join(name)).unwrap()
    }

    /// `days` consecutive dates ending the day before `2026-11-25`, oldest first.
    fn dates_before(days: u64) -> Vec<String> {
        let today = (0..200_000u64)
            .find(|d| Date::from_unix_days(*d).to_string() == "2026-11-25")
            .unwrap();
        (1..=days)
            .rev()
            .map(|n| Date::from_unix_days(today - n).to_string())
            .collect()
    }

    #[test]
    fn new_utc_date_opens_new_file() {
        let tmp = tempfile::tempdir().unwrap();
        let clock = FakeClock::at("2026-11-24");
        let mut w = RollingFile::new(&spec(tmp.path(), MAX_FILE_BYTES), clock.clone());
        w.write_all(b"one\n").unwrap();
        clock.set("2026-11-25");
        w.write_all(b"two\n").unwrap();
        w.flush().unwrap();
        assert_eq!(read(tmp.path(), "agent.log.2026-11-24"), "one\n");
        assert_eq!(read(tmp.path(), "agent.log.2026-11-25"), "two\n");
        let mode = fs::metadata(tmp.path().join("agent.log.2026-11-25"))
            .unwrap()
            .mode();
        assert_eq!(mode & 0o7777, 0o600);
    }

    #[test]
    fn prune_keeps_seven_dated_files_and_every_planted_file() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let old = dates_before(9);
        for d in &old {
            fs::write(dir.join(format!("agent.log.{d}")), d).unwrap();
        }
        let planted_files = [
            "important.txt",
            "agent.log.notadate",
            "agent.log.2026-02-30",
            "agent.log.2026-1-01",
            "agent.log.2026-01-01.gz",
            "xagent.log.2026-01-01",
            "helper.log.2026-01-01",
            "agent.log.",
            "agent.log",
        ];
        for p in planted_files {
            fs::write(dir.join(p), format!("planted {p}")).unwrap();
        }
        fs::create_dir(dir.join("agent.log.2026-01-02")).unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("victim"), b"victim").unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("victim"),
            dir.join("agent.log.2026-01-03"),
        )
        .unwrap();

        let mut w = RollingFile::new(&spec(dir, MAX_FILE_BYTES), FakeClock::at("2026-11-25"));
        w.write_all(b"today\n").unwrap();

        let got = names(dir);
        let mut want: BTreeSet<String> =
            old[3..].iter().map(|d| format!("agent.log.{d}")).collect();
        want.insert("agent.log.2026-11-25".into());
        for p in planted_files {
            want.insert(p.into());
        }
        want.insert("agent.log.2026-01-02".into());
        want.insert("agent.log.2026-01-03".into());
        assert_eq!(got, want);
        for p in planted_files {
            assert_eq!(read(dir, p), format!("planted {p}"));
        }
        assert_eq!(fs::read(outside.path().join("victim")).unwrap(), b"victim");
        assert!(dir.join("agent.log.2026-01-02").is_dir());
    }

    #[test]
    fn eighth_file_removes_only_the_oldest() {
        let tmp = tempfile::tempdir().unwrap();
        let old = dates_before(7);
        for d in &old {
            fs::write(tmp.path().join(format!("agent.log.{d}")), d).unwrap();
        }
        let mut w = RollingFile::new(
            &spec(tmp.path(), MAX_FILE_BYTES),
            FakeClock::at("2026-11-25"),
        );
        w.write_all(b"x\n").unwrap();
        let got = names(tmp.path());
        assert_eq!(got.len(), 7);
        assert!(!got.contains(&format!("agent.log.{}", old[0])));
        for d in &old[1..] {
            assert!(got.contains(&format!("agent.log.{d}")), "{d}");
        }
        assert!(got.contains("agent.log.2026-11-25"));
    }

    #[test]
    fn cap_boundary_writes_full_line_once() {
        let tmp = tempfile::tempdir().unwrap();
        let clock = FakeClock::at("2026-11-25");
        let mut w = RollingFile::new(&spec(tmp.path(), 100), clock.clone());
        let fits = vec![b'a'; 100 - 14 - 1];
        w.write_all(&[fits.as_slice(), b"\n"].concat()).unwrap();
        let path = tmp.path().join("agent.log.2026-11-25");
        assert_eq!(
            fs::metadata(&path).unwrap().len(),
            86,
            "line up to cap-14 is written"
        );
        w.write_all(b"b\n").unwrap();
        let text = read(tmp.path(), "agent.log.2026-11-25");
        assert!(text.ends_with("a\nlog file full\n"), "{text:?}");
        assert_eq!(text.len(), 100);
        for _ in 0..3 {
            w.write_all(b"c\n").unwrap();
        }
        assert_eq!(fs::metadata(&path).unwrap().len(), 100);
        assert_eq!(text.matches("log file full").count(), 1);
        clock.set("2026-11-26");
        w.write_all(b"next day\n").unwrap();
        assert_eq!(read(tmp.path(), "agent.log.2026-11-26"), "next day\n");
    }

    #[test]
    fn one_byte_under_the_boundary_still_fits() {
        let tmp = tempfile::tempdir().unwrap();
        let mut w = RollingFile::new(&spec(tmp.path(), 100), FakeClock::at("2026-11-25"));
        w.write_all(&[b'a'; 85]).unwrap();
        w.write_all(b"z").unwrap();
        assert_eq!(read(tmp.path(), "agent.log.2026-11-25").len(), 86);
        w.write_all(b"z").unwrap();
        let text = read(tmp.path(), "agent.log.2026-11-25");
        assert!(text.ends_with("zlog file full\n"), "{text:?}");
        assert_eq!(text.len(), 100);
    }

    #[test]
    fn reopening_a_full_file_writes_no_second_marker() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("agent.log.2026-11-25");
        let body = format!("{}\n{FULL_LINE}", "a".repeat(100 - 28 - 1));
        fs::write(&path, &body).unwrap();
        assert_eq!(body.len(), 100 - 14);
        let mut w = RollingFile::new(&spec(tmp.path(), 100), FakeClock::at("2026-11-25"));
        w.write_all(b"b\n").unwrap();
        w.flush().unwrap();
        let text = read(tmp.path(), "agent.log.2026-11-25");
        assert_eq!(text, body);
        assert_eq!(text.matches("log file full").count(), 1);
    }

    #[test]
    fn reopening_a_file_with_no_room_for_the_marker_writes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("agent.log.2026-11-25");
        let body = "a".repeat(90);
        fs::write(&path, &body).unwrap();
        let mut w = RollingFile::new(&spec(tmp.path(), 100), FakeClock::at("2026-11-25"));
        w.write_all(b"b\n").unwrap();
        assert_eq!(read(tmp.path(), "agent.log.2026-11-25"), body);
    }

    #[test]
    fn line_larger_than_cap_is_replaced_by_full_line() {
        let tmp = tempfile::tempdir().unwrap();
        let mut w = RollingFile::new(&spec(tmp.path(), 100), FakeClock::at("2026-11-25"));
        w.write_all(&[b'L'; 200]).unwrap();
        w.write_all(b"s\n").unwrap();
        assert_eq!(read(tmp.path(), "agent.log.2026-11-25"), FULL_LINE);
    }

    #[test]
    fn clock_backwards_appends_to_that_dates_file() {
        let tmp = tempfile::tempdir().unwrap();
        let clock = FakeClock::at("2026-11-24");
        let mut w = RollingFile::new(&spec(tmp.path(), MAX_FILE_BYTES), clock.clone());
        w.write_all(b"d1-a\n").unwrap();
        clock.set("2026-11-25");
        w.write_all(b"d2\n").unwrap();
        clock.set("2026-11-24");
        w.write_all(b"d1-b\n").unwrap();
        w.flush().unwrap();
        assert_eq!(read(tmp.path(), "agent.log.2026-11-24"), "d1-a\nd1-b\n");
        assert_eq!(read(tmp.path(), "agent.log.2026-11-25"), "d2\n");
    }

    #[test]
    fn clock_backwards_past_seven_newer_files_keeps_the_current_one() {
        let tmp = tempfile::tempdir().unwrap();
        for d in dates_before(7) {
            fs::write(tmp.path().join(format!("agent.log.{d}")), &d).unwrap();
        }
        let mut w = RollingFile::new(
            &spec(tmp.path(), MAX_FILE_BYTES),
            FakeClock::at("2020-01-01"),
        );
        w.write_all(b"past\n").unwrap();
        let got = names(tmp.path());
        assert_eq!(got.len(), 7);
        assert_eq!(read(tmp.path(), "agent.log.2020-01-01"), "past\n");
    }

    #[test]
    fn planted_symlink_or_dir_at_todays_name_is_not_written() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("target");
        fs::write(&target, b"target bytes").unwrap();
        std::os::unix::fs::symlink(&target, tmp.path().join("agent.log.2026-11-25")).unwrap();
        fs::create_dir(tmp.path().join("agent.log.2026-11-26")).unwrap();
        let clock = FakeClock::at("2026-11-25");
        let mut w = RollingFile::new(&spec(tmp.path(), MAX_FILE_BYTES), clock.clone());
        for _ in 0..3 {
            w.write_all(b"line\n").unwrap();
        }
        clock.set("2026-11-26");
        for _ in 0..3 {
            w.write_all(b"line\n").unwrap();
        }
        w.flush().unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"target bytes");
        assert_eq!(
            fs::read_dir(tmp.path().join("agent.log.2026-11-26"))
                .unwrap()
                .count(),
            0
        );
        assert_eq!(names(tmp.path()).len(), 2, "no new file");
    }

    struct Failing;
    impl Write for Failing {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::from(io::ErrorKind::StorageFull))
        }
        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::from(io::ErrorKind::StorageFull))
        }
    }

    #[allow(clippy::unnecessary_wraps, reason = "must match the Opener signature")]
    fn failing_opener(_: &Path, _: u32) -> io::Result<Opened> {
        Ok(Opened {
            writer: Box::new(Failing),
            size: 0,
            ends_full: false,
        })
    }

    fn refusing_opener(_: &Path, _: u32) -> io::Result<Opened> {
        Err(io::Error::from(io::ErrorKind::PermissionDenied))
    }

    /// Fails the first open in the test process, then opens the real file.
    fn fails_once_opener(path: &Path, mode: u32) -> io::Result<Opened> {
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            return Err(io::Error::from(io::ErrorKind::StorageFull));
        }
        open_log_file(path, mode)
    }

    #[test]
    fn failed_open_drops_only_that_line_and_the_next_write_opens_again() {
        let tmp = tempfile::tempdir().unwrap();
        let mut w = RollingFile::new(
            &spec(tmp.path(), MAX_FILE_BYTES),
            FakeClock::at("2026-11-25"),
        )
        .with_opener(fails_once_opener);
        w.write_all(b"first\n").unwrap();
        assert!(!tmp.path().join("agent.log.2026-11-25").exists());
        w.write_all(b"second\n").unwrap();
        w.write_all(b"third\n").unwrap();
        w.flush().unwrap();
        assert_eq!(read(tmp.path(), "agent.log.2026-11-25"), "second\nthird\n");
    }

    #[test]
    fn failed_open_at_the_utc_roll_drops_only_that_line() {
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        fn fails_second_open(path: &Path, mode: u32) -> io::Result<Opened> {
            if CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 1 {
                return Err(io::Error::from(io::ErrorKind::StorageFull));
            }
            open_log_file(path, mode)
        }
        let tmp = tempfile::tempdir().unwrap();
        let clock = FakeClock::at("2026-11-24");
        let mut w = RollingFile::new(&spec(tmp.path(), MAX_FILE_BYTES), clock.clone())
            .with_opener(fails_second_open);
        w.write_all(b"d1\n").unwrap();
        clock.set("2026-11-25");
        w.write_all(b"lost\n").unwrap();
        w.write_all(b"d2\n").unwrap();
        w.flush().unwrap();
        assert_eq!(read(tmp.path(), "agent.log.2026-11-24"), "d1\n");
        assert_eq!(read(tmp.path(), "agent.log.2026-11-25"), "d2\n");
    }

    #[test]
    fn unwritable_dir_fixed_before_the_next_line_gets_that_line() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("logs");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, Permissions::from_mode(0o500)).unwrap();
        let mut w = RollingFile::new(&spec(&dir, MAX_FILE_BYTES), FakeClock::at("2026-11-25"));
        w.write_all(b"first\n").unwrap();
        fs::set_permissions(&dir, Permissions::from_mode(0o700)).unwrap();
        w.write_all(b"second\n").unwrap();
        w.flush().unwrap();
        let text = read(&dir, "agent.log.2026-11-25");
        assert!(text.ends_with("second\n"), "{text:?}");
    }

    /// Fails its first write, then appends to the real file.
    struct FailsFirstWrite {
        file: fs::File,
        failed: bool,
    }

    impl Write for FailsFirstWrite {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if !self.failed {
                self.failed = true;
                return Err(io::Error::from(io::ErrorKind::StorageFull));
            }
            self.file.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.file.flush()
        }
    }

    fn fails_first_write_opener(path: &Path, mode: u32) -> io::Result<Opened> {
        let file = OpenOptions::new()
            .append(true)
            .create(true)
            .mode(mode)
            .open(path)?;
        Ok(Opened {
            writer: Box::new(FailsFirstWrite {
                file,
                failed: false,
            }),
            size: 0,
            ends_full: false,
        })
    }

    #[test]
    fn write_error_mid_day_drops_only_that_line() {
        let tmp = tempfile::tempdir().unwrap();
        let mut w = RollingFile::new(
            &spec(tmp.path(), MAX_FILE_BYTES),
            FakeClock::at("2026-11-25"),
        )
        .with_opener(fails_first_write_opener);
        w.write_all(b"lost\n").unwrap();
        w.write_all(b"kept\n").unwrap();
        w.flush().unwrap();
        assert_eq!(read(tmp.path(), "agent.log.2026-11-25"), "kept\n");
    }

    #[test]
    fn write_errors_are_swallowed() {
        let tmp = tempfile::tempdir().unwrap();
        for opener in [failing_opener as Opener, refusing_opener] {
            let mut w = RollingFile::new(
                &spec(tmp.path(), MAX_FILE_BYTES),
                FakeClock::at("2026-11-25"),
            )
            .with_opener(opener);
            assert_eq!(w.write(b"line\n").unwrap(), 5);
            assert_eq!(w.write(b"again\n").unwrap(), 6);
            w.flush().unwrap();
        }
    }

    #[test]
    fn existing_file_with_wider_mode_is_narrowed() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("agent.log.2026-11-25");
        fs::write(&path, b"old\n").unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o666)).unwrap();
        let mut w = RollingFile::new(
            &spec(tmp.path(), MAX_FILE_BYTES),
            FakeClock::at("2026-11-25"),
        );
        w.write_all(b"new\n").unwrap();
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o7777, 0o600);
        assert_eq!(read(tmp.path(), "agent.log.2026-11-25"), "old\nnew\n");
    }
}
