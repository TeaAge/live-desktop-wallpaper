// Keeps the Windmill wallpaper window under every other window, including the desktop icons.
// The program also does this on its own, but only a few times a second.
import Meta from 'gi://Meta';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

export default class WindmillExtension extends Extension {
    enable() {
        this._restacked = global.display.connect('restacked', () => this._lower());
        this._lower();
    }

    disable() {
        global.display.disconnect(this._restacked);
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
