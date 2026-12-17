use super::*;
use bruhs_models::{
    num::ToIntSaturating,
    qr::{QrCode, QrEcc},
};
use peel::{canvas, Rgb, Scene};

const QUIET: u16 = 4;

pub(super) struct PairingQr {
    pub(super) scene: Scene,
    cells: u16,
}

impl PairingQr {
    pub(super) fn encode(link: &str) -> Option<Self> {
        let code = QrCode::encode_text(link, QrEcc::Medium).ok()?;
        let size = u16::try_from(code.size()).ok()?;
        let cells = size + QUIET * 2;
        let unit = 1. / f32::from(cells);
        let mut scene = Scene::new(Rgb(255, 255, 255));
        for y in 0..size {
            let mut start = None;
            for x in 0..=size {
                if code.module(usize::from(x), usize::from(y)) {
                    start.get_or_insert(x);
                } else if let Some(left) = start.take() {
                    scene.fill(
                        f32::from(left + QUIET) * unit,
                        f32::from(y + QUIET) * unit,
                        f32::from(x - left) * unit,
                        unit,
                        Rgb(0, 0, 0),
                    );
                }
            }
        }
        Some(Self { scene, cells })
    }

    pub(super) fn view(&self, status: &Status, width: f64, height: f64) -> Option<View<Action>> {
        let beside = width >= 390.;
        let compact = !beside && height < 520.;
        let room = if beside {
            (width - 218.).min(height)
        } else {
            let controls = if compact { 206. } else { 314. };
            (height - controls).min(width)
        };
        let step = room.min(348.).to_u16_saturating() / self.cells;
        if step < 2 {
            return None;
        }
        let side = self.cells * step;
        let code = canvas("sharing-qr", "One-time pairing QR code", self.scene.clone())
            .width(side)
            .height(side);
        let action = |key, name: &'static str, command| {
            button(key, name, change(Change::Send(command)))
                .enabled(!status.busy)
                .height(if compact { 30 } else { 34 })
        };
        let mut parts = vec![offer_title(status).height(if compact { 24 } else { 28 })];
        let period = status.lifetime.label();
        let (message, lines) = if compact && status.notice.is_some() {
            (format!("Renews with use · {period}"), 20)
        } else if compact {
            (
                format!("Keep this code private. Each use renews access for {period}."),
                56,
            )
        } else {
            (
                format!("Scan on the same Wi-Fi. Keep this one-time code private. Each use renews access for {period}."),
                84,
            )
        };
        parts.push(inbox::message("sharing-offer", message).height(lines));
        if let Some(notice) = status.notice {
            parts.push(inbox::message("sharing-notice", notice).height(if compact {
                34
            } else {
                58
            }));
        }
        parts.extend([
            action("sharing-copy", "Copy link", Command::Copy),
            action("sharing-cancel", "Cancel link", Command::Cancel),
            action("sharing-stop", "Stop phone access", Command::Stop),
        ]);
        let actions = column(parts).gap(if compact { 4 } else { 6 });
        Some(if beside {
            row([code, actions]).gap(18)
        } else {
            column([code, actions]).center_items().gap(12)
        })
    }
}
