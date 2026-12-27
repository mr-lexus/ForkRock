//! Only the decoded first frame reaches the viewer. External renderers
//! receive a fresh PNG without the original container, metadata or path.
mod viewer;
pub use viewer::Inline;

use crate::{
    git::git,
    profile::hash,
    repository::{Repo, clean},
};
use anyhow::{Context, Result, ensure};
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use std::fs::File;
use std::io::{Cursor, Read};

const MAX_FILE: u64 = 8 * 1024 * 1024;
const MAX_SIDE: u32 = 4096;
const MAX_PIXELS: u64 = 8 * 1024 * 1024;
const USAGE: &str = "image PATH [:disk|:index|REV]";
const FALLBACK: &str = "For a disk file, open its folder with :project files or use :project edit PATH with a configured viewer.";

struct Snapshot {
    report: String,
    frame: Option<(Vec<u8>, ImageFormat)>,
}

fn reader(bytes: &[u8], format: ImageFormat) -> ImageReader<Cursor<&[u8]>> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(64 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    reader
}

fn describe(mut report: String, len: u64, bytes: Vec<u8>) -> Snapshot {
    report += &format!("\nSize {len} bytes");
    if len > MAX_FILE {
        report += "\nMetadata only · file exceeds 8 MiB";
        return Snapshot {
            report,
            frame: None,
        };
    }
    report += &format!("\nSHA256 {}", hash(&bytes));
    let frame = match image::guess_format(&bytes) {
        Ok(
            format @ (ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP),
        ) => {
            report += &format!("\nFormat {format:?}");
            match reader(&bytes, format).into_dimensions() {
                Ok((width, height))
                    if width > 0
                        && height > 0
                        && u64::from(width) * u64::from(height) <= MAX_PIXELS =>
                {
                    report += &format!(
                        " · {width} × {height}\nFirst frame · terminal graphics or colour blocks"
                    );
                    Some((bytes, format))
                }
                Ok((width, height)) => {
                    report += &format!(
                        " · {width} × {height}\nMetadata only · invalid dimensions or more than 8388608 pixels"
                    );
                    None
                }
                Err(_) => {
                    report +=
                        "\nMetadata only · invalid header or decoder limit (4096 px per side)";
                    None
                }
            }
        }
        _ => {
            report += "\nMetadata only · supported formats: PNG, JPEG, GIF, WebP";
            None
        }
    };
    Snapshot { report, frame }
}

fn disk(repo: &Repo, path: &str) -> Result<Snapshot> {
    ensure!(!repo.bare, "Open a worktree to read disk files");
    let mut item = repo.root.clone();
    for part in path.split('/') {
        item.push(part);
        ensure!(
            !item.symlink_metadata()?.is_symlink(),
            "Refusing to follow an image symlink"
        );
    }
    let item = item.canonicalize()?;
    ensure!(
        item.starts_with(repo.root.canonicalize()?)
            && !item.starts_with(repo.admin.canonicalize()?)
            && !item.starts_with(repo.common.canonicalize()?)
            && item.is_file(),
        "Expected a regular file inside the worktree outside Git metadata"
    );
    let file = File::open(item)?;
    let len = file.metadata()?.len();
    let mut bytes = vec![];
    if len <= MAX_FILE {
        file.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 == len, "Image changed. Preview again.");
    }
    Ok(describe(format!("Image {path}\nSource :disk"), len, bytes))
}

fn object(repo: &Repo, args: &[&str]) -> Result<Vec<u8>> {
    let out = git(&repo.root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(["--literal-pathspecs", "--no-replace-objects"])
        .args(args)
        .output()?;
    ensure!(
        out.status.success() && !out.stderr.windows(9).any(|s| s == b"ambiguous"),
        "Check the image path, revision and availability of this object"
    );
    Ok(out.stdout)
}

fn oid(repo: &Repo, spec: &str) -> Result<String> {
    let value = object(repo, &["rev-parse", "--verify", "--end-of-options", spec])?;
    let id = std::str::from_utf8(&value)?.trim();
    ensure!(
        matches!(id.len(), 40 | 64) && id.bytes().all(|c| c.is_ascii_hexdigit()),
        "Invalid object ID"
    );
    Ok(id.into())
}

fn snapshot(repo: &Repo, args: &[String]) -> Result<Snapshot> {
    ensure!((1..=2).contains(&args.len()), USAGE);
    ensure!(repo.unchanged(), "Worktree unavailable");
    let path = &args[0];
    ensure!(
        !path.contains(['\\', ':'])
            && clean(path) == *path
            && !path.chars().any(char::is_control)
            && path
                .split('/')
                .all(|c| !matches!(c, "" | "." | "..") && !c.eq_ignore_ascii_case(".git")),
        "Use a repository-relative path with / separators"
    );
    let rev = args.get(1).map_or(":disk", String::as_str);
    if rev == ":disk" {
        return disk(repo, path);
    }
    let (source, spec) = if rev == ":index" {
        (rev.to_owned(), format!(":0:{path}"))
    } else {
        ensure!(
            !rev.is_empty()
                && !rev.starts_with('-')
                && !rev.contains(':')
                && !rev.chars().any(char::is_control),
            "Invalid image revision"
        );
        let commit = oid(repo, &format!("{rev}^{{commit}}"))?;
        let spec = format!("{commit}:{path}");
        (commit, spec)
    };
    // Resolve the index/revision once. Size and content must refer to the same immutable blob.
    let id = oid(repo, &spec)?;
    ensure!(
        object(repo, &["cat-file", "-t", &id])? == b"blob\n",
        "Expected an image blob"
    );
    let size = object(repo, &["cat-file", "-s", &id])?;
    let len = std::str::from_utf8(&size)?.trim().parse::<u64>()?;
    let bytes = if len > MAX_FILE {
        Vec::new()
    } else {
        let bytes = object(repo, &["cat-file", "blob", &id])?;
        ensure!(bytes.len() as u64 == len, "Inconsistent image object");
        bytes
    };
    Ok(describe(
        format!("Image {path}\nSource {source}\nBlob {id}"),
        len,
        bytes,
    ))
}

pub fn preview(repo: &Repo, args: &[String]) -> Result<String> {
    Ok(snapshot(repo, args)?.report)
}

fn decode(bytes: &[u8], format: ImageFormat) -> Result<DynamicImage> {
    let image = reader(bytes, format)
        .decode()
        .map_err(|_| anyhow::anyhow!("Damaged image or decoder limit"))?;
    let image = if image.width() > 1600 || image.height() > 1200 {
        image.thumbnail(1600, 1200)
    } else {
        image
    };
    Ok(DynamicImage::ImageRgba8(image.into_rgba8()))
}

fn png(image: &DynamicImage) -> Result<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    image
        .write_to(&mut out, ImageFormat::Png)
        .context("Cannot encode the preview")?;
    Ok(out.into_inner())
}

/// The same decoded frame can be displayed in a pane and at full size.
pub struct Picture {
    pub source: Vec<String>,
    frame: DynamicImage,
}

impl Picture {
    pub fn load(repo: &Repo, source: Vec<String>) -> Result<Self> {
        let item = snapshot(repo, &source)?;
        let (bytes, format) = item.frame.context(item.report)?;
        Ok(Self {
            source,
            frame: decode(&bytes, format)?,
        })
    }

    pub fn show(&self, repo: &Repo) -> Result<()> {
        viewer::show(repo, &self.frame)
    }
}

pub fn view(repo: &Repo, args: &[String], approved: &str) -> Result<Option<String>> {
    let item = snapshot(repo, args)?;
    ensure!(item.report == approved, "Image changed. Preview it again.");
    let mut report = item.report;
    if let Some((bytes, format)) = item.frame {
        match decode(&bytes, format).and_then(|image| viewer::show(repo, &image)) {
            Ok(()) => return Ok(None),
            Err(e) => report += &format!("\nMetadata only · {}", clean(&e.to_string())),
        }
    }
    Ok(Some(format!("{report}\n{FALLBACK}")))
}

pub fn display(repo: &Repo, args: &[String], approved: &str) -> Result<String> {
    Ok(view(repo, args, approved)?.unwrap_or_else(|| format!("{approved}\nViewer closed.")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn sample(format: ImageFormat, width: u32) -> Result<Vec<u8>> {
        let mut data = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(width, 3).write_to(&mut data, format)?;
        Ok(data.into_inner())
    }

    #[test]
    fn header_limits_and_bad_data() -> Result<()> {
        for format in [
            ImageFormat::Png,
            ImageFormat::Jpeg,
            ImageFormat::Gif,
            ImageFormat::WebP,
        ] {
            let mut data = sample(format, 4)?;
            let untrusted = b"\x1b]52;c;private\x07";
            data.extend(untrusted);
            let item = describe("sample".into(), data.len() as u64, data);
            assert!(item.report.contains("4 × 3") && !item.report.contains('\x1b'));
            let (bytes, format) = item.frame.unwrap();
            let rendered = png(&decode(&bytes, format)?)?;
            assert_eq!(image::guess_format(&rendered)?, ImageFormat::Png);
            assert!(!rendered.windows(untrusted.len()).any(|s| s == untrusted));
        }
        let wide = sample(ImageFormat::Png, MAX_SIDE + 1)?;
        assert!(
            describe("sample".into(), wide.len() as u64, wide)
                .frame
                .is_none()
        );
        let bad = b"\x89PNG\r\n\x1a\nbad".to_vec();
        assert!(
            describe("sample".into(), bad.len() as u64, bad.clone())
                .frame
                .is_none()
        );
        assert!(decode(&bad, ImageFormat::Png).is_err());
        Ok(())
    }

    #[test]
    fn animation_is_replaced_with_one_still_frame() -> Result<()> {
        let mut data = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut data);
            for rgba in [[255, 0, 0, 255], [0, 255, 0, 255]] {
                let pixels = image::RgbaImage::from_pixel(2, 2, image::Rgba(rgba));
                encoder.encode_frame(image::Frame::new(pixels))?;
            }
        }
        let result = png(&decode(&data, ImageFormat::Gif)?)?;
        let still = reader(&result, ImageFormat::Png).decode()?.into_rgba8();
        assert_eq!(still.get_pixel(0, 0).0, [255, 0, 0, 255]);
        Ok(())
    }

    #[test]
    fn disk_index_commit_and_stale_preview() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let fixture = |args: &[&str]| -> Result<()> {
            let status = git(root)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env(
                    "GIT_CONFIG_GLOBAL",
                    if cfg!(windows) { "NUL" } else { "/dev/null" },
                )
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                ])
                .args(args)
                .output()?
                .status;
            ensure!(status.success(), "Could not create fixture");
            Ok(())
        };
        let name = "sample image.bin";
        let target = root.join(name);
        fixture(&["init", "--template=", "-q"])?;
        fs::write(&target, sample(ImageFormat::Png, 1)?)?;
        fixture(&["add", name])?;
        fixture(&["commit", "-qm", "fixture"])?;
        fs::write(&target, sample(ImageFormat::Png, 2)?)?;
        fixture(&["add", name])?;
        fs::write(&target, sample(ImageFormat::Png, 3)?)?;
        let repo = Repo::discover(root)?;
        let index = repo.admin.join("index");
        let before = fs::read(&index)?;
        for (rev, expected) in [("HEAD", "1 × 3"), (":index", "2 × 3"), (":disk", "3 × 3")] {
            let text = preview(&repo, &[name.into(), rev.into()])?;
            assert!(text.contains(expected), "{text}");
        }
        for bad in [
            "../outside",
            ".git/index",
            "./image",
            "/image",
            "dir\\image",
            "bad\nname",
        ] {
            assert!(preview(&repo, &[bad.into()]).is_err());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target, root.join("link"))?;
            assert!(preview(&repo, &["link".into()]).is_err());
        }
        let args = [name.into()];
        let first = preview(&repo, &args)?;
        fs::write(&target, sample(ImageFormat::Gif, 3)?)?;
        assert!(display(&repo, &args, &first).is_err());
        File::create(target)?.set_len(MAX_FILE + 1)?;
        let too_large = preview(&repo, &args)?;
        assert!(too_large.contains("exceeds 8 MiB"));
        assert!(display(&repo, &args, &too_large)?.contains("project edit"));
        assert_eq!(fs::read(index)?, before);
        Ok(())
    }
}
