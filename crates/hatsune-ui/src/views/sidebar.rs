//! Sidebar view: tag filter bar, workspace file tree, and external files group.

use crate::app::AppState;
use crate::views::window::hex_to_rgba;
use gpui::{IntoElement, ParentElement, Styled, div, px};
use hatsune_core::{TagManager, TreeNode, TreeNodeKind};

/// Render the sidebar (tag filter dots, directory tree, external group).
pub fn render_sidebar(app: &AppState) -> impl IntoElement {
    let theme = &app.theme;
    let surface = hex_to_rgba(&theme.colors.surface);
    let border = hex_to_rgba(&theme.colors.border);
    let text = hex_to_rgba(&theme.colors.text);
    let muted = hex_to_rgba(&theme.colors.text_muted);
    let accent_muted = hex_to_rgba(&theme.colors.accent_muted);
    let ext_color = hex_to_rgba(&theme.colors.external_badge);

    let width = app
        .workspace_state
        .as_ref()
        .map(|ws| ws.sidebar_width as f32)
        .unwrap_or(theme.spacing.sidebar_width);

    let mut container = div()
        .flex()
        .flex_col()
        .w(px(width))
        .h_full()
        .bg(surface)
        .border_r_1()
        .border_color(border)
        .p(px(10.0))
        .gap(px(8.0))
        .text_color(text);

    if let Some(ref ws_state) = app.workspace_state {
        // Tag filter bar
        let tags = &ws_state.workspace.meta().tags;
        if !tags.is_empty() {
            let mut tag_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
            for tag in tags {
                let selected = ws_state.tag_filter.tags.contains(&tag.id);
                let dot_hex = tag.color.as_deref().unwrap_or_else(|| {
                    let idx =
                        TagManager::fallback_color_index(&tag.name, theme.colors.tag_palette.len());
                    theme
                        .colors
                        .tag_palette
                        .get(idx)
                        .map(|s| s.as_str())
                        .unwrap_or("#4f9cf9")
                });
                let mut pill = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .text_size(px(12.0));
                if selected {
                    pill = pill.bg(accent_muted);
                }
                pill = pill
                    .child(
                        div()
                            .w(px(7.0))
                            .h(px(7.0))
                            .rounded(px(4.0))
                            .bg(hex_to_rgba(dot_hex)),
                    )
                    .child(tag.name.clone());
                tag_row = tag_row.child(pill);
            }
            container = container.child(tag_row);
        }

        // File tree (filtered virtual view)
        let mut tree_col = div().flex().flex_col().gap(px(2.0)).flex_1();
        if let Some(ref visible) = ws_state.visible_tree {
            for child in &visible.children {
                render_tree_node(
                    child,
                    0,
                    &ws_state.expanded_dirs,
                    ws_state.selected_path.as_deref(),
                    theme,
                    &mut tree_col,
                );
            }
        }
        container = container.child(tree_col);

        // External files group (only shown when external files exist)
        let externals = &ws_state.workspace.session().recent_external;
        if !externals.is_empty() {
            let mut ext_col = div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .pt(px(8.0))
                .border_t_1()
                .border_color(border);
            for p in externals.iter().take(8) {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| p.display().to_string());
                ext_col = ext_col.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .px(px(6.0))
                        .py(px(3.0))
                        .text_size(px(13.0))
                        .text_color(muted)
                        .child(name)
                        .child(div().text_color(ext_color).child("↗")),
                );
            }
            container = container.child(ext_col);
        }
    }

    container
}

fn render_tree_node(
    node: &TreeNode,
    depth: usize,
    expanded: &std::collections::BTreeSet<String>,
    selected: Option<&str>,
    theme: &hatsune_render::Theme,
    out: &mut gpui::Div,
) {
    let indent = (depth as f32) * 14.0 + 6.0;
    let is_selected = selected == Some(node.rel_path.as_str());
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .pl(px(indent))
        .pr(px(6.0))
        .py(px(3.0))
        .rounded(px(4.0))
        .text_size(px(13.0));

    if is_selected {
        row = row.bg(hex_to_rgba(&theme.colors.surface_active));
    }
    if node.kind == TreeNodeKind::File && !node.is_markdown {
        row = row.text_color(hex_to_rgba(&theme.colors.text_subtle));
    }

    let prefix = match node.kind {
        TreeNodeKind::Dir => {
            if expanded.contains(node.rel_path.as_str()) {
                "▾ "
            } else {
                "▸ "
            }
        }
        TreeNodeKind::File => "",
    };

    row = row.child(format!("{prefix}{}", node.name));
    if node.pinned {
        row = row.child(
            div()
                .text_size(px(10.0))
                .text_color(hex_to_rgba(&theme.colors.accent))
                .child("•"),
        );
    }

    *out = std::mem::replace(out, div()).child(row);

    if node.kind == TreeNodeKind::Dir && expanded.contains(node.rel_path.as_str()) {
        for ch in &node.children {
            render_tree_node(ch, depth + 1, expanded, selected, theme, out);
        }
    }
}
