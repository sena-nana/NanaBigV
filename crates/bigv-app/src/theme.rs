//! 应用主题：蓝调胶囊外形，与 NanaType 同一套设计语言。界面的颜色、圆角和
//! 阴影只在这里定义，页面里只引用角色。

use nana_ui::ButtonKind;
use nana_ui::core::{
    EffectTokens, RadiusTier, ScrollbarMetrics, SemanticColorRole, ShadowToken, ShapeRecipe,
    ThemeMetrics, UI_METRICS,
};
use nana_ui::runtime::CompiledTheme;
use nana_ui::theme::{
    ButtonVariantDraft, SemanticColor, SemanticPalette, ThemeDefinition, ThemeId,
};
use std::sync::{Arc, LazyLock};

static LIGHT: LazyLock<Arc<CompiledTheme>> = LazyLock::new(|| compile(false));
static DARK: LazyLock<Arc<CompiledTheme>> = LazyLock::new(|| compile(true));

pub fn theme(dark: bool) -> Arc<CompiledTheme> {
    if dark { DARK.clone() } else { LIGHT.clone() }
}

const LIGHT_PALETTE: SemanticPalette = SemanticPalette {
    background: SemanticColor::rgb8(244, 248, 253),
    surface: SemanticColor::rgb8(255, 255, 255),
    subtle: SemanticColor::rgb8(235, 243, 252),
    raised: SemanticColor::rgb8(255, 255, 255),
    header: SemanticColor::rgb8(255, 255, 255),
    hover: SemanticColor::rgb8(223, 236, 250),
    active: SemanticColor::rgb8(202, 223, 247),
    selected: SemanticColor::rgb8(216, 234, 255),
    selected_hover: SemanticColor::rgb8(196, 223, 255),
    selected_pressed: SemanticColor::rgb8(174, 210, 254),
    border: SemanticColor::rgb8(198, 216, 238),
    border_soft: SemanticColor::rgb8(221, 232, 245),
    border_strong: SemanticColor::rgb8(151, 183, 220),
    text: SemanticColor::rgb8(21, 36, 56),
    muted: SemanticColor::rgb8(74, 96, 124),
    faint: SemanticColor::rgb8(124, 144, 168),
    accent: SemanticColor::rgb8(22, 114, 232),
    accent_strong: SemanticColor::rgb8(16, 95, 204),
    accent_soft: SemanticColor::rgba8(22, 114, 232, 0.12),
    accent_soft_hover: SemanticColor::rgba8(22, 114, 232, 0.20),
    accent_soft_pressed: SemanticColor::rgba8(22, 114, 232, 0.28),
    accent_on_soft: SemanticColor::rgb8(15, 78, 168),
    accent_text: SemanticColor::rgb8(255, 255, 255),
    focus_surface: SemanticColor::rgba8(16, 95, 204, 0.94),
    focus_border: SemanticColor::rgb8(16, 95, 204),
    focus_text: SemanticColor::rgb8(255, 255, 255),
    highlight: SemanticColor::rgb8(22, 114, 232),
    highlight_hover: SemanticColor::rgb8(16, 95, 204),
    highlight_pressed: SemanticColor::rgb8(15, 78, 168),
    highlight_text: SemanticColor::rgb8(255, 255, 255),
    success: SemanticColor::rgb8(14, 159, 110),
    warning: SemanticColor::rgb8(217, 130, 11),
    danger: SemanticColor::rgb8(224, 62, 101),
};

const DARK_PALETTE: SemanticPalette = SemanticPalette {
    background: SemanticColor::rgb8(18, 22, 29),
    surface: SemanticColor::rgb8(28, 34, 45),
    subtle: SemanticColor::rgb8(23, 28, 37),
    raised: SemanticColor::rgb8(28, 34, 45),
    header: SemanticColor::rgb8(23, 28, 37),
    hover: SemanticColor::rgb8(38, 46, 60),
    active: SemanticColor::rgb8(49, 59, 76),
    selected: SemanticColor::rgb8(30, 54, 84),
    selected_hover: SemanticColor::rgb8(38, 67, 104),
    selected_pressed: SemanticColor::rgb8(25, 45, 72),
    border: SemanticColor::rgb8(60, 73, 94),
    border_soft: SemanticColor::rgb8(42, 52, 69),
    border_strong: SemanticColor::rgb8(88, 107, 135),
    text: SemanticColor::rgb8(236, 242, 248),
    muted: SemanticColor::rgb8(158, 174, 196),
    faint: SemanticColor::rgb8(118, 134, 156),
    accent: SemanticColor::rgb8(106, 176, 255),
    accent_strong: SemanticColor::rgb8(136, 193, 255),
    accent_soft: SemanticColor::rgba8(106, 176, 255, 0.14),
    accent_soft_hover: SemanticColor::rgba8(106, 176, 255, 0.22),
    accent_soft_pressed: SemanticColor::rgba8(106, 176, 255, 0.30),
    accent_on_soft: SemanticColor::rgb8(156, 204, 255),
    accent_text: SemanticColor::rgb8(11, 26, 46),
    focus_surface: SemanticColor::rgba8(106, 176, 255, 0.85),
    focus_border: SemanticColor::rgb8(106, 176, 255),
    focus_text: SemanticColor::rgb8(11, 26, 46),
    highlight: SemanticColor::rgb8(106, 176, 255),
    highlight_hover: SemanticColor::rgb8(136, 193, 255),
    highlight_pressed: SemanticColor::rgb8(74, 152, 245),
    highlight_text: SemanticColor::rgb8(11, 26, 46),
    success: SemanticColor::rgb8(52, 211, 153),
    warning: SemanticColor::rgb8(251, 191, 36),
    danger: SemanticColor::rgb8(251, 113, 133),
};

/// 可点的控件是胶囊，要读写内容的保持小圆角。
const SHAPE: ShapeRecipe = ShapeRecipe {
    button: RadiusTier::Full,
    icon_button: RadiusTier::Full,
    tag: RadiusTier::Full,
    field: RadiusTier::Md,
    select: RadiusTier::Md,
    list_item: RadiusTier::Full,
    segmented: RadiusTier::Full,
    menu_row: RadiusTier::Md,
    tab: RadiusTier::Full,
    radio_row: RadiusTier::Md,
    tree_row: RadiusTier::Md,
};

const METRICS: ThemeMetrics = ThemeMetrics {
    radius_xs: 4.0,
    radius_sm: 8.0,
    radius_md: 12.0,
    radius_lg: 16.0,
    radius_xl: 20.0,
    radius_xxl: 24.0,
    compact_control_padding_x: 10.0,
    control_padding_x: 14.0,
    large_control_padding_x: 18.0,
    field_padding_x: 11.0,
    scrollbar: ScrollbarMetrics {
        thickness: 10.0,
        track_inset: 2.0,
        thumb_thickness: 5.0,
        thumb_active_thickness: 7.0,
        ..UI_METRICS.scrollbar
    },
    ..UI_METRICS
};

/// 浮起的卡片用一层轻阴影；弹层沿用 NanaUI 的阴影。
fn effects(dark: bool) -> EffectTokens {
    let (base, color, offset_y, blur_radius, spread_radius) = if dark {
        let shade = SemanticColor::rgba8(0, 0, 0, 0.48);
        (EffectTokens::DARK, shade, 8.0, 26.0, -8.0)
    } else {
        let shade = SemanticColor {
            a: 0.12,
            ..LIGHT_PALETTE.text
        };
        (EffectTokens::LIGHT, shade, 6.0, 20.0, -4.0)
    };
    EffectTokens {
        surface: ShadowToken {
            color,
            offset_x: 0.0,
            offset_y,
            blur_radius,
            spread_radius,
            inset: false,
        },
        ..base
    }
}

fn filled(
    foreground: SemanticColorRole,
    [rest, hovered, pressed]: [SemanticColorRole; 3],
) -> ButtonVariantDraft {
    ButtonVariantDraft {
        foreground: Some(foreground),
        background: Some(Some(rest)),
        border: Some(None),
        hovered_background: Some(hovered),
        pressed_background: Some(pressed),
    }
}

fn compile(dark: bool) -> Arc<CompiledTheme> {
    use SemanticColorRole as Role;
    let (base, palette, id) = if dark {
        (ThemeDefinition::NANA_DARK, DARK_PALETTE, "bigv.dark")
    } else {
        (ThemeDefinition::NANA_LIGHT, LIGHT_PALETTE, "bigv.light")
    };
    let mut theme = base
        .with_palette(palette)
        .with_metrics(METRICS)
        .with_effects(effects(dark))
        .with_shape(SHAPE)
        .with_id(ThemeId::new(id));
    // 主要按钮实心，次要按钮浅蓝底，胶囊和“忽略”这类放弃的操作用中性底。
    theme.components.button = theme
        .components
        .button
        .with(
            ButtonKind::Primary,
            filled(
                Role::AccentText,
                [Role::Accent, Role::AccentStrong, Role::AccentOnSoft],
            ),
        )
        .with(
            ButtonKind::Subtle,
            filled(
                Role::AccentOnSoft,
                [Role::Selected, Role::SelectedHover, Role::SelectedPressed],
            ),
        )
        .with(
            ButtonKind::Menu,
            ButtonVariantDraft {
                border: Some(Some(Role::BorderSoft)),
                ..filled(Role::Text, [Role::Subtle, Role::Hover, Role::Active])
            },
        );
    let theme = theme.bump();
    Arc::new(
        theme
            .compile()
            .expect("内置主题的取值是固定的，必须能通过校验"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_appearances_compile() {
        assert!(!Arc::ptr_eq(&theme(false), &theme(true)));
    }
}
