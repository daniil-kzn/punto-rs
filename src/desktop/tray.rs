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
        [24, 48, 72]
            .into_iter()
            .filter_map(|size| icon(self.state, size))
            .collect()
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            StandardItem {
                label: self.title(),
                enabled: false,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: if self.state.active() {
                    self.state.button()
                } else {
                    "Выберите PS в меню раскладок GNOME"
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
                label: "Закрыть индикатор".into(),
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
        c.rectangle(3., 5., 18., 14.);
        c.stroke_preserve().ok()?;
        c.fill().ok()?;
        c.set_source_rgb(0.06, 0.10, 0.17);
        c.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        c.set_font_size(13.);
        let ext = c.text_extents(state.code()).ok()?;
        c.move_to(
            12. - ext.width() / 2. - ext.x_bearing(),
            12. - ext.height() / 2. - ext.y_bearing(),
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
