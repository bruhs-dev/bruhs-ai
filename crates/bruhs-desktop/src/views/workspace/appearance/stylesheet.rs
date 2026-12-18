//! Resolve native theme colors and stable workspace surface selectors from author CSS.
//! Keep the source intact in ThemeFile so other clients can render their own selectors.
use bruhs_models::theme::{legacy, Role, CSS_PREFIX};
use bruhs_ui::theme::ThemeMode;
use cssparser::{
    parse_important, AtRuleParser, CowRcStr, DeclarationParser, Delimiter, ParseError, Parser,
    ParserInput, ParserState, QualifiedRuleParser, RuleBodyItemParser, RuleBodyParser,
    StyleSheetParser,
};
use std::collections::{BTreeMap, BTreeSet};

type Rgba = [u8; 4];
type Properties<'a> = BTreeMap<&'a str, ((bool, u16), &'a str)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
    Root,
    Sidebar,
    SidebarInner,
    Conversation,
    Header,
    UserBubble,
}
#[derive(Clone, Copy)]
struct Selector {
    surface: Surface,
    mode: Option<ThemeMode>,
    specificity: u16,
}

fn selector(source: &str) -> Option<Selector> {
    let s = source.trim();
    let (root, mode, mut specificity, s) = [
        ("html:root:not(.dark)", Some(ThemeMode::Light), 21),
        (":root:not(.dark)", Some(ThemeMode::Light), 20),
        ("html:not(.dark)", Some(ThemeMode::Light), 11),
        ("html:root.dark", Some(ThemeMode::Dark), 21),
        (":root.dark", Some(ThemeMode::Dark), 20),
        ("html.dark", Some(ThemeMode::Dark), 11),
        (".dark", Some(ThemeMode::Dark), 10),
        ("html:root", None, 11),
        (":root", None, 10),
        ("html", None, 1),
    ]
    .into_iter()
    .find_map(|(prefix, mode, weight)| {
        s.strip_prefix(prefix)
            .map(|rest| (true, mode, weight, rest))
    })
    .unwrap_or((false, None, 0, s));
    let surface = if s.is_empty() && root {
        Surface::Root
    } else {
        if root && !s.starts_with(char::is_whitespace) {
            return None;
        }
        let mut input = ParserInput::new(s.trim());
        let mut p = Parser::new(&mut input);
        p.expect_square_bracket_block().ok()?;
        let target = p
            .parse_nested_block(|p| {
                let name = p.expect_ident_cloned()?;
                if p.is_exhausted() {
                    return match name.as_ref() {
                        "data-chat-header" => Ok(Surface::Header),
                        "data-user-message-bubble" => Ok(Surface::UserBubble),
                        _ => Err(p.new_custom_error::<(), ()>(())),
                    };
                }
                p.expect_delim('=')?;
                let value = p.expect_ident_or_string()?;
                match (name.as_ref(), value.as_ref()) {
                    ("data-slot", "sidebar") => Ok(Surface::Sidebar),
                    ("data-slot", "sidebar-inner") => Ok(Surface::SidebarInner),
                    ("data-workspace-area", "conversation") => Ok(Surface::Conversation),
                    _ => Err(p.new_custom_error::<(), ()>(())),
                }
            })
            .ok()?;
        p.expect_exhausted().ok()?;
        specificity += 10;
        target
    };
    Some(Selector {
        surface,
        mode,
        specificity,
    })
}

struct StyleRule<'i> {
    selectors: Vec<Selector>,
    declarations: Vec<Declaration<'i>>,
}
struct Declaration<'i> {
    name: CowRcStr<'i>,
    value: &'i str,
    important: bool,
}
struct Rules;
struct Declarations;
impl<'i> AtRuleParser<'i> for Rules {
    type Prelude = ();
    type AtRule = StyleRule<'i>;
    type Error = ();
}
impl<'i> QualifiedRuleParser<'i> for Rules {
    type Prelude = Vec<Selector>;
    type QualifiedRule = StyleRule<'i>;
    type Error = ();
    fn parse_prelude<'t>(
        &mut self,
        p: &mut Parser<'i, 't>,
    ) -> Result<Self::Prelude, ParseError<'i, ()>> {
        let list = p.parse_comma_separated(|p| {
            let start = p.position();
            p.expect_no_error_token()?;
            Ok(selector(p.slice_from(start)))
        })?;
        Ok(list.into_iter().flatten().collect())
    }
    fn parse_block<'t>(
        &mut self,
        selectors: Self::Prelude,
        _: &ParserState,
        p: &mut Parser<'i, 't>,
    ) -> Result<Self::QualifiedRule, ParseError<'i, ()>> {
        let declarations = RuleBodyParser::new(p, &mut Declarations)
            .filter_map(Result::ok)
            .collect();
        Ok(StyleRule {
            selectors,
            declarations,
        })
    }
}
impl<'i> AtRuleParser<'i> for Declarations {
    type Prelude = ();
    type AtRule = Declaration<'i>;
    type Error = ();
}
impl<'i> QualifiedRuleParser<'i> for Declarations {
    type Prelude = ();
    type QualifiedRule = Declaration<'i>;
    type Error = ();
}
impl<'i> RuleBodyItemParser<'i, Declaration<'i>, ()> for Declarations {
    fn parse_declarations(&self) -> bool {
        true
    }
    fn parse_qualified(&self) -> bool {
        false
    }
}
impl<'i> DeclarationParser<'i> for Declarations {
    type Declaration = Declaration<'i>;
    type Error = ();
    fn parse_value<'t>(
        &mut self,
        name: CowRcStr<'i>,
        p: &mut Parser<'i, 't>,
        _: &ParserState,
    ) -> Result<Self::Declaration, ParseError<'i, ()>> {
        let value = p.parse_until_before(Delimiter::Bang, |p| {
            let start = p.position();
            p.expect_no_error_token()?;
            Ok(p.slice_from(start).trim())
        })?;
        let important = p.try_parse(parse_important).is_ok();
        p.expect_exhausted()?;
        Ok(Declaration {
            name,
            value,
            important,
        })
    }
}

fn properties<'a>(rules: &'a [StyleRule<'a>], mode: ThemeMode, surface: Surface) -> Properties<'a> {
    let mut result = Properties::new();
    for rule in rules {
        let Some(weight) = rule
            .selectors
            .iter()
            .filter(|s| s.surface == surface && s.mode.is_none_or(|m| m == mode))
            .map(|s| s.specificity)
            .max()
        else {
            continue;
        };
        for d in &rule.declarations {
            let name = if d.name.starts_with("--") {
                &*d.name
            } else if d.name.eq_ignore_ascii_case("color") {
                "color"
            } else if d.name.eq_ignore_ascii_case("border-color") {
                "border-color"
            } else {
                continue;
            };
            let priority = (d.important, weight);
            if !name.starts_with("--")
                && !d.value.starts_with("var(")
                && bruhs_models::css_color::parse(d.value).is_err()
            {
                continue;
            }
            if result.get(name).is_none_or(|(old, _)| priority >= *old) {
                result.insert(name, (priority, d.value));
            }
        }
    }
    result
}

fn resolve(
    value: &str,
    variables: &BTreeMap<String, String>,
    path: &mut Vec<String>,
) -> Option<Rgba> {
    if path.len() >= 32 {
        return None;
    }
    let mut input = ParserInput::new(value);
    let mut p = Parser::new(&mut input);
    if p.try_parse(|p| p.expect_function_matching("var")).is_err() {
        return bruhs_models::css_color::parse(value)
            .ok()
            .map(|c| c.to_rgba8());
    }
    let (name, fallback) = p
        .parse_nested_block(|p| {
            let name = p.expect_ident_cloned()?;
            if !name.starts_with("--") {
                return Err(p.new_custom_error::<(), ()>(()));
            }
            let fallback = if p.try_parse(Parser::expect_comma).is_ok() {
                let start = p.position();
                p.expect_no_error_token()?;
                Some(p.slice_from(start).trim())
            } else {
                None
            };
            Ok((name.to_string(), fallback))
        })
        .ok()?;
    p.expect_exhausted().ok()?;
    if path.contains(&name) {
        return None;
    }
    path.push(name.clone());
    let color = variables
        .get(&name)
        .and_then(|v| resolve(v, variables, path))
        .or_else(|| fallback.and_then(|v| resolve(v, variables, path)));
    path.pop();
    color
}

fn property_role(sets: &[(Role, usize)]) -> Option<Role> {
    sets.iter()
        .find(|(_, rank)| *rank == 0)
        .or_else(|| sets.first())
        .map(|(role, _)| *role)
}

pub(super) struct Applied {
    pub(super) images: super::background::Styles,
    pub(super) inks_to_keep_readable: Vec<Role>,
}

pub(super) fn apply(
    css: &str,
    mode: ThemeMode,
    earlier_css_variables: &BTreeMap<String, String>,
    colors: &mut BTreeMap<String, Rgba>,
) -> Applied {
    let mut images = super::background::Styles::new();
    if css.trim().is_empty() || css.encode_utf16().count() > 50_000 {
        return Applied {
            images,
            inks_to_keep_readable: Vec::new(),
        };
    }
    let mut input = ParserInput::new(css);
    let mut parser = Parser::new(&mut input);
    let rules = StyleSheetParser::new(&mut parser, &mut Rules)
        .filter_map(Result::ok)
        .collect::<Vec<_>>();
    let mut variables = BTreeMap::new();
    for role in Role::ALL {
        if let Some([r, g, b, a]) = colors.get(role.id()) {
            variables.insert(
                role.css_variable(),
                format!("#{r:02x}{g:02x}{b:02x}{a:02x}"),
            );
        }
    }
    let aliases = legacy::css_aliases();
    for alias in &aliases {
        let Some(target) = &alias.points_to else {
            continue;
        };
        if alias.internal
            && !alias
                .reads
                .is_some_and(|role| colors.contains_key(role.id()))
        {
            continue;
        }
        variables.insert(alias.variable.clone(), format!("var({target})"));
    }
    for (variable, value) in earlier_css_variables {
        if value == legacy::UNDEFINED {
            variables.remove(variable);
        } else {
            variables.insert(variable.clone(), value.clone());
        }
    }
    let inlined_by_the_app_so_only_important_overrides = |key: &str| {
        key.starts_with(CSS_PREFIX) || aliases.iter().any(|a| a.internal && a.variable == key)
    };
    let mut declared = BTreeSet::new();
    for (key, ((important, _), value)) in properties(&rules, mode, Surface::Root) {
        if key.starts_with("--")
            && (important
                || !inlined_by_the_app_so_only_important_overrides(key)
                || !variables.contains_key(key))
        {
            variables.insert(key.into(), value.into());
            declared.insert(key);
        }
    }
    let use_roles = variables
        .get("--bruhs-palette")
        .is_some_and(|v| v == "roles");
    let read = |name: &str| {
        variables
            .get(name)
            .and_then(|v| resolve(v, &variables, &mut Vec::new()))
    };
    let design = if use_roles {
        legacy::design_feeds()
    } else {
        Vec::new()
    };
    let declared_properties_with_the_roles_they_set = aliases
        .iter()
        .map(|a| (a.variable.as_str(), &a.sets))
        .chain(design.iter().map(|(variable, sets)| (*variable, sets)))
        .filter(|(variable, _)| declared.contains(variable))
        .collect::<Vec<_>>();
    let theme_colors_before_the_stylesheet = colors.clone();
    let theme_tells_the_role_apart_from_the_property_role = |role: Role, sets: &[(Role, usize)]| {
        let theme_color = |role: Role| theme_colors_before_the_stylesheet.get(role.id());
        theme_color(role).is_some_and(|own| property_role(sets).and_then(theme_color) != Some(own))
    };
    for role in Role::ALL {
        let own = role.css_variable();
        let mut setters_lowest_rank_first = declared_properties_with_the_roles_they_set
            .iter()
            .filter_map(|(variable, sets)| {
                let (_, rank) = sets.iter().find(|(r, _)| *r == role)?;
                let only_a_fallback_for_a_color_the_theme_sets_apart =
                    *rank > 0 && theme_tells_the_role_apart_from_the_property_role(role, sets);
                (!only_a_fallback_for_a_color_the_theme_sets_apart).then_some((*rank, *variable))
            })
            .collect::<Vec<_>>();
        setters_lowest_rank_first.sort_unstable();
        let color = [
            role.design_variable().filter(|_| use_roles),
            declared.contains(own.as_str()).then_some(own.as_str()),
        ]
        .into_iter()
        .flatten()
        .chain(
            setters_lowest_rank_first
                .into_iter()
                .map(|(_, variable)| variable),
        )
        .chain([own.as_str()])
        .find_map(read);
        if let Some(color) = color {
            colors.insert(role.id().into(), color);
        }
    }
    let mut inks_to_keep_readable = aliases
        .iter()
        .filter(|alias| declared.contains(alias.variable.as_str()))
        .filter(|alias| read(&alias.variable).is_some())
        .filter_map(|alias| alias.keeps_readable)
        .collect::<Vec<_>>();
    inks_to_keep_readable.sort_unstable();
    inks_to_keep_readable.dedup();
    let sidebar = properties(&rules, mode, Surface::Sidebar);
    for (surface, name) in [
        (Surface::Root, "Root"),
        (Surface::Sidebar, "Sidebar"),
        (Surface::SidebarInner, "SidebarInner"),
        (Surface::Conversation, "Conversation"),
        (Surface::Header, "Header"),
        (Surface::UserBubble, "UserBubble"),
    ] {
        let style = properties(&rules, mode, surface);
        let mut local = variables.clone();
        if surface == Surface::SidebarInner {
            for (key, (_, value)) in &sidebar {
                if key.starts_with("--") {
                    local.insert((*key).into(), (*value).into());
                }
            }
        }
        for (key, (_, value)) in &style {
            if key.starts_with("--") {
                local.insert((*key).into(), (*value).into());
            }
        }
        let mut declarations = Vec::new();
        for rule in &rules {
            if let Some(weight) = rule
                .selectors
                .iter()
                .filter(|s| s.surface == surface && s.mode.is_none_or(|m| m == mode))
                .map(|s| s.specificity)
                .max()
            {
                declarations.extend(rule.declarations.iter().map(|d| ((d.important, weight), d)));
            }
        }
        declarations.sort_by_key(|(priority, _)| *priority);
        let mut image = super::background::Style::default();
        for (_, d) in declarations {
            image.declaration(&d.name, d.value, &local)
        }
        let background_color = image.color;
        if image.active() {
            images.insert(name, image);
        }
        if surface == Surface::Root {
            continue;
        }
        if let Some(color) = background_color {
            colors.insert(format!("css{name}Background"), color);
        }
        for (property, suffix) in [("color", "Foreground"), ("border-color", "Border")] {
            if property == "border-color" && surface != Surface::Sidebar {
                continue;
            }
            if let Some(color) = style
                .get(property)
                .and_then(|(_, v)| resolve(v, &local, &mut Vec::new()))
            {
                colors.insert(format!("css{name}{suffix}"), color);
            }
        }
    }
    Applied {
        images,
        inks_to_keep_readable,
    }
}

#[cfg(test)]
mod tests {
    use super::{apply, BTreeMap, Role, ThemeMode};

    #[test]
    fn theme_role_bindings_are_scoped_to_the_requested_mode() {
        let css = r#"
            :root {
                --background: #010203;
                --role-canvas: #040506;
                --role-surface: var(--role-surface);
                --sidebar: #070809;
                --role-text: invalid;
                --foreground: #0a0b0c;
                --accent: #101112;
                --role-accent-fill: var(--missing, #131415);
                --role-Accent: red;
                --ring: #161718;
            }
            :root.dark { --bruhs-palette: roles; }
            [data-chat-header] { color: var(--role-text-secondary, #202122); }
            [data-slot=sidebar] { --role-canvas: #232425; color: var(--role-canvas); }
        "#;
        for (mode, canvas, fill) in [
            (ThemeMode::Light, [1, 2, 3, 255], [0, 0, 0, 255]),
            (ThemeMode::Dark, [4, 5, 6, 255], [19, 20, 21, 255]),
        ] {
            let mut colors = BTreeMap::from([("accent-fill".into(), [0, 0, 0, 255])]);
            apply(css, mode, &BTreeMap::new(), &mut colors);
            assert_eq!(colors["canvas"], canvas);
            assert_eq!(colors["accent-fill"], fill);
            assert_eq!(colors["sidebar"], [7, 8, 9, 255]);
            assert_eq!(colors["surface"], [7, 8, 9, 255]);
            assert_eq!(colors["text"], [10, 11, 12, 255]);
            assert_eq!(colors["accent-text"], [16, 17, 18, 255]);
            assert_eq!(colors["accent"], [22, 23, 24, 255]);
            assert_eq!(colors["cssHeaderForeground"], [32, 33, 34, 255]);
            assert_eq!(colors["cssSidebarForeground"], [35, 36, 37, 255]);
        }
    }

    #[test]
    fn bruhs_properties_lead_and_earlier_properties_alias_them() {
        let css = r#"
            :root {
                --bruhs-text: #111111;
                --bruhs-accent-fill: #222222 !important;
                --sidebar: #333333;
            }
            [data-slot=sidebar] { color: var(--foreground); background: var(--app-theme-accent); }
            [data-chat-header] { color: var(--bruhs-text-secondary, #444444); background: var(--bruhs-canvas); }
            [data-user-message-bubble] { color: var(--app-theme-text-muted, #555555); }
        "#;
        let mut colors = BTreeMap::from([
            ("canvas".into(), [5, 5, 5, 255]),
            ("text".into(), [0, 0, 0, 255]),
            ("accent-fill".into(), [1, 1, 1, 255]),
        ]);
        apply(css, ThemeMode::Dark, &BTreeMap::new(), &mut colors);
        assert_eq!(
            colors["text"],
            [0, 0, 0, 255],
            "a theme's own color wins over a plain declaration of its property"
        );
        assert_eq!(colors["accent-fill"], [0x22, 0x22, 0x22, 255]);
        assert_eq!(
            colors["sidebar"],
            [0x33, 0x33, 0x33, 255],
            "an earlier short name still sets what it set"
        );
        assert_eq!(colors["surface"], [0x33, 0x33, 0x33, 255]);
        assert_eq!(
            colors["cssSidebarForeground"],
            [0, 0, 0, 255],
            "`--foreground` → `--app-theme-text` → `--bruhs-text`"
        );
        assert_eq!(colors["cssSidebarBackground"], [0x22, 0x22, 0x22, 255]);
        assert_eq!(colors["cssHeaderForeground"], [0x44, 0x44, 0x44, 255]);
        assert_eq!(colors["cssHeaderBackground"], [5, 5, 5, 255]);
        assert_eq!(
            colors["cssUserBubbleForeground"],
            [0x55, 0x55, 0x55, 255],
            "an earlier property for a color the theme leaves out is undefined, as it was, so its fallback applies"
        );
    }

    #[test]
    fn a_theme_color_of_its_own_outranks_a_property_that_only_feeds_its_role_as_a_fallback() {
        let css = ":root { --app-theme-text: #111111 !important; }";
        let mut colors = BTreeMap::from([
            ("text".into(), [0x20, 0x20, 0x20, 255]),
            ("text-body".into(), [0x30, 0x30, 0x30, 255]),
            ("text-soft".into(), [0x40, 0x40, 0x40, 255]),
        ]);
        apply(css, ThemeMode::Light, &BTreeMap::new(), &mut colors);
        assert_eq!(colors["text"], [0x11, 0x11, 0x11, 255]);
        assert_eq!(colors["text-body"], [0x30, 0x30, 0x30, 255]);
        assert_eq!(colors["text-soft"], [0x40, 0x40, 0x40, 255]);
    }

    #[test]
    fn a_role_the_theme_paints_like_the_property_or_leaves_out_follows_the_property() {
        let css = ":root { --app-theme-text: #111111 !important; }";
        let mut colors = BTreeMap::from([
            ("text".into(), [0x20, 0x20, 0x20, 255]),
            ("text-body".into(), [0x20, 0x20, 0x20, 255]),
        ]);
        apply(css, ThemeMode::Light, &BTreeMap::new(), &mut colors);
        assert_eq!(colors["text-body"], [0x11, 0x11, 0x11, 255]);
        assert_eq!(colors["text-soft"], [0x11, 0x11, 0x11, 255]);
    }

    #[test]
    fn design_roles_mode_keeps_the_theme_colors_a_design_property_only_feeds_as_a_fallback() {
        let css = ":root { --bruhs-palette: roles; --role-text: #eeeeee; }";
        let mut colors = BTreeMap::from([
            ("text".into(), [0x20, 0x20, 0x20, 255]),
            ("text-body".into(), [0x30, 0x30, 0x30, 255]),
            ("text-soft".into(), [0x40, 0x40, 0x40, 255]),
        ]);
        apply(css, ThemeMode::Dark, &BTreeMap::new(), &mut colors);
        assert_eq!(colors["text"], [0xee, 0xee, 0xee, 255]);
        assert_eq!(colors["text-body"], [0x30, 0x30, 0x30, 255]);
        assert_eq!(colors["text-soft"], [0x40, 0x40, 0x40, 255]);
    }

    #[test]
    fn native_css_cascades_for_each_variant_and_surface() {
        let css = r#"
            @import "https://invalid.test/external.css";
            :root { --mark: #138399; --background: #121416; --app-theme-accent: red; }
            [data-user-message-bubble] {color: var(--background);}
            :root.dark { --app-theme-text: #e2e5e9 !important; }
            [data-slot="sidebar"] { --local: #334455; color: var(--local); }
            .dark [data-slot=sidebar] { background: var(--mark); }
            [data-slot=sidebar] { background: yellow; }
            :root:not(.dark) [data-slot=sidebar] { background-color: #ddccee; }
            [data-slot='sidebar-inner'] { background: var(--local); }
            [data-chat-header], [data-workspace-area=conversation] { background: var(--missing, #ffff0080); }
            [data-chat-header] { background-image: url("https://invalid.test/image.png"); }
            .unrelated [data-slot=sidebar] {background:red !important;}
        "#;
        for (mode, bg, text) in [
            (
                ThemeMode::Dark,
                [0x13, 0x83, 0x99, 255],
                [0xe2, 0xe5, 0xe9, 255],
            ),
            (ThemeMode::Light, [0xdd, 0xcc, 0xee, 255], [0, 0, 0, 255]),
        ] {
            let mut colors = BTreeMap::from([
                ("text".into(), [0, 0, 0, 255]),
                ("accent-fill".into(), [1, 2, 3, 255]),
            ]);
            apply(css, mode, &BTreeMap::new(), &mut colors);
            assert_eq!(colors["cssSidebarBackground"], bg);
            assert_eq!(colors["text"], text);
            assert_eq!(colors["canvas"], [0x12, 0x14, 0x16, 255]);
            assert_eq!(colors["cssUserBubbleForeground"], colors["canvas"]);
            assert_eq!(colors["accent-fill"], [1, 2, 3, 255]);
            assert_eq!(colors["cssSidebarInnerBackground"], [0x33, 0x44, 0x55, 255]);
            assert_eq!(colors["cssConversationBackground"], [255, 255, 0, 128]);
            assert_eq!(colors["cssHeaderBackground"], [255, 255, 0, 128]);
        }
    }

    #[test]
    fn earlier_css_variables_define_what_a_stylesheet_for_the_earlier_format_read() {
        let css = r#"
            :root { --app-theme-text-muted: #123456; }
            [data-slot=sidebar] { background: var(--destructive); color: var(--muted, #00ff00); }
        "#;
        let earlier = BTreeMap::from(
            [
                ("--app-theme-error", "#e5484d"),
                ("--app-theme-text-muted", "initial"),
                ("--app-theme-muted", "initial"),
            ]
            .map(|(variable, value)| (variable.to_owned(), value.to_owned())),
        );
        let theme = BTreeMap::from([
            ("canvas".to_owned(), [16, 16, 16, 255]),
            ("surface".to_owned(), [21, 21, 21, 255]),
            ("text-secondary".to_owned(), [144, 144, 144, 255]),
        ]);
        let mut colors = theme.clone();
        apply(css, ThemeMode::Dark, &earlier, &mut colors);
        assert_eq!(colors["cssSidebarBackground"], [229, 72, 77, 255]);
        assert_eq!(colors["cssSidebarForeground"], [0, 255, 0, 255]);
        assert_eq!(
            colors["text-secondary"],
            [0x12, 0x34, 0x56, 255],
            "a property the earlier file left undefined takes a plain declaration, as it did"
        );
        let mut colors = theme;
        apply(css, ThemeMode::Dark, &BTreeMap::new(), &mut colors);
        assert_eq!(colors["text-secondary"], [144, 144, 144, 255]);
        assert!(!colors.contains_key("cssSidebarBackground"));
    }

    #[test]
    fn a_stylesheet_that_sets_an_earlier_surface_keeps_the_ink_on_it_readable() {
        for (css, kept) in [
            (":root { --secondary: #eeeeee; }", vec![Role::TextBody]),
            (
                ":root { --accent: #e8f0fe; --app-theme-update-surface: #fff6e0; }",
                vec![Role::AccentTextStrong, Role::AccentSoftText],
            ),
            (":root { --secondary: not-a-color; }", Vec::new()),
            (":root { --background: #ffffff; }", Vec::new()),
        ] {
            let applied = apply(
                css,
                ThemeMode::Light,
                &BTreeMap::new(),
                &mut BTreeMap::new(),
            );
            let mut found = applied.inks_to_keep_readable;
            found.sort_unstable();
            let mut kept = kept;
            kept.sort_unstable();
            assert_eq!(found, kept, "{css}");
        }
    }
}
