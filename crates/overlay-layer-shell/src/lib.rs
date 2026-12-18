//! Wayland overlay backend for finalsight.

#![cfg(target_os = "linux")]

use arboard::Clipboard;
use finalsight_core::{Error, MonitorId, Overlay, Result, RgbaImage};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry,
    delegate_seat, delegate_shm,
    output::{OutputHandler, OutputState},
    reexports::client::{
        globals::registry_queue_init,
        protocol::{
            wl_output::{self, WlOutput},
            wl_pointer::WlPointer,
            wl_seat::WlSeat,
            wl_shm, wl_surface,
        },
        Connection, Proxy, QueueHandle,
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
        Capability, SeatHandler, SeatState,
    },
    shell::{
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        WaylandSurface,
    },
    shm::{
        slot::{Buffer, SlotPool},
        Shm, ShmHandler,
    },
};

pub use smithay_client_toolkit::reexports::{calloop, calloop_wayland_source::WaylandSource};

pub const NAMESPACE: &str = "lens";
const BUFFER_COUNT: usize = 3;

pub enum PointerInput {
    Click(f32, f32),
    Hover(Option<(f32, f32)>),
    Scroll(f32),
}

pub struct WaylandOverlay {
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    queue: QueueHandle<Self>,
    target: Option<WlOutput>,
    capture_supported: bool,
    clipboard_supported: bool,
    layer: Option<LayerSurface>,
    size: (u32, u32),
    configured: bool,
    closed: bool,
    click_through: bool,
    pool: SlotPool,
    buffers: Vec<Buffer>,
    pending: Option<RgbaImage>,
    pointers: Vec<(WlSeat, WlPointer)>,
    inputs: Vec<PointerInput>,
    clipboard: Option<Clipboard>,
}

impl WaylandOverlay {
    pub fn connect(output_name: &str) -> Result<(Self, WaylandSource<Self>)> {
        let conn = Connection::connect_to_env()
            .map_err(|err| platform_error("Connect to Wayland", err))?;
        let (globals, mut events) = registry_queue_init(&conn)
            .map_err(|err| platform_error("Read Wayland globals", err))?;
        let queue = events.handle();
        let compositor = CompositorState::bind(&globals, &queue)
            .map_err(|err| platform_error("Bind wl_compositor", err))?;
        let layer_shell = LayerShell::bind(&globals, &queue)
            .map_err(|err| platform_error("Bind layer-shell", err))?;
        let shm = Shm::bind(&globals, &queue).map_err(|err| platform_error("Bind wl_shm", err))?;
        let pool = SlotPool::new(4096, &shm)
            .map_err(|err| platform_error("Allocate Wayland buffer pool", err))?;
        let (capture_supported, clipboard_supported) = globals.contents().with_list(|list| {
            let has = |interface| list.iter().any(|global| global.interface == interface);
            (
                has("zwlr_screencopy_manager_v1")
                    || (has("ext_image_copy_capture_manager_v1")
                        && has("ext_output_image_capture_source_manager_v1")),
                has("ext_data_control_manager_v1") || has("zwlr_data_control_manager_v1"),
            )
        });
        let mut overlay = Self {
            registry: RegistryState::new(&globals),
            outputs: OutputState::new(&globals, &queue),
            seats: SeatState::new(&globals, &queue),
            compositor,
            layer_shell,
            shm,
            queue,
            target: None,
            capture_supported,
            clipboard_supported,
            layer: None,
            size: (0, 0),
            configured: false,
            closed: false,
            click_through: false,
            pool,
            buffers: Vec::with_capacity(BUFFER_COUNT),
            pending: None,
            pointers: Vec::new(),
            inputs: Vec::new(),
            clipboard: None,
        };
        events
            .roundtrip(&mut overlay)
            .map_err(|err| platform_error("Read Wayland output names", err))?;
        overlay.target = overlay.outputs.outputs().find(|output| {
            overlay
                .outputs
                .info(output)
                .and_then(|info| info.name)
                .as_deref()
                == Some(output_name)
        });
        if overlay.target.is_none() {
            return Err(Error::new(format!(
                "Wayland output {output_name} is unavailable"
            )));
        }
        Ok((overlay, WaylandSource::new(conn, events)))
    }

    pub fn monitor(&self) -> MonitorId {
        let id = self
            .target
            .as_ref()
            .expect("connected overlay has an output")
            .id();
        MonitorId(u64::from(id.protocol_id()))
    }

    pub fn capture_supported(&self) -> bool {
        self.capture_supported
    }

    pub fn clipboard_supported(&self) -> bool {
        self.clipboard_supported
    }

    pub fn closed(&self) -> bool {
        self.closed
    }

    pub fn take_input(&mut self) -> Vec<PointerInput> {
        std::mem::take(&mut self.inputs)
    }

    pub fn copy_text(&mut self, text: String) -> Result<()> {
        if !self.clipboard_supported {
            return Err(Error::new(
                "The compositor does not offer Wayland clipboard data control",
            ));
        }
        if self.clipboard.is_none() {
            self.clipboard =
                Some(Clipboard::new().map_err(|err| platform_error("Open clipboard", err))?);
        }
        self.clipboard
            .as_mut()
            .expect("opened clipboard")
            .set_text(text)
            .map_err(|err| platform_error("Copy code", err))
    }

    pub fn present(&mut self) -> Result<()> {
        let (Some(layer), Some(frame)) = (&self.layer, &self.pending) else {
            return Ok(());
        };
        if !self.configured {
            return Ok(());
        }

        let (width, height) = (frame.width() as i32, frame.height() as i32);
        let free_index = self
            .buffers
            .iter()
            .position(|buffer| self.pool.canvas(buffer).is_some());
        let (buffer, canvas) = if let Some(index) = free_index {
            let buffer = &self.buffers[index];
            (
                buffer,
                self.pool.canvas(buffer).expect("free Wayland buffer"),
            )
        } else if self.buffers.len() < BUFFER_COUNT {
            let (buffer, canvas) = self
                .pool
                .create_buffer(width, height, width * 4, wl_shm::Format::Argb8888)
                .map_err(|err| platform_error("Create Wayland frame buffer", err))?;
            self.buffers.push(buffer);
            (self.buffers.last().expect("added Wayland buffer"), canvas)
        } else {
            return Ok(());
        };

        for (rgba, pixel) in frame.chunks_exact(4).zip(canvas.chunks_exact_mut(4)) {
            let alpha = u32::from(rgba[3]);
            let premultiply = |component| (u32::from(component) * alpha + 127) / 255;
            let argb = (alpha << 24)
                | (premultiply(rgba[0]) << 16)
                | (premultiply(rgba[1]) << 8)
                | premultiply(rgba[2]);
            pixel.copy_from_slice(&argb.to_ne_bytes());
        }
        buffer
            .attach_to(layer.wl_surface())
            .map_err(|err| platform_error("Attach Wayland frame buffer", err))?;
        // Damage in surface coordinates, which match this buffer's scale of one.
        layer.wl_surface().damage(0, 0, width, height);
        layer.commit();
        self.pending = None;
        Ok(())
    }

    fn apply_input_region(&self, layer: &LayerSurface) -> Result<()> {
        if self.click_through {
            let region = Region::new(&self.compositor)
                .map_err(|err| platform_error("Create empty Wayland input region", err))?;
            layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
        } else {
            layer.wl_surface().set_input_region(None);
        }
        Ok(())
    }
}

impl Overlay for WaylandOverlay {
    fn show(&mut self, content: &RgbaImage) -> Result<()> {
        let size = content.dimensions();
        if size.0 == 0 || size.1 == 0 || size.0 > 8192 || size.1 > 8192 {
            return Err(Error::new("Invalid Wayland overlay frame dimensions"));
        }
        if self.closed {
            return Err(Error::new("The compositor closed the overlay output"));
        }
        if self.size != size {
            self.hide()?;
            self.buffers.clear();
            self.size = size;
        }
        if self.layer.is_none() {
            let surface = self.compositor.create_surface(&self.queue);
            let layer = self.layer_shell.create_layer_surface(
                &self.queue,
                surface,
                Layer::Overlay,
                Some(NAMESPACE),
                self.target.as_ref(),
            );
            layer.set_anchor(Anchor::TOP | Anchor::RIGHT);
            layer.set_exclusive_zone(0);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.set_margin(12, 12, 0, 0);
            layer.set_size(size.0, size.1);
            self.apply_input_region(&layer)?;
            layer.commit();
            self.layer = Some(layer);
        }
        self.pending = Some(content.clone());
        self.present()
    }

    fn hide(&mut self) -> Result<()> {
        self.layer = None;
        self.configured = false;
        self.pending = None;
        self.inputs.clear();
        Ok(())
    }

    fn set_click_through(&mut self, enabled: bool) -> Result<()> {
        self.click_through = enabled;
        if let Some(layer) = &self.layer {
            self.apply_input_region(layer)?;
            layer.commit();
        }
        Ok(())
    }
}

impl LayerShellHandler for WaylandOverlay {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if self
            .layer
            .as_ref()
            .is_some_and(|active| active.wl_surface() == layer.wl_surface())
        {
            self.closed = true;
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        _: LayerSurfaceConfigure,
        _: u32,
    ) {
        if self
            .layer
            .as_ref()
            .is_some_and(|active| active.wl_surface() == layer.wl_surface())
        {
            self.configured = true;
        }
    }
}

impl CompositorHandler for WaylandOverlay {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &WlOutput,
    ) {
    }
}

impl OutputHandler for WaylandOverlay {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        if self.target.as_ref() == Some(&output) {
            self.closed = true;
        }
    }
}

impl SeatHandler for WaylandOverlay {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
    fn new_capability(
        &mut self,
        _: &Connection,
        queue: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            if let Ok(pointer) = self.seats.get_pointer(queue, &seat) {
                self.pointers.push((seat, pointer));
            }
        }
    }
    fn remove_capability(
        &mut self,
        connection: &Connection,
        queue: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            self.remove_seat(connection, queue, seat);
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: WlSeat) {
        if let Some(index) = self.pointers.iter().position(|(owner, _)| *owner == seat) {
            let (_, pointer) = self.pointers.swap_remove(index);
            if pointer.version() >= 3 {
                pointer.release();
            }
        }
    }
}

impl PointerHandler for WaylandOverlay {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlPointer,
        events: &[PointerEvent],
    ) {
        let Some(layer) = &self.layer else {
            return;
        };
        if self.click_through {
            return;
        }
        for event in events
            .iter()
            .filter(|event| &event.surface == layer.wl_surface())
        {
            match event.kind {
                PointerEventKind::Press { button: 0x110, .. } => {
                    self.inputs.push(PointerInput::Click(
                        event.position.0 as f32,
                        event.position.1 as f32,
                    ));
                }
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    self.inputs.push(PointerInput::Hover(Some((
                        event.position.0 as f32,
                        event.position.1 as f32,
                    ))));
                }
                PointerEventKind::Leave { .. } => self.inputs.push(PointerInput::Hover(None)),
                PointerEventKind::Axis { vertical, .. } => {
                    let delta = if vertical.absolute != 0.0 {
                        vertical.absolute as f32
                    } else {
                        vertical.discrete as f32 * 48.0
                    };
                    if delta != 0.0 {
                        self.inputs.push(PointerInput::Scroll(delta));
                    }
                }
                _ => {}
            }
        }
    }
}

impl ShmHandler for WaylandOverlay {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for WaylandOverlay {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(WaylandOverlay);
delegate_layer!(WaylandOverlay);
delegate_output!(WaylandOverlay);
delegate_pointer!(WaylandOverlay);
delegate_registry!(WaylandOverlay);
delegate_seat!(WaylandOverlay);
delegate_shm!(WaylandOverlay);

fn platform_error(action: &str, error: impl std::fmt::Display) -> Error {
    Error::new(format!("{action}. {error}"))
}
