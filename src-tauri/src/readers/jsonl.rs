//! Follows a growing file with one JSON object per line, reading only what was added.

use std::{
    fs::File,
    io::{self, BufRead, BufReader, Seek, SeekFrom},
    path::Path,
};

#[derive(Debug, Default)]
pub struct Follower {
    /// Everything before this has been handled. Always the start of a line.
    offset: u64,
}

impl Follower {
    /// Calls `on_line` for every complete new line. Returns true if the file started over,
    /// in which case `on_restart` ran first.
    pub fn read_new<S>(
        &mut self,
        path: &Path,
        state: &mut S,
        on_restart: impl FnOnce(&mut S),
        mut on_line: impl FnMut(&mut S, &[u8]),
    ) -> io::Result<()> {
        let mut file = File::open(path)?;
        let length = file.metadata()?.len();
        if length < self.offset {
            self.offset = 0;
            on_restart(state);
        }
        if length == self.offset {
            return Ok(());
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut reader = BufReader::with_capacity(256 * 1024, file);
        let mut line = Vec::new();
        loop {
            line.clear();
            let read = reader.read_until(b'\n', &mut line)?;
            // The last line may still be being written. It is read again next time.
            if read == 0 || line.last() != Some(&b'\n') {
                return Ok(());
            }
            self.offset += read as u64;
            on_line(state, &line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write};

    fn read(follower: &mut Follower, path: &Path) -> Vec<String> {
        let mut lines = Vec::new();
        follower
            .read_new(
                path,
                &mut lines,
                |l| l.push("restart".into()),
                |l, line| l.push(String::from_utf8_lossy(line).trim().to_string()),
            )
            .unwrap();
        lines
    }

    #[test]
    fn reads_only_new_complete_lines_and_notices_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        fs::write(&path, "one\ntwo\nthr").unwrap();
        let mut follower = Follower::default();
        assert_eq!(read(&mut follower, &path), ["one", "two"]);
        assert!(read(&mut follower, &path).is_empty());
        fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"ee\nfour\n")
            .unwrap();
        assert_eq!(read(&mut follower, &path), ["three", "four"]);
        fs::write(&path, "new\n").unwrap();
        assert_eq!(read(&mut follower, &path), ["restart", "new"]);
    }
}
