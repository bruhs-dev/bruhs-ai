//! Resolve native theme colors and stable workspace surface selectors from author CSS.
//! Keep the source intact in ThemeFile so other clients can render their own selectors.
use crate::tokens::ThemeMode;
use bruhs_models::theme::{legacy, Role, CSS_PREFIX};
mod indent;
pub use indent::{indent_edit, IndentEdit};
mod jsonc;
use cssparser::{
    parse_important, AtRuleParser, CowRcStr, DeclarationParser, Delimiter, ParseError, Parser,
    ParserInput, ParserState, QualifiedRuleParser, RuleBodyItemParser, RuleBodyParser,
    StyleSheetParser,
};
pub use jsonc::strip_jsonc;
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
    steps: &mut usize,
) -> Option<Rgba> {
    *steps = steps.checked_sub(1)?;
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
        .and_then(|v| resolve(v, variables, path, steps))
        .or_else(|| fallback.and_then(|v| resolve(v, variables, path, steps)));
    path.pop();
    color
}

fn property_role(sets: &[(Role, usize)]) -> Option<Role> {
    sets.iter()
        .find(|(_, rank)| *rank == 0)
        .or_else(|| sets.first())
        .map(|(role, _)| *role)
}

/// Resolve role and surface colors without loading images or other external resources.
/// Returns text roles that may need contrast correction against the new canvas.
pub fn apply(
    css: &str,
    mode: ThemeMode,
    earlier_css_variables: &BTreeMap<String, String>,
    colors: &mut BTreeMap<String, Rgba>,
) -> Vec<Role> {
    apply_with_backgrounds(
        css,
        mode,
        earlier_css_variables,
        colors,
        |_, declarations, vars| {
            declarations.iter().rev().find_map(|(name, value)| {
                if name.eq_ignore_ascii_case("background-color")
                    || name.eq_ignore_ascii_case("background")
                {
                    resolve(value, vars, &mut Vec::new(), &mut 512)
                } else {
                    None
                }
            })
        },
    )
}

/// Apply a native theme stylesheet, passing each surface’s ordered declarations
/// and variables to the host’s background parser. It returns the surface fill.
pub fn apply_with_backgrounds(
    css: &str,
    mode: ThemeMode,
    earlier_css_variables: &BTreeMap<String, String>,
    colors: &mut BTreeMap<String, Rgba>,
    mut background: impl FnMut(&'static str, &[(&str, &str)], &BTreeMap<String, String>) -> Option<Rgba>,
) -> Vec<Role> {
    if css.trim().is_empty() || css.encode_utf16().count() > 50_000 {
        return Vec::new();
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
            .and_then(|v| resolve(v, &variables, &mut Vec::new(), &mut 512))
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
        let ordered: Vec<_> = declarations
            .into_iter()
            .map(|(_, d)| (d.name.as_ref(), d.value))
            .collect();
        let background_color = background(name, &ordered, &local);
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
                .and_then(|(_, v)| resolve(v, &local, &mut Vec::new(), &mut 512))
            {
                colors.insert(format!("css{name}{suffix}"), color);
            }
        }
    }
    inks_to_keep_readable
}

#[cfg(test)]
mod tests;
