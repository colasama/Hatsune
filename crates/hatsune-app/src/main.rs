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
        launch_gpui(state, &args)?;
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
fn launch_gpui(state: AppState, args: &CliArgs) -> anyhow::Result<()> {
    use gpui::{AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, point, px, size};
    use hatsune_ui::views::{bindings, window::HatsuneWindow};

    let saved = state
        .workspace_state
        .as_ref()
        .map(|ws| ws.workspace.session().window.clone());
    let explicit = args.size.is_some();
    let (w, h) = args.parsed_size();

    // Files can arrive before the window exists, so they wait in a channel until it does.
    let (opened, incoming) = async_channel::unbounded();
    let app = gpui_platform::application();
    app.on_open_urls(move |urls| {
        let paths: Vec<_> = urls
            .iter()
            .filter_map(|u| platform::path_from_url(u))
            .collect();
        if !paths.is_empty() {
            let _ = opened.try_send(paths);
        }
    });

    app.run(move |cx| {
        bindings::bind_keys(cx, &state.config.keymap);
        bindings::set_menus(cx);
        cx.activate(true);

        let centered = Bounds::centered(None, size(px(w as f32), px(h as f32)), cx);
        let bounds = match saved {
            Some(g) if !explicit && g.width >= 480 && g.height >= 320 => {
                let area = Bounds::new(
                    point(px(g.x as f32), px(g.y as f32)),
                    size(px(g.width as f32), px(g.height as f32)),
                );
                // The display it was saved on may be gone.
                let visible = cx.displays().iter().any(|d| {
                    let common = d.bounds().intersect(&area);
                    common.size.width > px(120.0) && common.size.height > px(80.0)
                });
                match (visible, g.maximized) {
                    (true, true) => WindowBounds::Maximized(area),
                    (true, false) => WindowBounds::Windowed(area),
                    _ => WindowBounds::Windowed(centered),
                }
            }
            _ => WindowBounds::Windowed(centered),
        };
        let options = WindowOptions {
            window_bounds: Some(bounds),
            window_min_size: Some(size(px(480.0), px(320.0))),
            app_id: Some("hatsune".to_string()),
            titlebar: Some(TitlebarOptions {
                title: Some("Hatsune".into()),
                appears_transparent: cfg!(target_os = "macos"),
                traffic_light_position: Some(point(px(14.0), px(14.0))),
            }),
            ..Default::default()
        };
        let window = cx.open_window(options, |window, cx| {
            let view = cx.new(|cx| HatsuneWindow::new(state, window, cx));
            let closing = view.downgrade();
            window.on_window_should_close(cx, move |_, cx| {
                let _ = closing.update(cx, |this, _| this.persist());
                true
            });
            let quitting = view.downgrade();
            cx.on_app_quit(move |cx| {
                let _ = quitting.update(cx, |this, _| this.persist());
                async {}
            })
            .detach();
            view
        });
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            let window = match window.await {
                Ok(window) => window,
                Err(e) => {
                    tracing::error!("cannot open window: {e}");
                    return;
                }
            };
            while let Ok(paths) = incoming.recv().await {
                let opened = window.update(cx, |view, window, cx| {
                    view.open_from_system(&paths, window, cx);
                });
                if opened.is_err() {
                    return;
                }
            }
        })
        .detach();
    });
    Ok(())
}
