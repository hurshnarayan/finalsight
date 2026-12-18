use std::collections::BTreeMap;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use super::*;

const SHORTCUTS: &CStr = c"org.freedesktop.portal.GlobalShortcuts";

pub struct PortalShortcut {
    pub id: &'static str,
    pub label: &'static str,
    pub preferred_trigger: String,
}

pub enum PortalShortcutEvent {
    Activated(String),
    Bindings(BTreeMap<String, String>),
    Unavailable(Error),
}

/// Keep the registered GIO session-bus connection alive for both portal workers.
pub struct PortalIdentity {
    _bus: Bus,
}

impl PortalIdentity {
    pub fn register(app_id: &str) -> Result<Self> {
        let bus = Bus::connect()?;
        bus.call(
            DESKTOP,
            c"org.freedesktop.host.portal.Registry",
            c"Register",
            &format!("({}, @a{{sv}} {{}})", quote(app_id)),
            c"()",
        )?;
        Ok(Self { _bus: bus })
    }
}

pub struct PortalShortcuts {
    context: Arc<Context>,
    worker: Option<JoinHandle<()>>,
}

impl PortalShortcuts {
    pub fn start(
        shortcuts: Vec<PortalShortcut>,
        report: impl Fn(PortalShortcutEvent) + Send + 'static,
    ) -> Result<Self> {
        let context = Arc::new(Context::new()?);
        let worker_context = Arc::clone(&context);
        let worker = thread::Builder::new()
            .name("finalsight-gnome-shortcuts".into())
            .spawn(move || {
                worker_context.with_default(|| {
                    if let Err(error) = listen(&worker_context, &shortcuts, &report) {
                        report(PortalShortcutEvent::Unavailable(error));
                    }
                });
            })
            .map_err(portal_error)?;
        Ok(Self {
            context,
            worker: Some(worker),
        })
    }

    pub fn probe() -> Result<()> {
        let version = Bus::connect()?.call(
            DESKTOP,
            c"org.freedesktop.DBus.Properties",
            c"Get",
            "('org.freedesktop.portal.GlobalShortcuts', 'version')",
            c"(v)",
        )?;
        if version.child(0)?.unbox()?.uint()? == 0 {
            return Err(Error::new("GNOME global shortcuts are unavailable"));
        }
        Ok(())
    }
}

impl Drop for PortalShortcuts {
    fn drop(&mut self) {
        self.context.stop();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn listen(
    context: &Context,
    shortcuts: &[PortalShortcut],
    report: &dyn Fn(PortalShortcutEvent),
) -> Result<()> {
    let session = Session::create(context, SHORTCUTS)?;
    let state = Listener {
        context,
        report,
        session: &session,
    };
    let _activated = state.subscribe(SHORTCUTS, c"Activated");
    let _changed = state.subscribe(SHORTCUTS, c"ShortcutsChanged");
    let _closed = state.subscribe(c"org.freedesktop.portal.Session", c"Closed");
    let entries = shortcuts
        .iter()
        .map(|shortcut| {
            format!(
                "({}, {{'description': <{}>, 'preferred_trigger': <{}>}})",
                quote(shortcut.id),
                quote(shortcut.label),
                quote(&shortcut.preferred_trigger),
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let bound = session
        .bus
        .request(context, SHORTCUTS, c"BindShortcuts", |token| {
            format!(
                "(objectpath '{}', @a(sa{{sv}}) [{}], '', {{'handle_token': <'{token}'>}})",
                session.path.to_string_lossy(),
                entries
            )
        })?;
    report(PortalShortcutEvent::Bindings(bindings(
        &bound.lookup(c"shortcuts")?,
    )?));
    while context.iterate() {}
    Ok(())
}

fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn bindings(list: &Variant) -> Result<BTreeMap<String, String>> {
    if !list.is(c"a(sa{sv})") {
        return Err(Error::new("The portal supplied an invalid shortcut list"));
    }
    // SAFETY: The signature above identifies a container, and list remains live.
    let count = unsafe { g_variant_n_children(list.raw()) };
    let mut shortcuts = BTreeMap::new();
    for index in 0..count {
        let entry = list.child(index)?;
        let id = entry.child(0)?.string()?;
        if let Ok(trigger) = entry
            .child(1)?
            .lookup(c"trigger_description")
            .and_then(|v| v.string())
        {
            if !trigger.is_empty() {
                shortcuts.insert(id, trigger);
            }
        }
    }
    Ok(shortcuts)
}

struct Listener<'a> {
    context: &'a Context,
    report: &'a dyn Fn(PortalShortcutEvent),
    session: &'a Session,
}

impl Listener<'_> {
    fn subscribe(&self, interface: &CStr, member: &CStr) -> Subscription<'_> {
        let path = if interface == SHORTCUTS {
            DESKTOP
        } else {
            &self.session.path
        };
        // SAFETY: The subscription borrows the listener and session, and is removed before
        // either is dropped. The context dispatches callbacks only on the listening thread.
        let id = unsafe {
            g_dbus_connection_signal_subscribe(
                self.session.bus.0.raw(),
                PORTAL.as_ptr(),
                interface.as_ptr(),
                member.as_ptr(),
                path.as_ptr(),
                null(),
                0,
                signaled,
                std::ptr::from_ref(self).cast_mut().cast(),
                None,
            )
        };
        Subscription {
            bus: &self.session.bus,
            id,
        }
    }
}

extern "C" fn signaled(
    _: Ptr,
    _: *const c_char,
    _: *const c_char,
    _: *const c_char,
    member: *const c_char,
    value: Ptr,
    data: Ptr,
) {
    // SAFETY: GLib supplies a live member and payload, and the subscription retains
    // the listener's borrow while callbacks are dispatched on this thread.
    let (listener, member, value) = unsafe {
        (
            &*data.cast::<Listener<'_>>(),
            CStr::from_ptr(member),
            Variant::returned(g_variant_ref(value), null_mut()),
        )
    };
    let Ok(value) = value else { return };
    if member == c"Closed" {
        (listener.report)(PortalShortcutEvent::Unavailable(Error::new(
            "GNOME closed the shortcut session",
        )));
        listener.context.stop();
        return;
    }
    let activation = member == c"Activated" && value.is(c"(osta{sv})");
    let changed = member == c"ShortcutsChanged" && value.is(c"(oa(sa{sv}))");
    if !activation && !changed {
        return;
    }
    // The first argument is a D-Bus object path. Validate the session on the
    // typed payload because GLib's positional matching targets string arguments.
    if !value
        .child(0)
        .and_then(|v| v.string())
        .is_ok_and(|session| session.as_bytes() == listener.session.path.as_bytes())
    {
        return;
    }
    if activation {
        if let Ok(id) = value.child(1).and_then(|v| v.string()) {
            (listener.report)(PortalShortcutEvent::Activated(id));
        }
    } else if let Ok(keys) = value.child(1).and_then(|v| bindings(&v)) {
        (listener.report)(PortalShortcutEvent::Bindings(keys));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_list_only_reports_assigned_bindings() {
        let list = Variant::parse(
            "[('hide', {'trigger_description': <'Press <Shift><Alt>x'>}), ('copy', @a{sv} {})]",
        )
        .unwrap();
        let shortcuts = bindings(&list).unwrap();
        assert_eq!(shortcuts.len(), 1);
        assert_eq!(shortcuts["hide"], "Press <Shift><Alt>x");
    }
}
