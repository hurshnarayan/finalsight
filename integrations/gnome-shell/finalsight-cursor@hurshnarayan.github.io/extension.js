import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Meta from 'gi://Meta';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const SERVICE = 'io.github.hurshnarayan.Finalsight.Cursor';
const OBJECT_PATH = '/io/github/hurshnarayan/Finalsight/Cursor';
const STEALTH_INTERFACE = 'io.github.hurshnarayan.Finalsight.Stealth';

const INTERFACE_XML = `<node>
  <interface name="${SERVICE}">
    <method name="GetPosition">
      <arg name="x" type="i" direction="out"/>
      <arg name="y" type="i" direction="out"/>
      <arg name="width" type="i" direction="out"/>
      <arg name="height" type="i" direction="out"/>
    </method>
  </interface>
  <interface name="${STEALTH_INTERFACE}">
    <method name="RegisterClient">
      <arg name="sender" type="s" direction="in"/>
      <arg name="wm_class" type="s" direction="in"/>
      <arg name="enable_layer2" type="b" direction="in"/>
      <arg name="ok" type="b" direction="out"/>
    </method>
    <method name="SetAutoHide">
      <arg name="enabled" type="b" direction="in"/>
    </method>
    <method name="SetLayer3Active">
      <arg name="active" type="b" direction="in"/>
    </method>
    <method name="SetCaptureKindHint">
      <arg name="kind" type="s" direction="in"/>
    </method>
    <method name="Peek">
      <arg name="seconds" type="u" direction="in"/>
      <arg name="peeking" type="b" direction="out"/>
    </method>
    <method name="GetState">
      <arg name="running" type="b" direction="out"/>
      <arg name="session_type" type="s" direction="out"/>
      <arg name="capture_kind" type="s" direction="out"/>
      <arg name="hidden" type="b" direction="out"/>
      <arg name="active_layer" type="s" direction="out"/>
      <arg name="peeking" type="b" direction="out"/>
      <arg name="layer2_active" type="b" direction="out"/>
    </method>
    <signal name="StateChanged">
      <arg name="capture_kind" type="s"/>
      <arg name="hidden" type="b"/>
      <arg name="active_layer" type="s"/>
      <arg name="peeking" type="b"/>
    </signal>
  </interface>
</node>`;

const FinalsightStageOnlyEffect = GObject.registerClass(
class FinalsightStageOnlyEffect extends Clutter.Effect {
    _init(isStagePaintingFn) {
        super._init();
        this._isStagePainting = isStagePaintingFn;
    }

    vfunc_paint(nodeOrContext, paintContext, flags) {
        if (!this._isStagePainting()) {
            return;
        }
        try {
            if (paintContext !== undefined) {
                super.vfunc_paint(nodeOrContext, paintContext, flags);
            } else {
                this.get_actor()?.continue_paint(nodeOrContext);
            }
        } catch {
            // Avoid wedging stage paint if a future Mutter changes Clutter.Effect parameters.
        }
    }
});

export default class FinalsightCursor extends Extension {
    enable() {
        const bus = Gio.DBus.session;
        this._wayland = Boolean(Meta.is_wayland_compositor?.());
        this._registeredClasses = new Set();
        this._clients = new Map();
        this._effects = new Map();
        this._hiddenActors = new Set();
        this._autoHide = true;
        this._layer3Active = false;
        this._captureKindHint = 'none';
        this._peekTimerId = 0;
        this._peeking = false;
        this._stagePaintDepth = 0;
        this._signals = [];
        this._handles = new Set();
        this._layer2Failed = false;
        this._lastEmitted = null;

        this._object = Gio.DBusExportedObject.wrapJSObject(INTERFACE_XML, this);
        this._object.export(bus, OBJECT_PATH);
        this._owner = Gio.bus_own_name_on_connection(
            bus,
            SERVICE,
            Gio.BusNameOwnerFlags.NONE,
            null,
            null,
        );

        const stage = global.stage;
        if (stage) {
            this._connectSignal(stage, 'before-paint', () => {
                this._stagePaintDepth += 1;
            });
            this._connectSignal(stage, 'after-paint', () => {
                this._stagePaintDepth = Math.max(0, this._stagePaintDepth - 1);
            });
            this._connectSignal(stage, 'actor-added', () => this._syncActors());
        }

        if (global.display) {
            this._connectSignal(global.display, 'window-created', () => this._syncActors());
        }

        this._watchIndicator(Main.panel?.statusArea?.screenSharing);
        this._watchIndicator(Main.panel?.statusArea?.screenRecording);

        const controller = global.backend?.get_remote_access_controller?.();
        if (controller) {
            this._connectSignal(controller, 'new-handle', (_ctrl, handle) => {
                this._trackHandle(handle);
            });
        }

        this._nameWatchId = bus.signal_subscribe(
            'org.freedesktop.DBus',
            'org.freedesktop.DBus',
            'NameOwnerChanged',
            '/org/freedesktop/DBus',
            null,
            Gio.DBusSignalFlags.NONE,
            (_conn, _sender, _path, _iface, _sig, params) => {
                const [name, _oldOwner, newOwner] = params.deepUnpack();
                if (!newOwner && this._clients.has(name)) {
                    this._unregisterSender(name);
                }
            },
        );

        this._syncActors();
    }

    disable() {
        const bus = Gio.DBus.session;
        if (this._nameWatchId) {
            bus.signal_unsubscribe(this._nameWatchId);
            this._nameWatchId = 0;
        }
        this._cancelPeek();

        for (const [obj, id] of this._signals) {
            try {
                obj.disconnect(id);
            } catch {
                // Target may already be destroyed during shutdown.
            }
        }
        this._signals = [];
        this._handles.clear();

        for (const [actor, effect] of this._effects) {
            try {
                actor.remove_effect(effect);
            } catch {
                // Ignore destroyed actors.
            }
        }
        this._effects.clear();

        for (const actor of this._hiddenActors) {
            try {
                actor.show();
            } catch {
                // Ignore destroyed actors.
            }
        }
        this._hiddenActors.clear();
        this._registeredClasses.clear();
        this._clients.clear();
        this._stagePaintDepth = 0;

        if (this._owner) {
            Gio.bus_unown_name(this._owner);
            this._owner = 0;
        }
        if (this._object) {
            this._object.unexport();
            this._object = null;
        }
    }

    GetPosition() {
        const [x, y] = global.get_pointer();
        return [x, y, global.screen_width, global.screen_height];
    }

    RegisterClient(sender, wmClass, enableLayer2) {
        if (!sender || !wmClass) {
            return false;
        }
        let entry = this._clients.get(sender);
        if (!entry) {
            entry = {classes: new Set(), enableLayer2: Boolean(enableLayer2)};
            this._clients.set(sender, entry);
        }
        entry.classes.add(wmClass);
        entry.enableLayer2 = entry.enableLayer2 || Boolean(enableLayer2);
        this._rebuildClasses();
        this._syncActors();
        return true;
    }

    SetAutoHide(enabled) {
        this._autoHide = Boolean(enabled);
        this._syncActors();
    }

    SetLayer3Active(active) {
        this._layer3Active = Boolean(active);
        this._syncActors();
    }

    SetCaptureKindHint(kind) {
        const normalized = ['none', 'monitor', 'window', 'unknown'].includes(kind)
            ? kind
            : 'unknown';
        this._captureKindHint = normalized;
        this._syncActors();
    }

    Peek(seconds) {
        const kind = this._detectCaptureKind();
        if (kind === 'none' || kind === 'window' || this._layer3Active || !this._autoHide) {
            return false;
        }
        const duration = Math.max(1, Math.min(30, Number(seconds) || 5));
        this._cancelPeek();
        this._peeking = true;
        this._syncActors();
        this._peekTimerId = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, duration, () => {
            this._peekTimerId = 0;
            this._peeking = false;
            this._syncActors();
            return GLib.SOURCE_REMOVE;
        });
        return true;
    }

    GetState() {
        const sessionType = this._wayland ? 'wayland' : 'x11';
        const captureKind = this._detectCaptureKind();
        const hidden = this._shouldHideFor(captureKind);
        const layer2Active = this._layer2Active();
        const activeLayer = this._activeLayer(layer2Active);
        return [true, sessionType, captureKind, hidden, activeLayer, this._peeking, layer2Active];
    }

    _unregisterSender(sender) {
        this._clients.delete(sender);
        this._rebuildClasses();
        if (this._clients.size === 0) {
            this._layer3Active = false;
            this._captureKindHint = 'none';
            this._cancelPeek();
            this._restoreAllActors();
        } else {
            this._syncActors();
        }
    }

    _rebuildClasses() {
        this._registeredClasses.clear();
        for (const entry of this._clients.values()) {
            for (const cls of entry.classes) {
                this._registeredClasses.add(cls);
            }
        }
    }

    _connectSignal(obj, signalName, handler) {
        const id = obj.connect(signalName, handler);
        this._signals.push([obj, id]);
    }

    _watchIndicator(indicator) {
        if (!indicator) {
            return;
        }
        this._connectSignal(indicator, 'notify::visible', () => this._syncActors());
    }

    _trackHandle(handle) {
        if (!handle) {
            return;
        }
        this._handles.add(handle);
        this._connectSignal(handle, 'stopped', () => {
            this._handles.delete(handle);
            this._syncActors();
        });
        this._syncActors();
    }

    _cancelPeek() {
        if (this._peekTimerId) {
            GLib.Source.remove(this._peekTimerId);
            this._peekTimerId = 0;
        }
        this._peeking = false;
    }

    _indicatorVisible() {
        const sharing = Main.panel?.statusArea?.screenSharing;
        const recording = Main.panel?.statusArea?.screenRecording;
        return Boolean(sharing?.visible || recording?.visible || this._handles.size > 0);
    }

    _detectCaptureKind() {
        if (!this._indicatorVisible()) {
            return 'none';
        }
        // Check active Meta.RemoteAccessHandles when Mutter exposes handle source properties.
        if (this._handles.size > 0) {
            let sawWindowOnly = true;
            let sawMonitorOrArea = false;
            for (const handle of this._handles) {
                try {
                    if (typeof handle.is_recording === 'boolean' && handle.is_recording) {
                        sawMonitorOrArea = true;
                        sawWindowOnly = false;
                    }
                    const sourceType = handle.source_type ?? handle.get_source_type?.();
                    if (typeof sourceType === 'number') {
                        // xdg-desktop-portal: 1=MONITOR, 2=WINDOW, 4=VIRTUAL
                        if (sourceType === 2) {
                            continue;
                        }
                        sawMonitorOrArea = true;
                        sawWindowOnly = false;
                    } else if (this._captureKindHint === 'window') {
                        continue;
                    } else {
                        sawWindowOnly = false;
                    }
                } catch {
                    sawWindowOnly = false;
                }
            }
            if (sawWindowOnly && !sawMonitorOrArea) {
                return 'window';
            }
            if (sawMonitorOrArea) {
                return 'monitor';
            }
        }
        if (this._captureKindHint === 'window' && !Main.panel?.statusArea?.screenRecording?.visible) {
            return 'window';
        }
        if (this._captureKindHint === 'monitor') {
            return 'monitor';
        }
        // Fail safe: capture indicator is active and we cannot confirm single-window share.
        return 'unknown';
    }

    _shouldHideFor(captureKind) {
        if (!this._autoHide || this._layer3Active || this._peeking) {
            return false;
        }
        return captureKind === 'monitor' || captureKind === 'unknown';
    }

    _layer2Requested() {
        if (!this._wayland || this._layer2Failed) {
            return false;
        }
        for (const entry of this._clients.values()) {
            if (entry.enableLayer2) {
                return true;
            }
        }
        return this._registeredClasses.size > 0;
    }

    _layer2Active() {
        return this._layer2Requested() && !this._layer2Failed && this._wayland;
    }

    _activeLayer(layer2Active) {
        if (this._layer3Active && this._wayland) {
            return 'layer3';
        }
        if (this._autoHide && layer2Active) {
            return 'layer1+layer2';
        }
        if (layer2Active) {
            return 'layer2';
        }
        if (this._autoHide) {
            return 'layer1';
        }
        return 'none';
    }

    _actorMatches(actor) {
        const win = actor?.get_meta_window?.();
        if (!win) {
            return false;
        }
        const wmClass = win.get_wm_class?.();
        const wmInstance = win.get_wm_class_instance?.();
        return (
            (wmClass && this._registeredClasses.has(wmClass)) ||
            (wmInstance && this._registeredClasses.has(wmInstance))
        );
    }

    _syncActors() {
        const captureKind = this._detectCaptureKind();
        if (captureKind === 'none' && this._peeking) {
            this._cancelPeek();
        }
        const shouldHide = this._shouldHideFor(captureKind);
        const wantLayer2 = this._layer2Requested();
        const actors = global.get_window_actors?.() ?? [];
        const live = new Set();

        for (const actor of actors) {
            if (!this._actorMatches(actor)) {
                continue;
            }
            live.add(actor);

            if (wantLayer2 && !this._effects.has(actor)) {
                try {
                    const effect = new FinalsightStageOnlyEffect(() => this._stagePaintDepth > 0);
                    actor.add_effect(effect);
                    this._effects.set(actor, effect);
                } catch {
                    this._layer2Failed = true;
                }
            } else if (!wantLayer2 && this._effects.has(actor)) {
                try {
                    actor.remove_effect(this._effects.get(actor));
                } catch {
                    // Ignore destroyed actor.
                }
                this._effects.delete(actor);
            }

            if (shouldHide) {
                if (!this._hiddenActors.has(actor)) {
                    try {
                        actor.hide();
                        this._hiddenActors.add(actor);
                    } catch {
                        // Ignore destroyed actor.
                    }
                }
            } else if (this._hiddenActors.has(actor)) {
                try {
                    actor.show();
                } catch {
                    // Ignore destroyed actor.
                }
                this._hiddenActors.delete(actor);
            }
        }

        for (const actor of Array.from(this._effects.keys())) {
            if (!live.has(actor)) {
                this._effects.delete(actor);
            }
        }
        for (const actor of Array.from(this._hiddenActors)) {
            if (!live.has(actor)) {
                this._hiddenActors.delete(actor);
            }
        }

        this._emitStateChanged(captureKind, shouldHide);
    }

    _restoreAllActors() {
        for (const [actor, effect] of this._effects) {
            try {
                actor.remove_effect(effect);
            } catch {
                // Ignore destroyed actor.
            }
        }
        this._effects.clear();
        for (const actor of this._hiddenActors) {
            try {
                actor.show();
            } catch {
                // Ignore destroyed actor.
            }
        }
        this._hiddenActors.clear();
        this._emitStateChanged('none', false);
    }

    _emitStateChanged(captureKind, hidden) {
        if (!this._object) {
            return;
        }
        const activeLayer = this._activeLayer(this._layer2Active());
        const key = `${captureKind}|${hidden}|${activeLayer}|${this._peeking}`;
        if (key === this._lastEmitted) {
            return;
        }
        this._lastEmitted = key;
        try {
            this._object.emit_signal(
                'StateChanged',
                new GLib.Variant('(sbsb)', [captureKind, hidden, activeLayer, this._peeking]),
            );
        } catch {
            // Ignore shutdown races.
        }
    }
}
