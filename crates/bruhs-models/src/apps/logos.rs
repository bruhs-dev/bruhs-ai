//! Each connector's brand mark for Settings, Plugins (`assets/app-logos/`,
//! Simple Icons, CC0): one path drawn in a 24px box.

macro_rules! logo {
    ($id:literal) => {
        include_str!(concat!("../../assets/app-logos/", $id, ".svg"))
    };
}

/// The mark's SVG, for a connector id.
#[must_use]
pub fn app_logo_svg(id: &str) -> Option<&'static str> {
    Some(match id {
        "github" => logo!("github"),
        "linear" => logo!("linear"),
        "stripe" => logo!("stripe"),
        "cloudflare" => logo!("cloudflare"),
        "slack" => logo!("slack"),
        "figma" => logo!("figma"),
        _ => return None,
    })
}

/// The mark's own color. `None` for a mark that is black or near it, which
/// takes the text color so it reads on the dark surface.
#[must_use]
pub fn app_logo_rgb(id: &str) -> Option<u32> {
    Some(match id {
        "linear" => 0x005E_6AD2,
        "stripe" => 0x0063_5BFF,
        "cloudflare" => 0x00F3_8020,
        "figma" => 0x00F2_4E1E,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::CONNECTORS;

    #[test]
    fn every_app_has_a_logo() {
        for app in &CONNECTORS {
            let svg = app_logo_svg(app.id).unwrap_or_else(|| panic!("{} has no logo", app.id));
            assert!(svg.starts_with("<svg"), "{}", app.id);
        }
        assert_eq!(app_logo_svg("nope"), None);
    }
}
