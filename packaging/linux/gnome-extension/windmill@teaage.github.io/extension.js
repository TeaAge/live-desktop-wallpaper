// Two things the program cannot do on its own:
// - keep the wallpaper window under every other window, including the desktop icons (the program
//   also does this, but only a few times a second);
// - tell it which monitors are covered: over X11 it does not see native Wayland windows.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// State: "left,top,width,height,covered,open;..." (one entry per monitor) "|desktop focused".
// An empty string means that nothing is reported any more.
const INTERFACE = `<node><interface name="io.github.teaage.Windmill">
  <method name="GetState"><arg type="s" direction="out"/></method>
  <signal name="Changed"><arg type="s"/></signal>
</interface></node>`;

const TYPES = [Meta.WindowType.NORMAL, Meta.WindowType.DIALOG, Meta.WindowType.MODAL_DIALOG, Meta.WindowType.UTILITY];

// What is left of rectangle a without b.
function subtract(a, b) {
    if (b.x >= a.x + a.width || b.x + b.width <= a.x || b.y >= a.y + a.height || b.y + b.height <= a.y)
        return [a];
    const top = Math.max(a.y, b.y), bottom = Math.min(a.y + a.height, b.y + b.height);
    return [
        {x: a.x, y: a.y, width: a.width, height: top - a.y},
        {x: a.x, y: bottom, width: a.width, height: a.y + a.height - bottom},
        {x: a.x, y: top, width: b.x - a.x, height: bottom - top},
        {x: b.x + b.width, y: top, width: a.x + a.width - b.x - b.width, height: bottom - top},
    ].filter(r => r.width > 0 && r.height > 0);
}

export default class WindmillExtension extends Extension {
    enable() {
        this._signals = [];
        const on = (object, name, callback) => this._signals.push([object, object.connect(name, callback)]);
        on(global.display, 'restacked', () => {
            this._lower();
            this._later();
        });
        for (const name of ['notify::focus-window', 'in-fullscreen-changed', 'grab-op-end'])
            on(global.display, name, () => this._later());
        for (const name of ['size-changed', 'minimize', 'unminimize', 'map', 'destroy', 'switch-workspace'])
            on(global.window_manager, name, () => this._later());
        on(Main.layoutManager, 'monitors-changed', () => this._later());
        this._state = '';
        this._dbus = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
        this._dbus.export(Gio.DBus.session, '/io/github/teaage/Windmill');
        this._lower();
        this._report();
    }

    disable() {
        this._signals.forEach(([object, id]) => object.disconnect(id));
        this._signals = [];
        if (this._timeout)
            GLib.source_remove(this._timeout);
        this._timeout = 0;
        this._send('');
        this._dbus.unexport();
        this._dbus = null;
    }

    GetState() {
        return this._state;
    }

    // Many signals arrive together, and sizes settle only after them.
    _later() {
        if (this._timeout)
            return;
        this._timeout = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 250, () => {
            this._timeout = 0;
            this._report();
            return GLib.SOURCE_REMOVE;
        });
    }

    _report() {
        const workspace = global.workspace_manager.get_active_workspace();
        const windows = global.get_window_actors().map(a => a.meta_window).filter(w => w &&
            TYPES.includes(w.get_window_type()) && !w.minimized && w.located_on_workspace(workspace));
        const monitors = Main.layoutManager.monitors.map((m, i) => {
            const here = windows.filter(w => w.get_monitor() === i);
            // The panel is never covered by a window, so several windows only have to fill the rest.
            let free = [workspace.get_work_area_for_monitor(i)];
            let covered = false;
            for (const w of here) {
                // GNOME 49 replaced the two properties with is_maximized().
                const maximized = w.is_maximized ? w.is_maximized() : w.maximized_horizontally && w.maximized_vertically;
                covered ||= maximized || w.is_fullscreen();
                free = free.flatMap(f => subtract(f, w.get_frame_rect()));
            }
            covered ||= free.length === 0;
            return [m.x, m.y, m.width, m.height, covered ? 1 : 0, here.length].join(',');
        });
        const focus = global.display.focus_window;
        this._send(`${monitors.join(';')}|${focus && TYPES.includes(focus.get_window_type()) ? 0 : 1}`);
    }

    _send(state) {
        if (state === this._state)
            return;
        this._state = state;
        this._dbus.emit_signal('Changed', new GLib.Variant('(s)', [state]));
    }

    _lower() {
        // Bottom to top. get_window_actors() leaves out the desktop-icon windows.
        const windows = global.window_group.get_children().map(a => a.meta_window).filter(w => w);
        const ours = w => w.get_wm_class() === 'Windmill' && w.get_window_type() === Meta.WindowType.DESKTOP;
        const firstOther = windows.findIndex(w => !ours(w));
        if (firstOther < 0)
            return;
        // Anything of ours above another window moves down; the signal then finds nothing to do.
        windows.slice(firstOther).filter(ours).forEach(w => w.lower());
    }
}
