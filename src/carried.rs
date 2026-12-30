//! What goes by the app's ID, taken over from the one before: the user's own login item, and their choice of the
//! markup window as the app that opens pictures. Settings and logs are in folders named after the package.

use cosmic_ext_new_id::{LoginItem, carry_login_item, rename_default_app, xdg};

/// The ID up to version 0.2.3, and its markup window's.
const BEFORE: &str = "io.github.prestonbrown.cosmic-ext-astrograph";
const EDITOR_BEFORE: &str = "io.github.prestonbrown.cosmic-ext-astrograph.editor";

pub const APP_ID: &str = "dev.kuiperbelt.Astrograph";
pub const EDITOR_ID: &str = "dev.kuiperbelt.Astrograph.Editor";

/// Call first in every program of the app. False: this is the service, started at login although the user has turned
/// that off under the earlier ID, and it has to end.
pub fn take_over(args: &[&str]) -> bool {
    let Some(config) = xdg("XDG_CONFIG_HOME", ".config") else {
        return true;
    };
    if let Err(e) = rename_default_app(&config, EDITOR_BEFORE, EDITOR_ID) {
        cosmic_ext_log::warning!(
            "default-app-not-carried",
            "The default app of the earlier version was not taken over: {e}"
        );
    }
    // Every program of the app comes here, so only a login before any other start finds the item still to be taken
    // over: a service that a shortcut starts never ends here.
    match carry_login_item(&config, BEFORE, APP_ID) {
        Ok(LoginItem::Off) => args != ["serve"],
        Ok(_) => true,
        Err(e) => {
            cosmic_ext_log::warning!(
                "login-item-not-carried",
                "The login item of the earlier version was not taken over: {e}"
            );
            true
        }
    }
}
