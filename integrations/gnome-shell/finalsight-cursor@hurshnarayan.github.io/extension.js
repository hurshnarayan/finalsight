import Gio from 'gi://Gio';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const service = 'io.github.hurshnarayan.Finalsight.Cursor';
const path = '/io/github/hurshnarayan/Finalsight/Cursor';
const interfaceXml = `<node>
  <interface name="${service}">
    <method name="GetPosition">
      <arg name="x" type="i" direction="out"/>
      <arg name="y" type="i" direction="out"/>
      <arg name="width" type="i" direction="out"/>
      <arg name="height" type="i" direction="out"/>
    </method>
  </interface>
</node>`;

export default class FinalsightCursor extends Extension {
    enable() {
        const bus = Gio.DBus.session;
        this._object = Gio.DBusExportedObject.wrapJSObject(interfaceXml, this);
        this._object.export(bus, path);
        this._owner = Gio.bus_own_name_on_connection(bus, service,
            Gio.BusNameOwnerFlags.NONE, null, null);
    }

    disable() {
        Gio.bus_unown_name(this._owner);
        this._object.unexport();
        this._owner = null;
        this._object = null;
    }

    GetPosition() {
        const [x, y] = global.get_pointer();
        return [x, y, global.screen_width, global.screen_height];
    }
}
