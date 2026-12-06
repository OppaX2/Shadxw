slint::include_modules!();

use slint::ComponentHandle;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ui = NativeLauncher::new()?;

    let weak_for_nav = ui.as_weak();
    ui.on_navigate(move |requested_page| {
        let Some(ui) = weak_for_nav.upgrade() else {
            return;
        };

        let (page, title) = match requested_page.as_str() {
            "play" => ("play", "Spielen"),
            "profiles" => ("profiles", "Profile"),
            "versions" => ("versions", "Versionen"),
            "mods" => ("mods", "Mods"),
            "settings" => ("settings", "Einstellungen"),
            _ => ("play", "Spielen"),
        };

        ui.set_active_page(page.into());
        ui.set_page_title(title.into());
        ui.set_status_text("Native UI aktiv · Backend-Portierung folgt".into());
    });

    let weak_for_action = ui.as_weak();
    ui.on_primary_action(move || {
        if let Some(ui) = weak_for_action.upgrade() {
            ui.set_status_text(
                "Minecraft-Start wird nach der Backend-Portierung aktiviert.".into(),
            );
        }
    });

    let weak_for_ui_action = ui.as_weak();
    ui.on_ui_action(move |action_name| {
        if let Some(ui) = weak_for_ui_action.upgrade() {
            ui.set_status_text(
                format!("{action_name} · native Backend-Portierung folgt").into(),
            );
        }
    });

    ui.run()?;
    Ok(())
}
