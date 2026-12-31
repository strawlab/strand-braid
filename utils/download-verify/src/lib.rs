// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::HashMap,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

use sha2::Digest;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum DlError {
    #[error("ureq error for url: {url}")]
    UreqError { source: ureq::Error, url: String },
    #[error("IO error")]
    IOError(#[from] std::io::Error),
    #[error("Hash mismatch (expected: {expected}, found: {found}")]
    HashMismatch { expected: String, found: String },
    #[error("Hex decode error")]
    HexDecodeError(#[from] hex::FromHexError),
    #[error("Multiple hashes for the same url and destination")]
    MultipleHashes,
}

const CHUNK_SIZE: usize = 8192;
pub enum Hash {
    Sha256(String),
}

impl Hash {
    fn as_string(&self) -> &String {
        match self {
            Hash::Sha256(sum) => sum,
        }
    }
}

type CurrentDownloads = Arc<Mutex<HashMap<(String, PathBuf), (String, Arc<Mutex<()>>)>>>;

static CURRENT_DOWNLOADS: LazyLock<CurrentDownloads> = LazyLock::new(Default::default);

/// Download a file to disk if necessary and validate it.
///
/// If multiple threads try to download the same url to the same destination,
/// they will be serialized. This prevents collision of multiple threads writing
/// to the same file at the same time. Also, this allows the second thread to
/// simply read the file after the first thread has downloaded and validated it,
/// rather than downloading it again.
///
/// The same holds for multiple processes, such as two test runs started at
/// the same time, or the tests of one crate under a runner which gives each
/// test a process of its own. They are serialized by a lock on `<dest>.lock`,
/// an empty file which is removed once `dest` is in place. It stays after a
/// download that failed.
///
/// The current implementation does not turn the destination into an absolute
/// path, so it is possible that two threads could specify the same destination
/// with different relative paths and thus both download the same file. However,
/// this is unlikely in practice. This problem is less trivial to solve than
/// perhaps expected because [std::fs::canonicalize] requires that the path
/// already exists, but creating files temporarily can easily lead to a race
/// condition.
pub fn download_verify<P: AsRef<Path>>(url: &str, dest: P, hash: &Hash) -> Result<(), DlError> {
    let dest = dest.as_ref().to_path_buf();
    // We use a global hashmap to track currently active downloads. The key is
    // the url and destination, and the value is the hash and a mutex. The mutex
    // is used to serialize the download and consequently to avoid a second
    // download.
    let key = (url.to_string(), dest.clone());
    let (stored_hash, file_mutex) = {
        let mut guard = CURRENT_DOWNLOADS.lock().unwrap();
        guard
            .entry(key.clone())
            .or_insert_with(|| (hash.as_string().clone(), Arc::new(Mutex::new(()))))
            .clone()
    };

    if hash.as_string() != &stored_hash {
        // The caller specified a different hash for the same url and
        // destination. This is likely a bug in the caller, so we return an
        // error rather than silently ignoring the second hash.
        return Err(DlError::MultipleHashes);
    }

    {
        // In this scope we acquire the mutex on the download.
        let _file_guard = file_mutex.lock().unwrap();

        if dest.exists() {
            validate_file(&dest, hash)?;
        } else {
            if let Some(dest_dir) = dest.parent() {
                // create the dir, if it does not already exist.
                std::fs::create_dir_all(dest_dir)?;
            }
            // The mutex serializes the threads of this process. This lock
            // serializes processes: all but the first wait here while the
            // first downloads, and then find the file in place.
            let lock_path = lock_path(&dest);
            let lock = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .open(&lock_path)?;
            // Not every filesystem can lock. Then processes are not
            // serialized, as they were not before there was a lock.
            let _ = lock.lock();
            if dest.exists() {
                validate_file(&dest, hash)?;
            } else {
                download(url, &dest, hash)?;
            }
            // Removing the lock file lets a process which already has it open
            // lock a file that is no longer at `lock_path`, beside a process
            // which locks a new one. Both find `dest` in place, which is the
            // only time the lock file is removed, so neither downloads. This
            // is why the lock file stays if the download failed.
            let _ = std::fs::remove_file(&lock_path);
        }
    }

    {
        let mut guard = CURRENT_DOWNLOADS.lock().unwrap();
        // There is a small chance that due to a race condition another thread
        // deleted this entry already, but this is not a problem.
        guard.remove(&key)
    };

    Ok(())
}

/// The file which is locked while `dest` is downloaded: `dest` with `.lock`
/// appended.
fn lock_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_os_string();
    name.push(".lock");
    PathBuf::from(name)
}

/// Validate the file at `dest`, reading it chunk-by-chunk.
fn validate_file(dest: &Path, hash: &Hash) -> Result<(), DlError> {
    let mut hasher = sha2::Sha256::new();
    let mut rdr = std::fs::File::open(dest)?;
    loop {
        let mut chunk = [0u8; CHUNK_SIZE];
        let n = rdr.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        let slice = &chunk[..n];
        hasher.update(slice);
    }
    validate(hasher.finalize().as_slice(), hash)
}

/// Download `url` to `dest`, which appears only if the checksum is right.
fn download(url: &str, dest: &Path, hash: &Hash) -> Result<(), DlError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(std::time::Duration::from_secs(10))) // max 10 seconds
        .build()
        .into();
    let response = agent.get(url).call().map_err(|source| DlError::UreqError {
        source,
        url: url.into(),
    })?;

    let mut rdr = response.into_body().into_reader();
    // Download to a file beside the destination, which is deleted again unless
    // the checksum turns out right. Only then is it moved to `dest`, so `dest`
    // is never a partial or wrong file, whatever interrupts this.
    let (mut fd, pending) = pending_file::PendingFile::create(dest)?;
    let mut hasher = sha2::Sha256::new();
    // Read the response chunk-by-chunk and save to disk at the same time, so
    // that we don't have to hold the entire file in memory. Compute the
    // checksum along the way.
    loop {
        let mut chunk = [0u8; CHUNK_SIZE];
        let n = rdr.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        let slice = &chunk[..n];
        hasher.update(slice);
        fd.write_all(slice)?;
    }

    // validate the response,
    validate(hasher.finalize().as_slice(), hash)?;

    // and only then put the file in place.
    fd.sync_all()?;
    drop(fd);
    pending.commit()?;
    Ok(())
}

fn validate(digest: &[u8], hash: &Hash) -> Result<(), DlError> {
    match hash {
        Hash::Sha256(sum) => {
            let expected = hex::decode(sum.as_bytes())?;
            if digest == expected.as_slice() {
                Ok(())
            } else {
                let found = hex::encode(digest);
                Err(DlError::HashMismatch {
                    expected: sum.clone(),
                    found,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    /// Serve `body` to every HTTP request on a local port, each after `delay`.
    /// Returns the URL and the number of requests so far.
    fn serve(
        name: &str,
        body: &'static [u8],
        delay: std::time::Duration,
    ) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/{name}", listener.local_addr().unwrap());
        let n_requests = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = n_requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                std::thread::spawn(move || {
                    let mut request = Vec::new();
                    let mut buf = [0u8; 1024];
                    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                        let n = stream.read(&mut buf).unwrap();
                        if n == 0 {
                            break;
                        }
                        request.extend_from_slice(&buf[..n]);
                    }
                    std::thread::sleep(delay);
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .unwrap();
                    stream.write_all(body).unwrap();
                });
            }
        });
        (url, n_requests)
    }

    /// Serve `body` on a local port and return its URL.
    fn serve_once(name: &str, body: &'static [u8]) -> String {
        serve(name, body, std::time::Duration::ZERO).0
    }

    fn names_in(dir: &std::path::Path) -> std::io::Result<Vec<std::ffi::OsString>> {
        let mut names = std::fs::read_dir(dir)?
            .map(|entry| entry.map(|e| e.file_name()))
            .collect::<std::io::Result<Vec<_>>>()?;
        names.sort();
        Ok(names)
    }

    const HELLO_SHA256: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    /// A download is written beside its destination and moved there once its
    /// checksum is right, leaving only the destination.
    #[test]
    fn a_verified_download_is_put_in_place() -> Result<(), crate::DlError> {
        let dir = tempfile::tempdir()?;
        let dest = dir.path().join("subdir").join("hello.txt");
        crate::download_verify(
            &serve_once("good", b"hello"),
            &dest,
            &crate::Hash::Sha256(HELLO_SHA256.into()),
        )?;
        assert_eq!(std::fs::read(&dest)?, b"hello");
        assert_eq!(names_in(dest.parent().unwrap())?, ["hello.txt"]);
        Ok(())
    }

    /// A download with the wrong checksum never appears at the destination,
    /// where the next run would trip over it, and is not left beside it. Only
    /// the empty lock file stays.
    #[test]
    fn a_download_with_the_wrong_checksum_leaves_nothing() -> Result<(), crate::DlError> {
        let dir = tempfile::tempdir()?;
        let dest = dir.path().join("hello.txt");
        let result = crate::download_verify(
            &serve_once("bad", b"not hello"),
            &dest,
            &crate::Hash::Sha256(HELLO_SHA256.into()),
        );
        assert!(result.is_err());
        assert_eq!(names_in(dir.path())?, ["hello.txt.lock"]);
        assert_eq!(
            std::fs::metadata(dir.path().join("hello.txt.lock"))?.len(),
            0
        );
        Ok(())
    }

    const CHILD_URL_ENV: &str = "DOWNLOAD_VERIFY_TEST_URL";
    const CHILD_DEST_ENV: &str = "DOWNLOAD_VERIFY_TEST_DEST";

    /// Processes which want the same file at the same time all get it from a
    /// single download.
    #[test]
    fn processes_share_one_download() -> Result<(), crate::DlError> {
        let dir = tempfile::tempdir()?;
        let dest = dir.path().join("hello.txt");
        // Slow enough that every process has started before the first is done.
        let (url, n_requests) = serve("shared", b"hello", std::time::Duration::from_secs(1));
        let children = (0..4)
            .map(|_| {
                std::process::Command::new(std::env::current_exe()?)
                    .args(["--exact", "tests::download_child", "--ignored"])
                    .env(CHILD_URL_ENV, &url)
                    .env(CHILD_DEST_ENV, &dest)
                    .stdout(std::process::Stdio::piped())
                    .spawn()
            })
            .collect::<std::io::Result<Vec<_>>>()?;
        for child in children {
            let output = child.wait_with_output()?;
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stdout)
            );
        }
        assert_eq!(n_requests.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(std::fs::read(&dest)?, b"hello");
        assert_eq!(names_in(dir.path())?, ["hello.txt"]);
        Ok(())
    }

    /// Helper process for [`processes_share_one_download`], which runs this
    /// test binary again for it. Ignored so that it runs only then.
    #[test]
    #[ignore = "helper process for processes_share_one_download"]
    fn download_child() -> Result<(), crate::DlError> {
        let (Ok(url), Ok(dest)) = (std::env::var(CHILD_URL_ENV), std::env::var(CHILD_DEST_ENV))
        else {
            // Run by `--include-ignored` rather than by its test.
            return Ok(());
        };
        crate::download_verify(&url, dest, &crate::Hash::Sha256(HELLO_SHA256.into()))
    }

    #[test]
    fn it_works() -> Result<(), crate::DlError> {
        crate::download_verify(
            "https://ajax.googleapis.com/ajax/libs/jquery/1.12.4/jquery.min.js",
            "scratch/jquery.min.js",
            &crate::Hash::Sha256(
                "668b046d12db350ccba6728890476b3efee53b2f42dbb84743e5e9f1ae0cc404".into(),
            ),
        )?;
        Ok(())
    }
}
