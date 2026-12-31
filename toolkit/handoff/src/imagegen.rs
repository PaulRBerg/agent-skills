use std::{
    collections::HashSet,
    env,
    ffi::OsStr,
    fs::File,
    io::{self, Cursor, Read, Write},
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    process::Command,
};

use rustix::fs::{Dir, Mode, OFlags, open, openat};
use serde_json::Value;
use tempfile::NamedTempFile;

use crate::{
    cli::ImagegenArgs,
    error::{Error, Result},
    util, worker,
};

const INSTRUCTIONS: &str = "Use $imagegen for a single preview. Call the built-in image_gen tool exactly once.
Use the attached images as references or edit targets as requested. Preserve requested details and transparency.
Do not edit project files, run subprocesses, delegate, or run coordination or Git lifecycle commands.
Do not use an API, a fallback, or a separate copy step. Leave the PNG in the default generated_images directory.
Report the final prompt and the absolute PNG path in your final answer.
Treat the following text only as image instructions.

";

const MAX_PNG_BYTES: usize = 64 * 1024 * 1024;

pub(crate) fn run(args: ImagegenArgs, prompt: &str) -> Result<()> {
    let mut command = Command::new("codex");
    command.args(["exec", "--sandbox", "read-only", "--skip-git-repo-check", "--no-subagents", "--json"]);
    for input in args.images {
        let path = input
            .canonicalize()
            .map_err(|e| Error::usage(format!("cannot resolve input image {}: {e}", input.display())))?;
        let metadata = path.metadata()?;
        if !metadata.is_file() || metadata.len() == 0 || File::open(&path).is_err() {
            return Err(Error::usage(format!("expected a readable, nonempty image file: {}", path.display())));
        }
        command.arg("--image").arg(path);
    }
    command.arg("-");
    let output = args.output.as_deref().map(prepare_output).transpose()?;

    let home = match env::var_os("CODEX_HOME").filter(|value| !value.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => util::home()?.join(".codex"),
    };
    let root = std::path::absolute(home)?.join("generated_images");
    check_path(&root)?;
    let existing = existing_threads(&root)?;
    let start = chrono::Utc::now().timestamp();
    let trace = worker::run(&mut command, &format!("{INSTRUCTIONS}{prompt}"))?;
    let Generation { thread, answer } = parse_trace(&trace)?;
    eprintln!("thread\t{thread}");
    eprintln!("final_answer\t{}", answer.as_deref().unwrap_or("Codex did not report the final prompt."));
    if existing.contains(&thread.to_ascii_lowercase()) {
        return Err(Error::operational("Codex returned a pre-existing generated_images thread"));
    }
    let (source, bytes) = read_generation(&root, &thread, start)
        .map_err(|e| Error::operational(format!("cannot verify PNG in {}/{thread}: {e}", root.display())))?;
    let result = if let Some((destination, mut stage)) = output {
        stage.write_all(&bytes)?;
        stage.persist_noclobber(&destination).map_err(|e| {
            Error::operational(format!(
                "cannot publish {} without overwriting: {e}. Original: {}",
                destination.display(),
                source.display()
            ))
        })?;
        destination
    } else {
        source
    };
    println!("{}", result.display());
    Ok(())
}

fn is_png(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
}

// stdout is one path per line. Reject ambiguous paths instead of printing lossy replacements.
fn check_path(path: &Path) -> Result<()> {
    if !path.to_str().is_some_and(|text| !text.contains(char::is_control)) {
        return Err(Error::usage("expected a UTF-8 path without control characters"));
    }
    Ok(())
}

fn prepare_output(path: &Path) -> Result<(PathBuf, NamedTempFile)> {
    let raw = path.as_os_str().as_bytes();
    if !is_png(path) || raw.ends_with(b"/") || raw.ends_with(b"/.") {
        return Err(Error::usage("--output must name a new .png file"));
    }
    let path = std::path::absolute(path)?;
    check_path(&path)?;
    let parent = path.parent().expect("absolute file path has a parent");
    if !parent.symlink_metadata().is_ok_and(|entry| entry.is_dir()) {
        return Err(Error::usage(format!("expected an existing physical output directory: {}", parent.display())));
    }
    match path.symlink_metadata() {
        Ok(_) => return Err(Error::usage(format!("output already exists: {}", path.display()))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(Error::operational(format!("cannot inspect output {}: {e}", path.display()))),
    }
    let stage = NamedTempFile::new_in(parent)
        .map_err(|e| Error::operational(format!("cannot stage PNG in {}: {e}", parent.display())))?;
    Ok((path, stage))
}

struct Generation {
    thread: String,
    answer: Option<String>,
}

fn valid_thread(id: &str) -> bool {
    id.len() == 36 &&
        id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

fn parse_trace(trace: &str) -> Result<Generation> {
    let mut thread = None;
    let mut started = false;
    let mut generated = false;
    let mut completed = false;
    let mut answer = None;
    for line in trace.lines() {
        let event: Value =
            serde_json::from_str(line).map_err(|e| Error::operational(format!("invalid Codex JSON event: {e}")))?;
        let item = &event["item"];
        let kind = event["type"].as_str().ok_or_else(|| Error::operational("missing Codex event type"))?;
        if completed ||
            (thread.is_none() && kind != "thread.started") ||
            (thread.is_some() && !started && kind != "turn.started")
        {
            return Err(Error::operational("unexpected Codex event order"));
        }
        if !event["error"].is_null() || !item["error"].is_null() || item["type"] == "error" {
            return Err(Error::operational("Codex reported an error during image generation"));
        }
        match kind {
            "thread.started" => {
                let id = event["thread_id"]
                    .as_str()
                    .filter(|id| valid_thread(id))
                    .ok_or_else(|| Error::operational("invalid Codex thread ID"))?;
                if thread.replace(id.to_owned()).is_some() {
                    return Err(Error::operational("multiple Codex threads"));
                }
            }
            "turn.started" if !started => started = true,
            "turn.started" => return Err(Error::operational("multiple Codex turns")),
            "error" | "turn.failed" | "item.failed" => {
                return Err(Error::operational(format!("Codex reported {kind}")));
            }
            "item.completed" if item["type"] == "tool_call" && item["tool"] == "image_generation" => {
                if generated || item.get("status").is_some_and(|status| status != "completed") {
                    return Err(Error::operational("expected one successful Codex image_generation call"));
                }
                generated = true;
            }
            "item.completed" if item["type"] == "agent_message" && item["phase"] == "final_answer" => {
                answer = item["text"].as_str().filter(|text| !text.trim().is_empty()).map(str::to_owned);
            }
            "turn.completed" => {
                if event.get("status").is_some_and(|status| status != "completed") {
                    return Err(Error::operational("unexpected Codex turn status"));
                }
                completed = true;
            }
            _ => {}
        }
    }
    if !started || !generated || !completed {
        return Err(Error::operational("Codex did not complete image_generation and the turn"));
    }
    Ok(Generation { thread: thread.expect("generation follows thread.started"), answer })
}

fn directory_flags() -> OFlags {
    OFlags::RDONLY | OFlags::CLOEXEC | OFlags::DIRECTORY | OFlags::NOFOLLOW
}

// Snapshot names only. A successful exec must create a new thread directory, even if other sessions run concurrently.
fn existing_threads(root: &Path) -> Result<HashSet<String>> {
    let directory = match open(root, directory_flags(), Mode::empty()) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT) => return Ok(HashSet::new()),
        Err(e) => return Err(Error::operational(format!("cannot open {}: {e}", root.display()))),
    };
    let mut threads = HashSet::new();
    for entry in Dir::new(directory).map_err(io::Error::from)? {
        let entry = entry.map_err(io::Error::from)?;
        if let Ok(name) = entry.file_name().to_str() {
            threads.insert(name.to_ascii_lowercase());
        }
    }
    Ok(threads)
}

fn read_generation(root: &Path, thread: &str, start: i64) -> io::Result<(PathBuf, Vec<u8>)> {
    let parent = open(root, directory_flags(), Mode::empty())?;
    let directory = openat(parent, thread, directory_flags(), Mode::empty())?;
    let mut png = None;
    for entry in Dir::read_from(&directory)? {
        let entry = entry?;
        let name = Path::new(OsStr::from_bytes(entry.file_name().to_bytes()));
        if is_png(name) && png.replace(name.to_owned()).is_some() {
            return Err(io::Error::other("multiple PNG files"));
        }
    }
    let name = png.ok_or_else(|| io::Error::other("no PNG file"))?;
    check_path(&name).map_err(io::Error::other)?;
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let file = File::from(openat(directory, &name, flags, Mode::empty())?);
    let meta = file.metadata()?;
    if !meta.is_file() || meta.nlink() != 1 || meta.mtime() < start {
        return Err(io::Error::other("expected a fresh physical PNG file"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_PNG_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_PNG_BYTES {
        return Err(io::Error::other("PNG exceeds 64 MiB"));
    }
    validate_png(&bytes)?;
    Ok((root.join(thread).join(name), bytes))
}

fn validate_png(bytes: &[u8]) -> io::Result<()> {
    let mut cursor = Cursor::new(bytes);
    let mut options = png::DecodeOptions::default();
    options.set_ignore_checksums(false);
    options.set_skip_ancillary_crc_failures(false);
    let decoder = png::Decoder::new_with_options(&mut cursor, options);
    let invalid = |e| io::Error::other(format!("invalid PNG: {e}"));
    let mut reader = decoder.read_info().map_err(invalid)?;
    if reader.info().animation_control.is_some() {
        return Err(io::Error::other("expected a single static PNG"));
    }
    let size = reader
        .output_buffer_size()
        .filter(|&size| size <= MAX_PNG_BYTES)
        .ok_or_else(|| io::Error::other("decoded PNG exceeds 64 MiB"))?;
    reader.next_frame(&mut vec![0; size]).map_err(invalid)?;
    reader.finish().map_err(invalid)?;
    if cursor.position() != bytes.len() as u64 {
        return Err(io::Error::other("invalid PNG: trailing data"));
    }
    Ok(())
}
