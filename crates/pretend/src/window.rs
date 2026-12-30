use crate::{Report, scenes::long_text};
use anyhow::{Result, ensure};
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};
use xkeysym::Keysym;

#[derive(Default)]
pub struct Input {
    pub buttons: Vec<(u8, i16, i16, bool)>,
    pub keys: usize,
    pub terminal: usize,
    pub scroll: i32,
    pub lines: Vec<Segment>,
    text: String,
    editing: bool,
    last: Option<(i16, i16)>,
}
impl Input {
    pub fn check(&self, name: &str, report: &mut Report) {
        if self.terminal != 0 {
            report.issues.push("terminal received input");
        }
        let clicks = self
            .buttons
            .iter()
            .filter(|&&(b, x, y, down)| down && b == 1 && x < 150 && (75..125).contains(&y))
            .count();
        let expected = match name {
            "task" => self.text == "test" && clicks == 1,
            "typing" => self.text == long_text(),
            "yes" | "mouse" | "about" | "spoken-yes" | "spoken-yes-split" | "duplicate"
            | "relative" => clicks == 1,
            "drag" => {
                !self.lines.is_empty()
                    && self.last.is_none()
                    && self.buttons.last() == Some(&(1, 180, 240, false))
            }
            "scroll" => self.scroll == 3,
            "interrupt" | "no" | "spoken-no" | "withdraw-tab" | "silence" | "question"
            | "terminal" | "account" | "cancel" => self.buttons.is_empty() && self.keys == 0,
            _ => true,
        };
        if !expected {
            report.issues.push("unexpected window input");
        }
    }
}
pub struct Windows {
    c: RustConnection,
    main: Window,
    terminal: Window,
    gc: Gcontext,
    clipboard: Atom,
    utf8: Atom,
    pub input: Input,
}
impl Windows {
    pub fn open(display: &str) -> Result<Self> {
        Self::create(display, false)
    }
    pub fn desktop(display: &str) -> Result<Self> {
        Self::create(display, true)
    }
    fn create(display: &str, fixed: bool) -> Result<Self> {
        ensure!(
            display.starts_with(':')
                && display[1..]
                    .split('.')
                    .next()
                    .and_then(|n| n.parse::<u16>().ok())
                    .is_some_and(|n| n > 0),
            "Use a private Xvfb display"
        );
        let (c, index) = x11rb::connect(Some(display))?;
        let root = &c.setup().roots[index];
        let main = c.generate_id()?;
        let terminal = c.generate_id()?;
        for (win, x, w, h, class) in [
            (main, 0, 500, 330, b"target\0Pretend\0".as_slice()),
            (terminal, 520, 180, 140, b"term\0XTerm\0"),
        ] {
            let mask = EventMask::EXPOSURE
                | EventMask::KEY_PRESS
                | EventMask::KEY_RELEASE
                | EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::BUTTON1_MOTION;
            c.create_window(
                root.root_depth,
                win,
                root.root,
                x,
                0,
                w,
                h,
                0,
                WindowClass::INPUT_OUTPUT,
                root.root_visual,
                &CreateWindowAux::new()
                    // Keep fixture pixels at their scripted coordinates under xfwm4.
                    .override_redirect(u32::from(fixed))
                    .background_pixel(root.white_pixel)
                    .event_mask(mask),
            )?
            .check()?;
            c.change_property8(
                PropMode::REPLACE,
                win,
                AtomEnum::WM_CLASS,
                AtomEnum::STRING,
                class,
            )?;
            c.map_window(win)?;
        }
        let gc = c.generate_id()?;
        c.create_gc(
            gc,
            main,
            &CreateGCAux::new()
                .foreground(0)
                .background(root.white_pixel)
                .line_width(3),
        )?;
        c.image_text8(terminal, gc, 12, 40, b"XTerm: no input")?;
        let clipboard = c.intern_atom(false, b"CLIPBOARD")?.reply()?.atom;
        let utf8 = c.intern_atom(false, b"UTF8_STRING")?.reply()?.atom;
        let windows = Self {
            c,
            main,
            terminal,
            gc,
            clipboard,
            utf8,
            input: Input::default(),
        };
        windows.draw()?;
        Ok(windows)
    }
    pub fn reset(&mut self) -> Result<()> {
        self.input = Input::default();
        self.draw()
    }
    fn draw(&self) -> Result<()> {
        let c = &self.c;
        let w = self.main;
        let g = self.gc;
        c.clear_area(false, w, 0, 0, 0, 0)?;
        let rect = |x, y, width, height| Rectangle {
            x,
            y,
            width,
            height,
        };
        c.poly_rectangle(
            w,
            g,
            &[
                rect(12, 12, 470, 46),
                rect(12, 75, 137, 50),
                rect(166, 75, 130, 50),
                rect(12, 145, 283, 170),
                rect(315, 145, 167, 170),
            ],
        )?;
        if self
            .input
            .buttons
            .iter()
            .any(|&(b, x, y, d)| b == 1 && d && x < 150 && (75..125).contains(&y))
        {
            c.change_gc(g, &ChangeGCAux::new().foreground(0x00cc00))?;
            c.poly_fill_rectangle(w, g, &[rect(14, 77, 133, 46)])?;
            c.change_gc(g, &ChangeGCAux::new().foreground(0))?;
        }
        let text: String = self
            .input
            .text
            .chars()
            .take(65)
            .map(|ch| {
                if ch.is_ascii_graphic() || ch == ' ' {
                    ch
                } else {
                    '?'
                }
            })
            .collect();
        c.image_text8(w, g, 22, 40, text.as_bytes())?;
        c.image_text8(w, g, 75, 105, b"Go")?;
        c.image_text8(w, g, 210, 105, b"Clear")?;
        for row in 0..7 {
            c.image_text8(
                w,
                g,
                335,
                165 + row * 22,
                format!("Item {}", self.input.scroll + i32::from(row) + 1).as_bytes(),
            )?;
        }
        if !self.input.lines.is_empty() {
            c.poly_segment(w, g, &self.input.lines)?;
        }
        c.flush()?;
        Ok(())
    }
    fn key(&mut self, e: KeyPressEvent) -> Result<()> {
        self.input.keys += 1;
        if !self.input.editing {
            return Ok(());
        }
        let keys = self.c.get_keyboard_mapping(e.detail, 1)?.reply()?.keysyms;
        let index = usize::from(e.state.contains(KeyButMask::SHIFT));
        let key = Keysym::new(*keys.get(index).unwrap_or(&0));
        if e.state.contains(KeyButMask::CONTROL) && key == Keysym::v
            || e.state.contains(KeyButMask::SHIFT) && key == Keysym::Insert
        {
            self.c.convert_selection(
                self.main,
                self.clipboard,
                self.utf8,
                self.clipboard,
                e.time,
            )?;
        } else if key == Keysym::BackSpace {
            self.input.text.pop();
        } else if let Some(ch) = key.key_char() {
            self.input.text.push(ch);
        }
        Ok(())
    }
    pub fn poll(&mut self) -> Result<()> {
        let mut dirty = false;
        while let Some(event) = self.c.poll_for_event()? {
            dirty = true;
            match event {
                Event::Expose(e) if e.window == self.terminal => {
                    self.c
                        .image_text8(self.terminal, self.gc, 12, 40, b"XTerm: no input")?;
                }
                Event::ButtonPress(e) | Event::ButtonRelease(e) => {
                    if e.event == self.terminal {
                        self.input.terminal += 1;
                        continue;
                    }
                    let (x, y) = (e.event_x, e.event_y);
                    let down = e.response_type & 127 == BUTTON_PRESS_EVENT;
                    self.input.buttons.push((e.detail, x, y, down));
                    if !down {
                        self.input.last = None;
                        continue;
                    }
                    match e.detail {
                        1 => {
                            self.c
                                .set_input_focus(InputFocus::PARENT, self.main, e.time)?;
                            self.input.editing = y < 60;
                            if x < 300 && y >= 145 {
                                self.input.last = Some((x, y));
                            }
                            if (166..296).contains(&x) && (75..125).contains(&y) {
                                self.input.text.clear();
                                self.input.lines.clear();
                            }
                        }
                        4 | 5 if x >= 315 && y >= 145 => {
                            self.input.scroll =
                                (self.input.scroll + if e.detail == 5 { 1 } else { -1 }).max(0)
                        }
                        _ => {}
                    }
                }
                Event::MotionNotify(e) => {
                    if let Some((x1, y1)) = self.input.last {
                        let (x2, y2) = (e.event_x, e.event_y);
                        self.input.lines.push(Segment { x1, y1, x2, y2 });
                        self.input.last = Some((x2, y2));
                    }
                }
                Event::KeyPress(e) | Event::KeyRelease(e) if e.event == self.terminal => {
                    self.input.terminal += 1
                }
                Event::KeyPress(e) => self.key(e)?,
                Event::SelectionNotify(e) if e.property == self.clipboard => {
                    let value = self
                        .c
                        .get_property(true, self.main, self.clipboard, self.utf8, 0, 65536)?
                        .reply()?
                        .value;
                    self.input.text.push_str(std::str::from_utf8(&value)?);
                }
                _ => {}
            }
        }
        if dirty {
            self.draw()?
        }
        Ok(())
    }
}
