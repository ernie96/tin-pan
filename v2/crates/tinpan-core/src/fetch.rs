//! A file Tin Pan needs for some of its work but doesn't carry, such as the models that make stems: it's fetched once, and
//! only ever used when it's exactly the one Tin Pan was made with.

use std::io::Read;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

use reqwest::blocking::Client;
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::i18n::t;

/// How long a download may take, for a slow connection.
const WITHIN: Duration = Duration::from_secs(60 * 60);
/// How long nothing may come before the connection is given up.
const SILENT_FOR: Duration = Duration::from_secs(60);
/// How often it's asked whether to go on, while nothing comes.
const ASK_EVERY: Duration = Duration::from_millis(200);
/// How much is read at a time.
const AT_ONCE: usize = 64 * 1024;
/// How many of those wait to be taken.
const WAITING: usize = 16;

/// The file Tin Pan needs, as its address, size and SHA-256.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Needed {
    pub address: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

impl Needed {
    /// Whether it seems to be here already; `get` checks what's in it.
    pub fn is_at(&self, path: &Path) -> bool {
        std::fs::metadata(path).is_ok_and(|file| file.is_file() && file.len() == self.size)
    }

    /// What's in the file at `path`, which is fetched when it isn't there or isn't right. `progress` hears how much of it
    /// has come, from 0 to 1, and says whether to go on; None when it said not to.
    pub fn get(&self, http: &Client, path: &Path, progress: &dyn Fn(f64) -> bool) -> Result<Option<Vec<u8>>> {
        if self.is_at(path) {
            match std::fs::read(path) {
                Ok(data) if self.is_right(&data) => return Ok(Some(data)),
                Ok(_) => log::warn!("{} isn't what it should be, so it's fetched again", path.display()),
                Err(e) => log::warn!("Couldn't read {}: {e}", path.display()),
            }
        }
        let Some(data) = self.fetch(http, progress)? else { return Ok(None) };
        // It's used all the same when it can't be kept, and fetched again the next time.
        if let Err(e) = keep(path, &data) {
            log::warn!("Couldn't save {}: {e}", path.display());
        }
        Ok(Some(data))
    }

    fn fetch(&self, http: &Client, progress: &dyn Fn(f64) -> bool) -> Result<Option<Vec<u8>>> {
        let failed = |why: String| {
            log::warn!("Fetching {}: {why}", self.address);
            Error::api(t("The download didn't work. Check your internet connection and try again."))
        };
        let mut data = Vec::with_capacity(usize::try_from(self.size).unwrap_or_default());
        // Read on a thread of its own: a connection gone quiet would keep this one from hearing it should stop. That
        // thread ends by itself once nobody takes what it reads.
        let (send, coming) = mpsc::sync_channel(WAITING);
        let (http, address) = (http.clone(), self.address);
        std::thread::spawn(move || {
            if let Err(why) = read(&http, address, &send) {
                let _ = send.send(Err(why));
            }
        });
        let mut last_came = Instant::now();
        while data.len() as u64 <= self.size {
            if !progress(data.len() as f64 / self.size as f64) {
                return Ok(None);
            }
            match coming.recv_timeout(ASK_EVERY) {
                Ok(some) => {
                    data.extend(some.map_err(failed)?);
                    last_came = Instant::now();
                }
                Err(RecvTimeoutError::Timeout) if last_came.elapsed() > SILENT_FOR => return Err(failed("nothing more came".into())),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        if !self.is_right(&data) {
            return Err(failed(format!("{} bytes came, and they aren't the ones expected", data.len())));
        }
        Ok(Some(data))
    }

    fn is_right(&self, data: &[u8]) -> bool {
        hex::encode(Sha256::digest(data)) == self.sha256
    }
}

/// Reads what's at an address, bit by bit, for as long as someone takes it.
fn read(http: &Client, address: &str, send: &SyncSender<std::result::Result<Vec<u8>, String>>) -> std::result::Result<(), String> {
    let mut response = http.get(address).timeout(WITHIN).send().and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
    loop {
        let mut some = vec![0; AT_ONCE];
        let read = response.read(&mut some).map_err(|e| e.to_string())?;
        some.truncate(read);
        if read == 0 || send.send(Ok(some)).is_err() {
            return Ok(());
        }
    }
}

/// Puts a file in its place whole or not at all.
fn keep(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = path.with_extension("part");
    std::fs::write(&part, data).and_then(|()| std::fs::rename(&part, path)).inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::net::TcpListener;

    use super::*;

    const TEXT: &[u8] = b"a model";

    /// Something to fetch, served as often as `times`, and a place for it.
    fn served(name: &str, times: usize, sha256: &str) -> (Needed, std::path::PathBuf) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/model", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().take(times) {
                let mut stream = stream.unwrap();
                let _ = stream.read(&mut [0; 4096]);
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", TEXT.len());
                let _ = stream.write_all(TEXT);
            }
        });
        let folder = std::env::temp_dir().join(format!("tinpan-fetch-{name}-{}", std::process::id()));
        (Needed { address: address.leak(), size: TEXT.len() as u64, sha256: sha256.to_string().leak() }, folder.join("model.onnx"))
    }

    fn right() -> String {
        hex::encode(Sha256::digest(TEXT))
    }

    #[test]
    fn it_is_fetched_once_and_again_when_it_was_changed() {
        let (needed, path) = served("once", 2, &right());
        let http = crate::update::client();
        assert!(!needed.is_at(&path));
        assert_eq!(needed.get(&http, &path, &|_| true).unwrap().as_deref(), Some(TEXT));
        assert!(needed.is_at(&path));
        // It's here: nothing is asked for.
        assert_eq!(needed.get(&http, &path, &|_| panic!("nothing should be fetched")).unwrap().as_deref(), Some(TEXT));
        std::fs::write(&path, b"another").unwrap();
        assert_eq!(needed.get(&http, &path, &|_| true).unwrap().as_deref(), Some(TEXT));
        assert_eq!(std::fs::read(&path).unwrap(), TEXT);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn another_file_is_refused_and_not_kept() {
        let (needed, path) = served("other", 1, "00");
        assert!(needed.get(&crate::update::client(), &path, &|_| true).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn it_can_be_stopped_while_nothing_comes() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/model", listener.local_addr().unwrap()).leak();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nhalf");
            // The rest never comes.
            std::thread::sleep(Duration::from_secs(20));
        });
        let needed = Needed { address, size: 10, sha256: "00" };
        let started = Instant::now();
        let going = |part: f64| part < 0.4 || started.elapsed() < Duration::from_secs(1);
        assert!(needed.fetch(&crate::update::client(), &going).unwrap().is_none());
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn it_can_be_stopped() {
        let (needed, path) = served("stopped", 1, &right());
        assert!(needed.get(&crate::update::client(), &path, &|_| false).unwrap().is_none());
        assert!(!path.exists());
    }
}
