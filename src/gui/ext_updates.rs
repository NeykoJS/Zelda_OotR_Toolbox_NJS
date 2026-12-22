//! Updates: the signed updater arrives in stage 3 of the Rust version.
use super::app::App;

pub fn check_for_updates(app: &mut App, silent: bool) {
    if !silent {
        app.notify(format!("Version {} : les nouvelles versions sont sur github.com/NeykoJS/Zelda_OotR_Toolbox_NJS/releases.", crate::paths::VERSION));
    }
}
