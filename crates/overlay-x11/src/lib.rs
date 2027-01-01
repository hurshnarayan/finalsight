//! Nonactivating overlay for GNOME Wayland via XWayland.

#![cfg(target_os = "linux")]

mod cursor;
mod stealth;

use std::os::fd::{AsFd, OwnedFd};

use arboard::Clipboard;
use finalsight_core::{Error, Overlay, Rect, Result, RgbaImage};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event;
use x11rb::protocol::{
    render::{self, ConnectionExt as _},
    shape::{self, ConnectionExt as _},
    xproto::{self, ConnectionExt as _},
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

pub use cursor::GnomePointer;
pub use stealth::{repair_gnome_extension, GnomeStealthClient, Layer3Exclusion};

pub enum PointerInput {
    Click(f32, f32),
    Hover(Option<(f32, f32)>),
    Scroll(f32),
}

pub struct XwaylandOverlay {
    conn: RustConnection,
    root: xproto::Window,
    screen_width: u16,
    screen_height: u16,
    window: xproto::Window,
    gc: xproto::Gcontext,
    pixmap: Option<xproto::Pixmap>,
    size: (u16, u16),
    input_regions: Vec<Rect>,
    position: (i32, i32),
    visible: bool,
    pixels: Vec<u8>,
    clipboard: Option<Clipboard>,
}

impl XwaylandOverlay {
    pub fn connect() -> Result<Self> {
        Self::connect_with("finalsight-overlay", false)
    }

    pub fn connect_with(wm_instance: &str, exclude_from_capture: bool) -> Result<Self> {
        let (conn, screen_index) = x11rb::connect(None).map_err(x11_error)?;
        let screen = &conn.setup().roots[screen_index];
        let root = screen.root;
        let (screen_width, screen_height) = (screen.width_in_pixels, screen.height_in_pixels);
        let shape = conn
            .shape_query_version()
            .map_err(x11_error)?
            .reply()
            .map_err(x11_error)?;
        if (shape.major_version, shape.minor_version) < (1, 1) {
            return Err(Error::new(
                "XWayland needs Shape input regions for the focusless overlay",
            ));
        }
        let formats = conn
            .render_query_pict_formats()
            .map_err(x11_error)?
            .reply()
            .map_err(x11_error)?;
        let format = formats
            .formats
            .iter()
            .find(|format| {
                let channels = format.direct;
                format.type_ == render::PictType::DIRECT
                    && format.depth == 32
                    && (
                        channels.alpha_shift,
                        channels.red_shift,
                        channels.green_shift,
                        channels.blue_shift,
                    ) == (24, 16, 8, 0)
                    && [
                        channels.alpha_mask,
                        channels.red_mask,
                        channels.green_mask,
                        channels.blue_mask,
                    ] == [255; 4]
            })
            .ok_or_else(|| Error::new("XWayland has no premultiplied ARGB32 format"))?;
        let visual = formats.screens[screen_index]
            .depths
            .iter()
            .flat_map(|depth| &depth.visuals)
            .find(|visual| visual.format == format.id)
            .ok_or_else(|| Error::new("XWayland has no ARGB32 window visual"))?
            .visual;
        if !conn
            .setup()
            .pixmap_formats
            .iter()
            .any(|format| format.depth == 32 && format.bits_per_pixel == 32)
            || conn.setup().image_byte_order != xproto::ImageOrder::LSB_FIRST
        {
            return Err(Error::new(
                "XWayland pixel storage is incompatible with the overlay",
            ));
        }
        let colormap = conn.generate_id().map_err(x11_error)?;
        let window = conn.generate_id().map_err(x11_error)?;
        let gc = conn.generate_id().map_err(x11_error)?;
        conn.create_colormap(xproto::ColormapAlloc::NONE, colormap, root, visual)
            .map_err(x11_error)?
            .check()
            .map_err(x11_error)?;
        conn.create_window(
            32,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            xproto::WindowClass::INPUT_OUTPUT,
            visual,
            &xproto::CreateWindowAux::new()
                .override_redirect(1)
                .event_mask(
                    xproto::EventMask::BUTTON_PRESS
                        | xproto::EventMask::BUTTON_RELEASE
                        | xproto::EventMask::POINTER_MOTION
                        | xproto::EventMask::ENTER_WINDOW
                        | xproto::EventMask::LEAVE_WINDOW,
                )
                .background_pixel(0)
                .border_pixel(0)
                .colormap(colormap),
        )
        .map_err(x11_error)?
        .check()
        .map_err(x11_error)?;
        // WM_HINTS InputHint=false. The window is also unmanaged and never requests focus.
        conn.change_property32(
            xproto::PropMode::REPLACE,
            window,
            xproto::AtomEnum::WM_HINTS,
            xproto::AtomEnum::WM_HINTS,
            &[1, 0, 0, 0, 0, 0, 0, 0, 0],
        )
        .map_err(x11_error)?
        .check()
        .map_err(x11_error)?;
        // Set WM_CLASS & _NET_WM_PID so the GNOME extension can match both overlay and cursor actors.
        let mut wm_class = Vec::with_capacity(wm_instance.len() + b"Finalsight".len() + 2);
        wm_class.extend_from_slice(wm_instance.as_bytes());
        wm_class.push(0);
        wm_class.extend_from_slice(b"Finalsight");
        wm_class.push(0);
        conn.change_property8(
            xproto::PropMode::REPLACE,
            window,
            xproto::AtomEnum::WM_CLASS,
            xproto::AtomEnum::STRING,
            &wm_class,
        )
        .map_err(x11_error)?
        .check()
        .map_err(x11_error)?;
        let pid_atom = conn
            .intern_atom(false, b"_NET_WM_PID")
            .map_err(x11_error)?
            .reply()
            .map_err(x11_error)?
            .atom;
        conn.change_property32(
            xproto::PropMode::REPLACE,
            window,
            pid_atom,
            xproto::AtomEnum::CARDINAL,
            &[std::process::id()],
        )
        .map_err(x11_error)?
        .check()
        .map_err(x11_error)?;
        if exclude_from_capture {
            let exclude_atom = conn
                .intern_atom(false, b"_MUTTER_EXCLUDE_FROM_CAPTURE")
                .map_err(x11_error)?
                .reply()
                .map_err(x11_error)?
                .atom;
            conn.change_property32(
                xproto::PropMode::REPLACE,
                window,
                exclude_atom,
                xproto::AtomEnum::CARDINAL,
                &[1],
            )
            .map_err(x11_error)?
            .check()
            .map_err(x11_error)?;
        }
        // Install the empty input shape before the first map so pointer clicks always go through.
        conn.shape_rectangles(
            shape::SO::SET,
            shape::SK::INPUT,
            xproto::ClipOrdering::UNSORTED,
            window,
            0,
            0,
            &[],
        )
        .map_err(x11_error)?
        .check()
        .map_err(x11_error)?;
        conn.create_gc(
            gc,
            window,
            &xproto::CreateGCAux::new().graphics_exposures(0),
        )
        .map_err(x11_error)?
        .check()
        .map_err(x11_error)?;
        Ok(Self {
            conn,
            root,
            screen_width,
            screen_height,
            window,
            gc,
            pixmap: None,
            size: (0, 0),
            input_regions: Vec::new(),
            position: (0, 0),
            visible: false,
            pixels: Vec::new(),
            clipboard: None,
        })
    }

    pub fn copy_text(&mut self, text: String) -> Result<()> {
        if self.clipboard.is_none() {
            self.clipboard = Some(Clipboard::new().map_err(x11_error)?);
        }
        self.clipboard
            .as_mut()
            .expect("opened XWayland clipboard")
            .set_text(text)
            .map_err(x11_error)
    }

    pub fn event_fd(&self) -> Result<OwnedFd> {
        self.conn
            .stream()
            .as_fd()
            .try_clone_to_owned()
            .map_err(x11_error)
    }

    pub fn take_input(&self) -> Result<Vec<PointerInput>> {
        let mut inputs = Vec::new();
        while let Some(event) = self.conn.poll_for_event().map_err(x11_error)? {
            let input = match event {
                Event::ButtonPress(e) if e.detail == 4 => PointerInput::Scroll(-48.0),
                Event::ButtonPress(e) if e.detail == 5 => PointerInput::Scroll(48.0),
                Event::ButtonRelease(e) if e.detail == 1 => {
                    PointerInput::Click(e.event_x.into(), e.event_y.into())
                }
                Event::MotionNotify(e) => {
                    PointerInput::Hover(Some((e.event_x.into(), e.event_y.into())))
                }
                Event::EnterNotify(e) => {
                    PointerInput::Hover(Some((e.event_x.into(), e.event_y.into())))
                }
                Event::LeaveNotify(_) => PointerInput::Hover(None),
                _ => continue,
            };
            inputs.push(input);
        }
        Ok(inputs)
    }

    pub fn screen_size(&self) -> Result<(u32, u32)> {
        let bounds = self
            .conn
            .get_geometry(self.root)
            .map_err(x11_error)?
            .reply()
            .map_err(x11_error)?;
        Ok((bounds.width.into(), bounds.height.into()))
    }

    fn set_input_regions(&mut self, regions: &[Rect]) -> Result<()> {
        let rectangles: Vec<_> = regions
            .iter()
            .map(|rect| xproto::Rectangle {
                x: rect.x as i16,
                y: rect.y as i16,
                width: rect.width as u16,
                height: rect.height as u16,
            })
            .collect();
        if self.visible && self.input_regions.is_empty() && !regions.is_empty() {
            // Mutter can retain the empty input region on a mapped XWayland surface.
            // Remap on return to interactive mode to publish the new region.
            self.hide()?;
        }
        self.conn
            .shape_rectangles(
                shape::SO::SET,
                shape::SK::INPUT,
                xproto::ClipOrdering::UNSORTED,
                self.window,
                0,
                0,
                &rectangles,
            )
            .map_err(x11_error)?
            .check()
            .map_err(x11_error)?;
        self.input_regions.clear();
        self.input_regions.extend_from_slice(regions);
        Ok(())
    }

    /// Update a mapped cue's position using its existing backing pixmap.
    pub fn move_visible_to(&mut self, x: i32, y: i32) -> Result<()> {
        if self.visible && self.position != (x, y) {
            self.conn
                .configure_window(self.window, &xproto::ConfigureWindowAux::new().x(x).y(y))
                .map_err(x11_error)?
                .check()
                .map_err(x11_error)?;
            self.position = (x, y);
        }
        Ok(())
    }

    pub fn show_premultiplied_at(
        &mut self,
        image: &RgbaImage,
        x: i32,
        y: i32,
        regions: &[Rect],
    ) -> Result<()> {
        self.show_at(image, (x, y), true, regions)
    }
}

pub fn paste_text() -> Result<String> {
    Clipboard::new()
        .map_err(x11_error)?
        .get_text()
        .map_err(x11_error)
}

impl XwaylandOverlay {
    fn show_at(
        &mut self,
        image: &RgbaImage,
        position: (i32, i32),
        premultiplied: bool,
        regions: &[Rect],
    ) -> Result<()> {
        let width = u16::try_from(image.width()).map_err(x11_error)?;
        let height = u16::try_from(image.height()).map_err(x11_error)?;
        if width == 0 || height == 0 || width > 8192 || height > 8192 {
            return Err(Error::new("Invalid XWayland overlay frame dimensions"));
        }
        let size_changed = self.size != (width, height);
        if size_changed {
            let pixmap = self.conn.generate_id().map_err(x11_error)?;
            self.conn
                .create_pixmap(32, pixmap, self.window, width, height)
                .map_err(x11_error)?
                .check()
                .map_err(x11_error)?;
            if let Some(old) = self.pixmap.replace(pixmap) {
                self.conn.free_pixmap(old).map_err(x11_error)?;
            }
            self.conn
                .change_window_attributes(
                    self.window,
                    &xproto::ChangeWindowAttributesAux::new().background_pixmap(pixmap),
                )
                .map_err(x11_error)?
                .check()
                .map_err(x11_error)?;
            self.size = (width, height);
        }
        if size_changed || self.position != position {
            self.conn
                .configure_window(
                    self.window,
                    &xproto::ConfigureWindowAux::new()
                        .x(position.0)
                        .y(position.1)
                        .width(u32::from(width))
                        .height(u32::from(height)),
                )
                .map_err(x11_error)?
                .check()
                .map_err(x11_error)?;
            self.position = position;
        }
        // XWayland clips the input region against the current window bounds. Set it
        // after resizing so newly exposed controls can receive pointer events.
        if size_changed || self.input_regions != regions {
            self.set_input_regions(regions)?;
        }

        let pixmap = self.pixmap.expect("configured XWayland backing pixmap");
        let row = usize::from(width) * 4;
        let rows_per_request =
            (self.conn.maximum_request_bytes().saturating_sub(64) / row).min(usize::from(height));
        if rows_per_request == 0 {
            return Err(Error::new("XWayland cannot upload an overlay row"));
        }
        for (index, source) in image.chunks(row * rows_per_request).enumerate() {
            self.pixels.clear();
            self.pixels.reserve(source.len());
            for rgba in source.chunks_exact(4) {
                let alpha = u16::from(rgba[3]);
                let premultiply = |channel| {
                    if premultiplied {
                        channel
                    } else {
                        ((u16::from(channel) * alpha + 127) / 255) as u8
                    }
                };
                self.pixels.extend([
                    premultiply(rgba[2]),
                    premultiply(rgba[1]),
                    premultiply(rgba[0]),
                    rgba[3],
                ]);
            }
            self.conn
                .put_image(
                    xproto::ImageFormat::Z_PIXMAP,
                    pixmap,
                    self.gc,
                    width,
                    (source.len() / row) as u16,
                    0,
                    (index * rows_per_request) as i16,
                    0,
                    32,
                    &self.pixels,
                )
                .map_err(x11_error)?
                .check()
                .map_err(x11_error)?;
        }
        if !self.visible {
            self.conn
                .map_window(self.window)
                .map_err(x11_error)?
                .check()
                .map_err(x11_error)?;
            self.visible = true;
        }
        // Keep the unmanaged overlay above newly fullscreened windows without stealing focus.
        self.conn
            .configure_window(
                self.window,
                &xproto::ConfigureWindowAux::new().stack_mode(xproto::StackMode::ABOVE),
            )
            .map_err(x11_error)?
            .check()
            .map_err(x11_error)?;
        self.conn
            .clear_area(false, self.window, 0, 0, 0, 0)
            .map_err(x11_error)?
            .check()
            .map_err(x11_error)?;
        Ok(())
    }
}

impl Overlay for XwaylandOverlay {
    fn show(&mut self, image: &RgbaImage) -> Result<()> {
        if self.size != (image.width() as u16, image.height() as u16) {
            let (width, height) = self.screen_size()?;
            self.screen_width = width as u16;
            self.screen_height = height as u16;
        }
        let x = u32::from(self.screen_width).saturating_sub(image.width() + 12);
        let y = 12.min(u32::from(self.screen_height).saturating_sub(image.height()));
        self.show_at(image, (x as i32, y as i32), false, &[])
    }

    fn hide(&mut self) -> Result<()> {
        if self.visible {
            self.conn
                .unmap_window(self.window)
                .map_err(x11_error)?
                .check()
                .map_err(x11_error)?;
            self.visible = false;
        }
        Ok(())
    }

    fn set_click_through(&mut self, enabled: bool) -> Result<()> {
        if enabled {
            self.set_input_regions(&[])
        } else {
            Err(Error::new("The GNOME overlay uses keyboard shortcuts"))
        }
    }
}

fn x11_error(error: impl std::fmt::Display) -> Error {
    Error::new(format!("XWayland overlay: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a GNOME Wayland desktop with XWayland"]
    fn mapped_panel_has_empty_input_and_preserves_x_focus() {
        let mut overlay = XwaylandOverlay::connect().expect("connect to XWayland");
        let before = overlay
            .conn
            .get_input_focus()
            .unwrap()
            .reply()
            .unwrap()
            .focus;
        let mut frame = RgbaImage::new(320, 240);
        frame.as_mut().fill(200);
        overlay.show(&frame).unwrap();
        let attributes = overlay
            .conn
            .get_window_attributes(overlay.window)
            .unwrap()
            .reply()
            .unwrap();
        assert!(attributes.override_redirect);
        assert_eq!(attributes.map_state, xproto::MapState::VIEWABLE);
        let input = overlay
            .conn
            .shape_get_rectangles(overlay.window, shape::SK::INPUT)
            .unwrap()
            .reply()
            .unwrap();
        assert!(input.rectangles.is_empty());
        overlay
            .set_input_regions(&[Rect {
                x: 4,
                y: 8,
                width: 80,
                height: 32,
            }])
            .unwrap();
        let input = overlay
            .conn
            .shape_get_rectangles(overlay.window, shape::SK::INPUT)
            .unwrap()
            .reply()
            .unwrap();
        assert_eq!(
            input
                .rectangles
                .iter()
                .map(|r| (r.x, r.y, r.width, r.height))
                .collect::<Vec<_>>(),
            vec![(4, 8, 80, 32)]
        );
        assert_eq!(
            overlay
                .conn
                .get_input_focus()
                .unwrap()
                .reply()
                .unwrap()
                .focus,
            before
        );
        overlay.set_input_regions(&[]).unwrap();
        let larger = RgbaImage::new(660, 300);
        overlay
            .show_premultiplied_at(
                &larger,
                0,
                0,
                &[Rect {
                    x: 610,
                    y: 260,
                    width: 34,
                    height: 28,
                }],
            )
            .unwrap();
        let input = overlay
            .conn
            .shape_get_rectangles(overlay.window, shape::SK::INPUT)
            .unwrap()
            .reply()
            .unwrap();
        let [region] = input.rectangles.as_slice() else {
            panic!("resized window did not restore its input rectangle");
        };
        assert_eq!(
            (region.x, region.y, region.width, region.height),
            (610, 260, 34, 28)
        );
        assert_eq!(
            overlay
                .conn
                .get_input_focus()
                .unwrap()
                .reply()
                .unwrap()
                .focus,
            before
        );
        overlay.hide().unwrap();
        assert_eq!(
            overlay
                .conn
                .get_window_attributes(overlay.window)
                .unwrap()
                .reply()
                .unwrap()
                .map_state,
            xproto::MapState::UNMAPPED
        );
    }
}
