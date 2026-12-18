//! Wayland capture backend for finalsight.

#![cfg(target_os = "linux")]

mod portal;

use std::io::{Cursor, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use finalsight_core::{Capture, Error, MonitorId, Rect, Result, RgbaImage};
use image::{ImageFormat, ImageReader, Limits};

pub use portal::{
    PortalCapture, PortalIdentity, PortalProbe, PortalShortcut, PortalShortcutEvent,
    PortalShortcuts,
};

const MAX_CAPTURE_BYTES: u64 = 128 * 1024 * 1024;

pub struct WaylandCapture {
    grim: PathBuf,
    timeout: PathBuf,
    monitor: MonitorId,
    output: String,
}

impl WaylandCapture {
    pub fn probe(monitor: MonitorId, output: String) -> Result<Self> {
        Ok(Self {
            grim: executable("grim")?,
            timeout: executable("timeout")?,
            monitor,
            output,
        })
    }
}

impl Capture for WaylandCapture {
    fn grab(&self, monitor: MonitorId, _window: Option<Rect>) -> Result<RgbaImage> {
        if monitor != self.monitor {
            return Err(Error::new("The Wayland capture output changed"));
        }

        let mut command = Command::new(&self.timeout);
        command
            .args(["--kill-after=1s", "5s"])
            .arg(&self.grim)
            .args(["-t", "ppm", "-o", &self.output, "-"]);
        read_frame(command, ImageFormat::Pnm, "grim")
    }
}

fn read_frame(mut command: Command, format: ImageFormat, label: &str) -> Result<RgbaImage> {
    let mut child = command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|error| Error::new(format!("Could not run {label}. {error}")))?;
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .expect("child stdout was piped")
        .take(MAX_CAPTURE_BYTES + 1)
        .read_to_end(&mut bytes);
    // Closing stdout and waiting lets timeout reap its child even for a rejected frame.
    let status = child
        .wait()
        .map_err(|error| Error::new(format!("Could not finish {label} capture. {error}")))?;
    if read.is_err() || bytes.len() as u64 > MAX_CAPTURE_BYTES {
        return Err(Error::new(format!(
            "Could not read a bounded frame from {label}"
        )));
    }
    if !status.success() {
        return Err(Error::new(format!(
            "{label} failed to capture a frame ({status})"
        )));
    }
    decode_frame(&bytes, format)
}

fn decode_frame(bytes: &[u8], format: ImageFormat) -> Result<RgbaImage> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    reader
        .decode()
        .map(|frame| frame.into_rgba8())
        .map_err(|error| Error::new(format!("Could not decode the screenshot. {error}")))
}

fn executable(name: &str) -> Result<PathBuf> {
    std::env::var_os("PATH")
        .iter()
        .flat_map(std::env::split_paths)
        .map(|dir| dir.join(name))
        .find(|path| {
            path.metadata()
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        })
        .ok_or_else(|| Error::new(format!("Wayland capture needs {name} on PATH")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_one_ppm_frame_and_rejects_truncated_or_oversize_data() {
        let image = decode_frame(b"P6\n1 1\n255\n\xff\x10\x00", ImageFormat::Pnm).unwrap();
        assert_eq!(image.get_pixel(0, 0).0, [255, 16, 0, 255]);
        assert!(decode_frame(b"P6\n2 1\n255\n\xff\x10\x00", ImageFormat::Pnm).is_err());
        assert!(decode_frame(b"P6\n8193 1\n255\n", ImageFormat::Pnm).is_err());
    }
}
