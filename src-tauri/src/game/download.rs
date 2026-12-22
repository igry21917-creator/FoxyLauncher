use anyhow::{ensure, Context, Result};
use reqwest::Client;
use serde::Deserialize;
use sha1::{Digest, Sha1};
use sha2::Sha256;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    io::AsyncWriteExt,
    task::{spawn_blocking, JoinSet},
};

const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_BATCH_BYTES: u64 = 16 * 1024 * 1024 * 1024;
const FILE_DEADLINE: Duration = Duration::from_secs(20 * 60);
const BATCH_DEADLINE: Duration = Duration::from_secs(2 * 60 * 60);

#[derive(Debug)]
struct ByteLimit(&'static str);

impl std::fmt::Display for ByteLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ByteLimit {}

fn use_bytes(remaining: &mut u64, batch: Option<&AtomicU64>, bytes: u64) -> Result<()> {
    let next = remaining
        .checked_sub(bytes)
        .ok_or(ByteLimit("Download exceeds per-file size limit"))?;
    if let Some(budget) = batch {
        // Include discarded data from retries in the shared write budget.
        budget
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                left.checked_sub(bytes)
            })
            .map_err(|_| ByteLimit("Downloads exceed total size limit"))?;
    }
    *remaining = next;
    Ok(())
}

#[derive(Clone, Deserialize)]
pub(crate) struct File {
    pub url: String,
    pub sha1: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub size: u64,
}

pub(crate) fn client() -> Result<Client> {
    Ok(Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(12))
        .read_timeout(Duration::from_secs(45))
        .user_agent("FoxyLauncher/1.0")
        .build()?)
}

fn matches(path: &Path, hash: &str) -> Result<bool> {
    let mut input = fs::File::open(path)?;
    let actual = if hash.len() == 128 {
        let mut digest = sha2::Sha512::new();
        io::copy(&mut input, &mut digest)?;
        format!("{:x}", digest.finalize())
    } else if hash.len() == 64 {
        let mut digest = Sha256::new();
        io::copy(&mut input, &mut digest)?;
        format!("{:x}", digest.finalize())
    } else {
        let mut digest = Sha1::new();
        io::copy(&mut input, &mut digest)?;
        format!("{:x}", digest.finalize())
    };
    Ok(actual == hash)
}

pub(super) async fn verified(path: PathBuf, hash: String) -> Result<bool> {
    spawn_blocking(move || matches(&path, &hash)).await?
}

pub(crate) async fn fetch(http: &Client, url: &str, hash: &str, path: &Path) -> Result<()> {
    fetch_with_budget(http, url, hash, path, None).await
}

async fn fetch_with_budget(
    http: &Client,
    url: &str,
    hash: &str,
    path: &Path,
    batch: Option<&AtomicU64>,
) -> Result<()> {
    tokio::time::timeout(FILE_DEADLINE, fetch_inner(http, url, hash, path, batch))
        .await
        .context("Download deadline exceeded")?
}

async fn fetch_inner(
    http: &Client,
    url: &str,
    hash: &str,
    path: &Path,
    batch: Option<&AtomicU64>,
) -> Result<()> {
    if path.is_file() && verified(path.to_owned(), hash.into()).await? {
        return Ok(());
    }
    let dir = path.parent().context("Missing parent directory")?;
    fs::create_dir_all(dir)?;
    for attempt in 0..3 {
        let result: Result<()> = async {
            let mut response = http
                .get(url)
                .send()
                .await
                .and_then(reqwest::Response::error_for_status)
                .map_err(reqwest::Error::without_url)?;
            if response.content_length().is_some_and(|size| size > MAX_FILE_BYTES) {
                return Err(ByteLimit("Download exceeds per-file size limit").into());
            }
            let (handle, temp) = tempfile::NamedTempFile::new_in(dir)?.into_parts();
            let mut out = tokio::fs::File::from_std(handle);
            let mut remaining = MAX_FILE_BYTES;
            while let Some(chunk) = response.chunk().await.map_err(reqwest::Error::without_url)? {
                use_bytes(&mut remaining, batch, chunk.len() as u64)?;
                out.write_all(&chunk).await?;
            }
            out.flush().await?;
            drop(out);
            ensure!(
                verified(temp.to_path_buf(), hash.into()).await?,
                "Checksum mismatch"
            );
            temp.persist(path)?;
            Ok(())
        }
        .await;
        if result.is_ok() || attempt == 2 || result.as_ref().is_err_and(|e| e.is::<ByteLimit>()) {
            return result;
        }
        tokio::time::sleep(Duration::from_millis(400 << attempt)).await;
    }
    anyhow::bail!("Download failed")
}

pub(crate) async fn batch(
    progress: impl Fn(u8) -> Result<()>,
    http: &Client,
    files: Vec<(File, PathBuf)>,
) -> Result<()> {
    tokio::time::timeout(BATCH_DEADLINE, batch_inner(progress, http, files))
        .await
        .context("Download batch deadline exceeded")?
}

async fn batch_inner(
    progress: impl Fn(u8) -> Result<()>,
    http: &Client,
    files: Vec<(File, PathBuf)>,
) -> Result<()> {
    let budget = Arc::new(AtomicU64::new(MAX_BATCH_BYTES));
    let total = files
        .iter()
        .map(|(f, _)| u128::from(f.size.max(1)))
        .sum::<u128>()
        .max(1);
    let mut done = 0;
    let mut percent = 0;
    let mut jobs = JoinSet::new();
    let mut remaining = files.into_iter();
    loop {
        while jobs.len() < 12 {
            let Some((file, path)) = remaining.next() else {
                break;
            };
            let client = http.clone();
            let budget = budget.clone();
            jobs.spawn(async move {
                fetch_with_budget(&client, &file.url, &file.sha1, &path, Some(&budget)).await?;
                Ok::<_, anyhow::Error>(file.size.max(1))
            });
        }
        let Some(result) = jobs.join_next().await else {
            break;
        };
        done += u128::from(result??);
        let next = (done * 95 / total) as u8;
        if next > percent {
            percent = next;
            progress(percent)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn cache_works_without_network() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("client.jar");
        fs::write(&file, b"abc")?;
        fetch(
            &client()?,
            "invalid URL",
            "a9993e364706816aba3e25717850c26c9cd0d89d",
            &file,
        )
        .await?;
        Ok(())
    }

    #[test]
    fn byte_budget_keeps_failed_write_out_of_counters() -> Result<()> {
        let total = AtomicU64::new(12);
        let mut remaining = 10;
        use_bytes(&mut remaining, Some(&total), 6)?;
        assert!(use_bytes(&mut remaining, Some(&total), 5).is_err());
        assert_eq!((remaining, total.load(Ordering::Relaxed)), (4, 6));

        let mut second_file = 10;
        assert!(use_bytes(&mut second_file, Some(&total), 7).is_err());
        assert_eq!((second_file, total.load(Ordering::Relaxed)), (10, 6));
        use_bytes(&mut second_file, Some(&total), 6)?;
        assert_eq!((second_file, total.load(Ordering::Relaxed)), (4, 0));
        Ok(())
    }

    #[test]
    fn detects_corruption() -> Result<()> {
        let f = tempfile::NamedTempFile::new()?;
        let hash = "a9993e364706816aba3e25717850c26c9cd0d89d";
        fs::write(f.path(), "abc")?;
        assert!(matches(f.path(), hash)?);
        fs::write(f.path(), "abd")?;
        assert!(!matches(f.path(), hash)?);
        Ok(())
    }
}
