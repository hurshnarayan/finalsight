//! Nonactivating overlay for GNOME Wayland via XWayland.

#![cfg(target_os = "linux")]

use arboard::Clipboard;
use lens_core::{Error, Overlay, Result, RgbaImage};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::{
    render::{self, ConnectionExt as _},
    shape::{self, ConnectionExt as _},
    xproto::{self, ConnectionExt as _},
};
use x11rb::rust_connection::RustConnection;

pub struct XwaylandOverlay {
    conn: RustConnection,
    root: xproto::Window,
    screen_width: u16,
    screen_height: u16,
    window: xproto::Window,
    gc: xproto::Gcontext,
    pixmap: Option<xproto::Pixmap>,
    size: (u16, u16),
    visible: bool,
    pixels: Vec<u8>,
    clipboard: Option<Clipboard>,
}

impl XwaylandOverlay {
    pub fn connect() -> Result<Self> {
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
                .background_pixel(0)
                .border_pixel(0)
                .colormap(colormap),
        )
        .map_err(x11_error)?
        .check()
        .map_err(x11_error)?;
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
}

pub fn paste_text() -> Result<String> {
    Clipboard::new()
        .map_err(x11_error)?
        .get_text()
        .map_err(x11_error)
}

impl Overlay for XwaylandOverlay {
    fn show(&mut self, image: &RgbaImage) -> Result<()> {
        let width = u16::try_from(image.width()).map_err(x11_error)?;
        let height = u16::try_from(image.height()).map_err(x11_error)?;
        if width == 0 || height == 0 || width > 8192 || height > 8192 {
            return Err(Error::new("Invalid XWayland overlay frame dimensions"));
        }
        if self.size != (width, height) {
            let pixmap = self.conn.generate_id().map_err(x11_error)?;
            self.conn
                .create_pixmap(32, pixmap, self.window, width, height)
                .map_err(x11_error)?
                .check()
                .map_err(x11_error)?;
            if let Some(old) = self.pixmap.replace(pixmap) {
                self.conn.free_pixmap(old).map_err(x11_error)?;
            }
            // Read root dimensions when the surface size changes, including after a monitor resize.
            let bounds = self
                .conn
                .get_geometry(self.root)
                .map_err(x11_error)?
                .reply()
                .map_err(x11_error)?;
            (self.screen_width, self.screen_height) = (bounds.width, bounds.height);
            let x = self.screen_width.saturating_sub(width).saturating_sub(12);
            let y = 12.min(self.screen_height.saturating_sub(height));
            self.conn
                .configure_window(
                    self.window,
                    &xproto::ConfigureWindowAux::new()
                        .x(i32::from(x))
                        .y(i32::from(y))
                        .width(u32::from(width))
                        .height(u32::from(height)),
                )
                .map_err(x11_error)?
                .check()
                .map_err(x11_error)?;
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
                let premultiply = |channel| ((u16::from(channel) * alpha + 127) / 255) as u8;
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
            Ok(())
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
