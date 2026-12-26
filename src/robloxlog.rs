//! Follows Roblox's own log file (read only) to know how long you are in a server and when the connection drops.
use std::{fs, io::{Read, Seek, SeekFrom}, path::PathBuf, time::SystemTime};

#[derive(Default)]
pub struct RobloxLog {
    path: PathBuf,
    offset: u64,
    rest: Vec<u8>,
    joining: bool,
    pub joined: Option<u64>, // unix seconds
    pub lost: Option<u64>,
}

/// "2026-12-26T18:07:52.406Z,..." -> unix seconds
fn timestamp(line: &str) -> Option<u64> {
    let n = |from: usize, to: usize| line.get(from..to)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 1 - 719_468;
    u64::try_from(days * 86_400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?).ok()
}

impl RobloxLog {
    fn line(&mut self, line: &str) {
        if line.contains("! Joining game") {
            self.joining = true;
            self.lost = None;
        } else if line.contains("Connection accepted from") {
            (self.joining, self.joined, self.lost) = (false, timestamp(line), None);
        } else if line.contains("leaveUGCGameInternal") {
            (self.joining, self.joined, self.lost) = (false, None, None); // you left yourself
        } else if line.contains("Client:Disconnect") && !self.joining && self.joined.take().is_some() {
            self.lost = timestamp(line); // while joining it is only a switch to another server
        }
    }

    pub fn update(&mut self) {
        let Some(folder) = std::env::var_os("LOCALAPPDATA") else { return };
        let newest = fs::read_dir(PathBuf::from(folder).join("Roblox/logs")).into_iter().flatten().flatten()
            .filter(|f| f.file_name().to_string_lossy().contains("_Player_"))
            .max_by_key(|f| f.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH));
        let Some(newest) = newest.map(|f| f.path()) else { return };
        if newest != self.path {
            *self = Self { path: newest, ..Self::default() };
        }
        let mut data = Vec::new();
        let read = fs::File::open(&self.path).and_then(|mut f| {
            f.seek(SeekFrom::Start(self.offset))?;
            f.read_to_end(&mut data)
        });
        self.offset += read.unwrap_or(0) as u64;
        self.rest.extend(data);
        if let Some(end) = self.rest.iter().rposition(|&b| b == b'\n') {
            let lines: Vec<u8> = self.rest.drain(..=end).collect();
            String::from_utf8_lossy(&lines).lines().for_each(|line| self.line(line));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn after(lines: &[&str]) -> (Option<u64>, Option<u64>) {
        let mut log = RobloxLog::default();
        for (i, text) in lines.iter().enumerate() {
            log.line(&format!("2026-12-26T18:07:5{i}.406Z,1,1,6 {text}"));
        }
        (log.joined, log.lost)
    }
    const T: u64 = 1_798_308_470; // 2026-12-26T18:07:50Z

    #[test]
    fn follows_the_connection() {
        assert_eq!(timestamp("1970-01-02T00:00:01.0Z"), Some(86_401));
        assert_eq!(timestamp("garbage"), None);
        let join = ["! Joining game 'x'", "Connection accepted from 1.2.3.4"];
        assert_eq!(after(&join), (Some(T + 1), None));
        let teleport = [join[0], join[1], join[0], "Client:Disconnect", "Client:Disconnect", join[1]];
        assert_eq!(after(&teleport), (Some(T + 5), None));
        assert_eq!(after(&[join[0], join[1], "leaveUGCGameInternal", "Client:Disconnect"]), (None, None));
        assert_eq!(after(&[join[0], join[1], "Client:Disconnect", "Client:Disconnect"]), (None, Some(T + 2)));
    }
}
