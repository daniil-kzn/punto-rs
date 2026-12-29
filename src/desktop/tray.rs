use super::{Event, Status};
use gtk::cairo;
use ksni::{MenuItem, menu::StandardItem};

pub struct Indicator {
    pub state: Status,
    pub sender: async_channel::Sender<Event>,
}
impl ksni::Tray for Indicator {
    const MENU_ON_ACTIVATE: bool = true;
    fn id(&self) -> String {
        "punto-rs".into()
    }
    fn title(&self) -> String {
        format!("Punto RS · {}", self.state.title())
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: "Punto RS".into(),
            description: self.state.title().into(),
            ..Default::default()
        }
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        [16, 20, 22, 24, 32, 48, 72]
            .into_iter()
            .filter_map(|size| icon(self.state, size))
            .collect()
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let language = |label: &str, action: &'static str, current: Status| {
            StandardItem {
                label: format!(
                    "{}  {label}",
                    if self.state == current { "✓" } else { "  " }
                ),
                enabled: self.state.active(),
                activate: Box::new(move |this: &mut Self, _| {
                    let _ = this.sender.try_send(Event::Select(action));
                }),
                ..Default::default()
            }
            .into()
        };
        vec![
            language("EN   Английский", "english", Status::En),
            language("RU   Русский", "russian", Status::Ru),
            MenuItem::Separator,
            StandardItem {
                label: if self.state.active() {
                    self.state.button()
                } else {
                    "Нет связи с активным движком"
                }
                .into(),
                enabled: self.state.active(),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.sender.try_send(Event::Pause);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Настройки…".into(),
                icon_name: "preferences-system".into(),
                activate: Box::new(|this: &mut Self, token| {
                    let _ = this.sender.try_send(Event::Show(token));
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Выйти из Punto RS".into(),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.sender.try_send(Event::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

fn icon(state: Status, size: i32) -> Option<ksni::Icon> {
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, size, size).ok()?;
    {
        let c = cairo::Context::new(&surface).ok()?;
        c.scale(size as f64 / 24., size as f64 / 24.);
        let (r, g, b) = match state {
            Status::En | Status::Ru => (0.38, 0.94, 0.70),
            Status::Paused => (1., 0.78, 0.24),
            _ => (0.76, 0.78, 0.82),
        };
        c.set_source_rgb(r, g, b);
        c.set_line_width(5.);
        c.set_line_join(cairo::LineJoin::Round);
        c.rectangle(2.5, 3., 19., 18.);
        c.stroke_preserve().ok()?;
        c.fill().ok()?;
        c.set_source_rgb(0.06, 0.10, 0.17);
        c.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        // AppIndicator controls the slot width. Fit tall glyphs to the slot.
        c.set_font_size(17.);
        let width = c.text_extents(state.code()).ok()?.width();
        c.translate(12., 12.);
        c.scale(21. / width.max(21.), 1.);
        let ext = c.text_extents(state.code()).ok()?;
        c.move_to(
            -ext.width() / 2. - ext.x_bearing(),
            -ext.height() / 2. - ext.y_bearing(),
        );
        c.show_text(state.code()).ok()?;
    }
    let mut data = surface.data().ok()?.to_vec();
    if cfg!(target_endian = "little") {
        for pixel in data.as_chunks_mut::<4>().0 {
            pixel.reverse();
        }
    }
    Some(ksni::Icon {
        width: size,
        height: size,
        data,
    })
}

#[test]
fn language_icons_fill_the_slot_without_clipping_letters() {
    for state in [Status::En, Status::Ru] {
        for size in [16, 20, 22, 24, 32, 48, 72] {
            let image = icon(state, size).unwrap();
            let pixels = image.data.as_chunks::<4>().0;
            let ink: Vec<_> = pixels
                .iter()
                .enumerate()
                .filter(|(_, p)| p[0] > 200 && p[2] < 100)
                .map(|(i, _)| i)
                .collect();
            let n = size as usize;
            assert!(ink.iter().all(|i| i % n > 0 && i % n < n - 1));
            assert!(ink.last().unwrap() / n - ink[0] / n + 1 >= n / 2);
        }
    }
}
