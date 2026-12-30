//! A layer surface cannot extend onto another output. All surfaces view the same canvas.
use crate::{answers::Sheet, curtain, outputs, pixels, place::Screen};
use othersky_desktops::{Drag, Quirks, Sees, Windows};
use rune::{
    App, AppHandle, ExclusiveZone, OverlayHandle, OverlayInput, OverlayOptions, OverlaySpec, Tx,
};
use std::sync::{Arc, Mutex};

pub struct Page {
    pub sheet: Arc<Mutex<Sheet>>,
    pub origin: [f32; 2],
    pub shut: bool,
    pub preview: crate::sky::Preview,
    pub sees: Sees,
}
impl Page {
    fn new(sheet: Arc<Mutex<Sheet>>, sees: Sees) -> Self {
        Self {
            sheet,
            origin: [0.; 2],
            shut: true,
            preview: Default::default(),
            sees,
        }
    }
}
impl curtain::Curtain for Page {
    fn shut(&mut self) -> &mut bool {
        &mut self.shut
    }
}
fn spec() -> OverlaySpec<Page> {
    OverlaySpec::new("Othersky ink", (1., 1.), |s: &Page, cx| {
        s.preview
            .paint(pixels(s, cx, crate::answers::view), s.origin)
    })
    .animate_reveal()
    .options(OverlayOptions {
        input: OverlayInput::Regions,
        prewarm: true,
        xwayland_input: true,
        ..Default::default()
    })
    .exclusive_zone(ExclusiveZone::Ignore)
}
pub struct Ink {
    quirks: &'static Quirks,
    sheet: Arc<Mutex<Sheet>>,
    pages: Vec<OverlayHandle<Page>>,
    visible: bool,
    clip: Option<Arc<crate::clip::Clip>>,
}
impl Ink {
    pub fn preview(&self) -> crate::sky::DragImage {
        crate::sky::DragImage::Fixed(self.pages.clone())
    }
    pub fn new(app: &mut App<()>, sheet: Sheet, quirks: &'static Quirks) -> Self {
        let sheet = Arc::new(Mutex::new(sheet));
        let first = app.overlay(spec(), Page::new(sheet.clone(), quirks.sees));
        Self {
            quirks,
            clip: (quirks.windows == Windows::Pixels)
                .then(|| crate::clip::Clip::watch(sheet.clone()).ok())
                .flatten(),
            sheet,
            pages: vec![first],
            visible: false,
        }
    }
    #[cfg(test)]
    pub fn pretend(sheet: Sheet, quirks: &'static Quirks) -> Self {
        Self {
            quirks,
            clip: None,
            sheet: Arc::new(Mutex::new(sheet)),
            pages: vec![OverlayHandle::pending().1],
            visible: false,
        }
    }
    pub fn place(&mut self, app: &AppHandle<()>, screens: &[Screen], size: [f32; 2]) {
        let areas = match self.quirks.windows {
            Windows::Pixels => vec![[0., 0., size[0], size[1]]],
            Windows::Xwayland | Windows::PerScreen => screens.iter().map(|s| s.area).collect(),
        };
        for page in self.pages.drain(areas.len().min(self.pages.len())..) {
            page.close()
        }
        for (i, area) in areas.into_iter().enumerate() {
            if i == self.pages.len() {
                let sheet = self.sheet.clone();
                let sees = self.quirks.sees;
                self.pages
                    .push(app.overlay(move || (spec(), Page::new(sheet, sees))));
            }
            let page = &self.pages[i];
            outputs::place(page, area);
            page.update(move |p, _| {
                p.origin = [area[0], area[1]];
                p.preview.size = [area[2], area[3]];
            });
            if self.visible {
                curtain::open(page, |_, _| {})
            } else if self.quirks.drag == Drag::Painted {
                page.show()
            }
        }
    }
    pub fn update(&self, change: impl FnOnce(&mut Sheet, &mut Tx) + Send + 'static) {
        let others = self.pages[1..].to_vec();
        let clip = self.clip.clone();
        self.pages[0].update(move |p, tx| {
            let mut sheet = p.sheet.lock().expect("ink");
            change(&mut sheet, tx);
            if let Some(clip) = clip {
                clip.update(&sheet);
            }
            for other in others {
                other.update(|_, tx| tx.animated());
            }
        })
    }
    pub fn open(&mut self, change: impl FnOnce(&mut Sheet) + Send + 'static) {
        if !self.visible
            && let Some(clip) = &self.clip
        {
            let _ = clip.before_show();
        }
        self.visible = true;
        self.update(move |s, tx| {
            change(s);
            tx.animated()
        });
        for page in &self.pages {
            curtain::open(page, |_, _| {})
        }
    }
    pub fn close(&mut self) {
        self.visible = false;
        for page in &self.pages {
            if self.quirks.drag == Drag::Painted {
                curtain::empty(page)
            } else {
                curtain::close(page)
            }
        }
    }
}
