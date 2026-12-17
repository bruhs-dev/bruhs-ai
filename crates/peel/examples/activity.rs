use peel::*;

struct Activity {
    week: u16,
    scene: Scene,
    caption: String,
}

impl Activity {
    fn new(week: u16) -> Self {
        let mut scene = Scene::new(Rgb(30, 28, 27));
        let mut total = 0;
        for column in 0..28_u16 {
            for day in 0..7_u16 {
                let index = (week + column) * 7 + day;
                let count = (u32::from(index).pow(2) / 7 + u32::from(index) * 13) % 17;
                total += count;
                let tone = match count {
                    0..=3 => Rgb(57, 51, 46),
                    4..=7 => Rgb(108, 57, 34),
                    8..=11 => Rgb(172, 76, 36),
                    12..=14 => Rgb(237, 101, 36),
                    _ => Rgb(255, 173, 108),
                };
                scene.fill(
                    (f32::from(column) + 0.5) / 28.8,
                    (f32::from(day) + 0.5) / 7.8,
                    0.8 / 28.8,
                    0.8 / 7.8,
                    tone,
                );
            }
        }
        Self {
            week,
            scene,
            caption: format!("{total} edits in weeks {} to {}", week + 1, week + 28),
        }
    }
}

impl App for Activity {
    type Action = u16;
    fn view(&self) -> View<u16> {
        column([
            heading("title", "Editing activity"),
            label("caption", &self.caption),
            canvas("chart", &self.caption, self.scene.clone()),
            row([
                button("earlier", "Earlier", self.week.saturating_sub(4)).enabled(self.week > 0),
                button("later", "Later", self.week + 4).enabled(self.week < 24),
            ])
            .height(32),
        ])
        .padding(18)
    }
    fn update(&mut self, week: u16, _: &mut Context<u16>) {
        *self = Self::new(week);
    }
}

fn main() -> std::io::Result<()> {
    run("Peel · Metal canvas", 620, 312, Activity::new(24))
}
