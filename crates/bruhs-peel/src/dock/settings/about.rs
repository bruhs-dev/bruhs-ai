use super::*;
use bruhs_models::{logic::app_link::bug_report_url, updates::RELEASE_REPO};

#[cfg(test)]
mod tests;

struct Link {
    id: u64,
    key: Key,
    title: &'static str,
    site: &'static str,
    url: fn() -> String,
}

const PRIVACY: Link = Link {
    id: 1,
    key: "about-open-privacy",
    title: "Privacy policy",
    site: "bruhs.ai",
    url: || "https://bruhs.ai/privacy".into(),
};
const SOURCE: Link = Link {
    id: 2,
    key: "desktop-settings-github-repo",
    title: "Source code",
    site: "GitHub",
    url: || format!("https://github.com/{RELEASE_REPO}"),
};
const DESIGN: Link = Link {
    id: 3,
    key: "desktop-settings-about-design-link",
    title: "Design system",
    site: "design.bruhs.dev",
    url: || "https://design.bruhs.dev".into(),
};
const LINKS: [Link; 3] = [PRIVACY, SOURCE, DESIGN];

fn open(id: u64) -> Action {
    let link = LINKS
        .iter()
        .find(|link| link.id == id)
        .expect("known resource");
    edit(Edit::Web((link.url)()))
}

pub(super) fn view(version: &str, phone: bool, compact: bool, height: f64) -> View<Action> {
    let theme = appearance::theme();
    let short = height < 420.;
    let dense = compact || short;
    let row_height = if short {
        34
    } else if compact {
        38
    } else {
        44
    };
    let destination = |key: Key, title: &str, site: Option<&str>, action: Action| {
        let icon = if site.is_some() {
            icons::EXTERNAL_LINK
        } else {
            icons::CHEVRON_RIGHT
        };
        let label = match site {
            Some(site) if !dense => format!("{title}     {site}"),
            _ => title.to_owned(),
        };
        button(key, label, action)
            .focus_group("about-destinations")
            .height(row_height)
            .background(theme.surface)
            .corner_radius(6)
            .control_style(ControlStyle {
                text: theme.body,
                leading: true,
                text_padding: Some((10, 0)),
                accessory: (!compact).then(|| (appearance::icon(icon, "").bytes, 14)),
                accessibility_label: site.map(|site| format!("{title}, {site}")),
                ..Default::default()
            })
    };
    let version_label = label("about-version", format!("Bruhs version {version}"))
        .height(if short { 24 } else { 34 })
        .control_style(ControlStyle {
            text: theme.body,
            ..Default::default()
        });
    let mut app = vec![row([
        version_label,
        button(
            "about-open-welcome",
            "Welcome",
            action(Event::MoveIn(move_in::Edit::Welcome)),
        )
        .width(84),
    ])
    .height(if short { 24 } else { 34 })
    .center_items()];
    if phone {
        app.push(destination(
            "about-open-mobile",
            "Phone access",
            None,
            edit(Edit::Section(SHARING)),
        ));
    }
    let report = destination(
        "about-report-bug",
        "Report a bug",
        Some("report.bruhs.dev"),
        edit(Edit::Web(bug_report_url(version, std::env::consts::OS))),
    );
    let licenses = destination(
        "about-open-licenses",
        "Open source licenses",
        None,
        edit(Edit::OpenLicenses),
    );
    if short {
        let links = Rows::new(
            LINKS
                .iter()
                .map(|link| Item::new(link.id, link.title).detail(link.site)),
        )
        .expect("distinct resources");
        app.extend([
            report,
            licenses,
            list_box("about-links", "Resources", links, open).flex_basis(40),
        ]);
        return column(app)
            .gap(4)
            .scroll_y("about-scroll", if phone { 182 } else { 144 });
    }
    let resource = |link: &Link| destination(link.key, link.title, Some(link.site), open(link.id));
    let card = |entries: Vec<View<Action>>, height| {
        column(entries)
            .gap(0)
            .padding_xy(12, 8)
            .height(height)
            .background(theme.surface)
            .corner_radius(10)
    };
    let app_height = 34 + 16 + if phone { row_height } else { 0 };
    column([
        heading("about-app", "App").height(26),
        card(app, app_height),
        spacer().height(8),
        heading("about-resources", "Resources").height(26),
        card(
            vec![
                report,
                resource(&PRIVACY),
                licenses,
                resource(&SOURCE),
                resource(&DESIGN),
            ],
            5 * row_height + 16,
        ),
    ])
    .gap(6)
}
