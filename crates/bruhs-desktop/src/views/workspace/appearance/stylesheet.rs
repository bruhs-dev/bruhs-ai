use bruhs_models::theme::Role;
use bruhs_ui::theme::ThemeMode;
use std::collections::BTreeMap;

pub(super) struct Applied {
    pub(super) images: super::background::Styles,
    pub(super) inks_to_keep_readable: Vec<Role>,
}

pub(super) fn apply(
    css: &str,
    mode: ThemeMode,
    earlier_css_variables: &BTreeMap<String, String>,
    colors: &mut BTreeMap<String, [u8; 4]>,
) -> Applied {
    let mut images = super::background::Styles::new();
    let inks_to_keep_readable = bruhs_ui::stylesheet::apply_with_backgrounds(
        css,
        mode,
        earlier_css_variables,
        colors,
        |name, declarations, variables| {
            let mut image = super::background::Style::default();
            for &(key, value) in declarations {
                image.declaration(key, value, variables);
            }
            let color = image.color;
            if image.active() {
                images.insert(name, image);
            }
            color
        },
    );
    Applied {
        images,
        inks_to_keep_readable,
    }
}

#[cfg(test)]
mod tests;
