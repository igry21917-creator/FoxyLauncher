use serde::Serialize;
use std::{collections::VecDeque, fs, io::Read, path::Path, time::SystemTime};

use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt},
    process::Command,
};

const LOG_LINE_BYTES: usize = 8 * 1024;
const INSTALLER_TAIL_BYTES: usize = 16 * 1024;

pub(super) async fn read_bounded_line(
    reader: &mut (impl AsyncBufRead + Unpin),
    line: &mut Vec<u8>,
) -> std::io::Result<bool> {
    line.clear();
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return Ok(!line.is_empty());
        }
        let newline = available.iter().position(|&byte| byte == b'\n');
        let consumed = newline.map_or(available.len(), |index| index + 1);
        let retained = consumed.min(LOG_LINE_BYTES.saturating_sub(line.len()));
        line.extend_from_slice(&available[..retained]);
        reader.consume(consumed);
        if newline.is_some() {
            return Ok(true);
        }
    }
}

async fn installer_tail(mut stream: impl AsyncRead + Unpin) -> std::io::Result<Vec<u8>> {
    let mut tail = VecDeque::with_capacity(INSTALLER_TAIL_BYTES);
    let mut chunk = [0_u8; 4096];
    loop {
        let len = stream.read(&mut chunk).await?;
        if len == 0 {
            return Ok(tail.into());
        }
        let excess = (tail.len() + len).saturating_sub(INSTALLER_TAIL_BYTES);
        tail.drain(..excess);
        tail.extend(chunk[..len].iter().copied());
    }
}

pub(super) async fn installer_output(cmd: &mut Command) -> anyhow::Result<std::process::Output> {
    use anyhow::Context;
    use std::{process::Stdio, time::Duration};
    let mut child = cmd
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = child
        .stdout
        .take()
        .context("Installer stdout unavailable")?;
    let stderr = child
        .stderr
        .take()
        .context("Installer stderr unavailable")?;
    let (status, stdout, stderr) = tokio::time::timeout(Duration::from_secs(300), async {
        tokio::try_join!(child.wait(), installer_tail(stdout), installer_tail(stderr))
    })
    .await
    .context("Installer timed out")??;
    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct Diagnosis {
    pub kind: &'static str,
    pub dependency: Option<String>,
    pub excerpt: String,
}

#[derive(Default)]
pub struct Tail {
    pub triggered: bool,
    pub lines: VecDeque<String>,
}

impl Tail {
    pub fn push(&mut self, line: &str) -> bool {
        if self.lines.len() == 120 {
            self.lines.pop_front();
        }
        self.lines
            .push_back(line.trim().chars().take(4096).collect());
        let first = !self.triggered && super::crash_line(line);
        self.triggered |= first;
        first
    }
}

pub fn fresh_report(dir: &Path, since: SystemTime) -> Option<String> {
    let (_, path) = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension()? != "txt" || !entry.file_type().ok()?.is_file() {
                return None;
            }
            let time = entry.metadata().ok()?.modified().ok()?;
            (time >= since).then_some((time, path))
        })
        .max_by_key(|(time, _)| *time)?;
    let mut bytes = Vec::new();
    if let Ok(file) = fs::File::open(path) {
        let _ = file.take(256 * 1024).read_to_end(&mut bytes);
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn dependency(text: &str) -> Option<String> {
    for pattern in [
        r#"(?i)(?:mod id|missing mandatory dependencies|missing mod)\s*[:=][ \t]*['"\[]?([\w.-]+)"#,
        r#"(?i)(?:requires|depends on)[^\n]{0,120}?\bof\s+(?:'[^']+'\s+\()?['"]?([\w.-]+)"#,
        r#"(?i)(?:install|requires)\s+'[^']+'\s+\(([\w.-]+)\)"#,
        r#"(?i)(?:requires|depends on|install)\s+(?:(?:any|a compatible) version of |mod )?['"]?([\w.-]+)"#,
    ] {
        let re = regex::Regex::new(pattern).ok()?;
        for captures in re.captures_iter(text) {
            let name = &captures[1];
            if !matches!(name, "version" | "a" | "the" | "at" | "one" | "any" | "or") {
                return Some(name.chars().take(80).collect());
            }
        }
    }
    None
}

pub fn analyze(tail: &Tail, report: &str, exit: &str) -> Diagnosis {
    let text = tail
        .lines
        .iter()
        .map(String::as_str)
        .chain(report.lines())
        .collect::<Vec<_>>()
        .join("\n");
    let lower = text.to_ascii_lowercase();
    for (kind, patterns) in [
        (
            "out_of_memory",
            &["outofmemoryerror", "gc overhead limit exceeded"][..],
        ),
        ("wrong_java", &["unsupportedclassversionerror"]),
        (
            "missing_mod_dep",
            &[
                "modresolutionexception",
                "missing or unsupported mandatory dependencies",
                "missing mandatory dependencies",
                "which is missing",
                "missing mods:",
                "missingmodsexception",
            ],
        ),
        (
            "graphics_driver",
            &[
                "pixel format not accelerated",
                "glfw error",
                "shader compilation failed",
                "shader compilation error",
                "failed to compile shader",
                "shaderexception",
                "shader compile",
                "error compiling shader",
                "invalid shaders",
                "failed to load shader",
                "shader error",
                "shader link failed",
                "shaderpack failed",
            ],
        ),
        (
            "unknown_crash",
            &["caused by:", "exception", "fatal", "error", "description:"],
        ),
    ] {
        for pattern in patterns {
            if let Some((index, _)) = lower
                .lines()
                .enumerate()
                .find(|(_, line)| line.contains(pattern))
            {
                let line = text.lines().nth(index).unwrap_or(exit);
                return Diagnosis {
                    kind,
                    dependency: if kind == "missing_mod_dep" {
                        dependency(&text)
                    } else {
                        None
                    },
                    excerpt: line.trim().chars().take(240).collect(),
                };
            }
        }
    }
    Diagnosis {
        kind: "unknown_crash",
        dependency: None,
        excerpt: exit.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn log_reader_keeps_next_line_and_bounded_tail() -> anyhow::Result<()> {
        let mut input = vec![b'a'; LOG_LINE_BYTES + 40];
        input.extend_from_slice(b"\nnormal log\n");
        let mut stream = tokio::io::BufReader::with_capacity(73, input.as_slice());
        let mut line = Vec::new();
        assert!(read_bounded_line(&mut stream, &mut line).await?);
        assert_eq!(line.len(), LOG_LINE_BYTES);
        assert!(read_bounded_line(&mut stream, &mut line).await?);
        assert_eq!(line, b"normal log\n");
        assert!(!read_bounded_line(&mut stream, &mut line).await?);
        let input = vec![b'b'; INSTALLER_TAIL_BYTES + 6];
        assert_eq!(
            installer_tail(input.as_slice()).await?.len(),
            INSTALLER_TAIL_BYTES
        );
        Ok(())
    }

    #[test]
    fn detects_causes_and_bounds_log() {
        let mut tail = Tail::default();
        assert!(tail.push("Exception in thread main"));
        tail.push("java.lang.OutOfMemoryError");
        assert_eq!(analyze(&tail, "", "").kind, "out_of_memory");
        for _ in 0..120 {
            tail.push("normal");
        }
        assert_eq!(tail.lines.len(), 120);
        for (line, kind) in [
            ("GC overhead limit exceeded", "out_of_memory"),
            ("UnsupportedClassVersionError", "wrong_java"),
            ("GLFW error 65542", "graphics_driver"),
            ("Failed to compile shader", "graphics_driver"),
            ("Caused by: Boom", "unknown_crash"),
        ] {
            let d = analyze(&tail, line, "");
            assert_eq!(d.kind, kind);
            assert_eq!(d.excerpt, line);
        }
        for line in [
            "ModResolutionException: test requires any version of fabric-api, which is missing!",
            "ModResolutionException: test requires version 0.90 or later of 'Fabric API' (fabric-api)",
            "Missing or unsupported mandatory dependencies:\nMod ID: 'fabric-api', Requested by: 'test'",
        ] {
            let d = analyze(&tail, line, "");
            assert_eq!(d.kind, "missing_mod_dep");
            assert_eq!(d.dependency.as_deref(), Some("fabric-api"));
        }
    }

    #[test]
    fn ignores_previous_reports() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("crash.txt");
        fs::write(&path, "fatal")?;
        let modified = path.metadata()?.modified()?;
        assert!(fresh_report(dir.path(), modified + std::time::Duration::from_secs(1)).is_none());
        assert_eq!(fresh_report(dir.path(), modified).as_deref(), Some("fatal"));
        Ok(())
    }
}
