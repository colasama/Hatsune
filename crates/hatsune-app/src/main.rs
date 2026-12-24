//! Hatsune desktop application entry point.

mod cli;
mod platform;
mod screenshot;

use clap::Parser;
use cli::CliArgs;
use hatsune_ui::{AppState, resolve_theme};

fn main() -> anyhow::Result<()> {
    platform::init_logging();
    let args = CliArgs::parse();

    let mut state = AppState::new();
    state.test_mode = args.screenshot.is_some();

    if let Some(ref ws) = args.workspace {
        state.open_workspace(ws)?;
    } else if args.screenshot.is_none()
        && let Some(last_ws) = state.config.last_workspace.clone()
        && last_ws.is_dir()
    {
        let _ = state.open_workspace(&last_ws);
    }

    if let Some(ref file) = args.file {
        let idx = state.open_file(file)?;
        if let Some(mode) = args.mode
            && let Some(tab) = state.tabs.tabs.get_mut(idx)
        {
            tab.editor.mode = mode.into();
            tab.editor.scroll.block = args.scroll;
        }
    }

    if let Some(theme_override) = args.theme {
        state.theme_pref = theme_override.into();
        state.theme = resolve_theme(state.theme_pref, false);
    }

    if let Some(ref out_path) = args.screenshot {
        screenshot::run_screenshot_mode(&args, &state, out_path)?;
        return Ok(());
    }

    #[cfg(feature = "gpui-backend")]
    {
        launch_gpui(state, args.parsed_size())?;
        Ok(())
    }

    #[cfg(not(feature = "gpui-backend"))]
    {
        println!(
            "Hatsune built without gpui-backend (headless mode). Open tabs: {}",
            state.tabs.tabs.len()
        );
        Ok(())
    }
}

#[cfg(feature = "gpui-backend")]
fn launch_gpui(state: AppState, (w, h): (u32, u32)) -> anyhow::Result<()> {
    use gpui::{AppContext, Bounds, WindowBounds, WindowOptions, px, size};
    use hatsune_ui::views::window::HatsuneWindow;

    gpui_platform::application().run(move |cx| {
        let bounds = Bounds::centered(None, size(px(w as f32), px(h as f32)), cx);
        cx.spawn(async move |cx| {
            let _ = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        ..Default::default()
                    },
                    |_, cx| cx.new(|_| HatsuneWindow::new(state)),
                )
                .await;
        })
        .detach();
    });
    Ok(())
}
