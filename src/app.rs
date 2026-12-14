// made by CasualArclamp
//! The window: one form with the page and its pictures, the transcoder, the
//! settings of the modem, the timeline bar and *Save .rnei…*.
//!
//! The layout is the RNEI maker of DecDSSS (Rory's mockup 5 for DecHAMDRM),
//! with a Modem switch and the transcoder of mockup 1: a line with the format,
//! the air time to fit and *Fit*, then for each picture the bytes before and
//! after, a quality slider and its seconds in each pass. A row shows the
//! picture before and after when the pointer is on it.
//!
//! Rust note: an `eframe` application draws itself again on every frame from
//! its own fields (`App::ui`). The transcoder runs in other threads; they send
//! their results back through a channel (`mpsc`), which the window reads at
//! the start of each frame.

use crate::modem::{self, Modem, NamedFile, Settings};
use crate::transcode::{self, Encoded, Format, MAX_SIDES};
use eframe::egui::{self, Color32, RichText, TextureHandle};
use hamdrm_core::params::{Bandwidth, Guard, Interleave, Mode as OfdmMode, Qam};
use image::RgbaImage;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// One colour for each file in the timeline, used again after the last (the
/// same as the Carousel kind of DecHAMDRM).
const COLOURS: [Color32; 6] = [
    Color32::from_rgb(232, 176, 72),
    Color32::from_rgb(86, 182, 236),
    Color32::from_rgb(60, 200, 140),
    Color32::from_rgb(230, 110, 150),
    Color32::from_rgb(160, 130, 240),
    Color32::from_rgb(120, 200, 210),
];
// DecSAT's colours, as DecHAMDRM and DecDSSS have them.
const BG: Color32 = Color32::from_rgb(17, 17, 18);
const PANEL: Color32 = Color32::from_rgb(27, 27, 28);
const TEXT: Color32 = Color32::from_rgb(214, 214, 214);
const DIM: Color32 = Color32::from_rgb(140, 140, 144);
const FAINT: Color32 = Color32::from_rgb(94, 94, 98);
const GOOD: Color32 = Color32::from_rgb(110, 220, 110);
const BAD: Color32 = Color32::from_rgb(230, 110, 110);
const AMBER: Color32 = Color32::from_rgb(255, 196, 80);

/// A picture that the transcoder can change.
struct Pic {
    src: Arc<RgbaImage>,
    /// The quality of the result to make (1 to 100).
    quality: u8,
    /// The slider; it becomes `quality` when the drag stops.
    slider: u8,
    /// The last result; it is current if its settings are those of now.
    out: Option<Encoded>,
    /// The number of the encode in progress for this picture, if any.
    pending: Option<u64>,
    error: Option<String>,
    /// Before and after, for the preview, with the key of the result they show.
    tex: Option<(String, TextureHandle, TextureHandle)>,
}

/// A file of the carousel.
struct Item {
    name: String,
    data: Vec<u8>,
    /// The program found it in the page; the user did not add it.
    found: bool,
    /// Set for a picture (not for the page or other files).
    pic: Option<Pic>,
}

impl Item {
    fn new(name: String, data: Vec<u8>, found: bool, first: bool) -> Item {
        // The page is the first file; pictures after it can be transcoded.
        let pic = (!first && transcode::is_picture(&name))
            .then(|| transcode::decode(&name, &data).ok())
            .flatten()
            .map(|img| Pic {
                src: Arc::new(img),
                quality: 50,
                slider: 50,
                out: None,
                pending: None,
                error: None,
                tex: None,
            });
        Item {
            name,
            data,
            found,
            pic,
        }
    }

    fn read(path: &Path, found: bool, first: bool) -> Result<Item, String> {
        let data =
            std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(Item::new(name, data, found, first))
    }
}

/// Seconds of each file in one pass and of the whole carousel, or what stops them.
type Times = Result<(Vec<f64>, f64), String>;

/// A file of the carousel in the fit: as it is, or picture `k` under its new
/// name.
enum Slot {
    File(String, Vec<u8>),
    Pic(usize, String),
}

/// What a transcoder thread sends back.
enum Msg {
    Encoded {
        name: String,
        job: u64,
        result: Result<Encoded, String>,
    },
    Progress(String),
    Fitted {
        job: u64,
        result: Result<(transcode::Fit, Vec<(String, Encoded)>), String>,
    },
}

/// What an unattended run does (tests and pictures for the documents).
#[derive(Default)]
pub struct Auto {
    pub save: Option<PathBuf>,
    pub screenshot: Option<PathBuf>,
    pub after: f64,
    pub requested_at: Option<Instant>,
    /// Fit the pictures to this many seconds when the window starts.
    pub fit: Option<f64>,
    pub hover: Option<usize>,
}

pub struct App {
    items: Vec<Item>,
    /// Where the page came from: the folder the save dialog opens in.
    folder: Option<PathBuf>,
    set: Settings,
    /// The page was repaired when it was opened (`modem::repair_page`).
    repaired: bool,
    note: String,
    bad: bool,
    /// The transcoder: off, or the format of the pictures.
    format: Option<Format>,
    max_side: Option<u32>,
    /// The air time to fit, seconds.
    target_s: f64,
    fitting: Option<u64>,
    fit_note: String,
    jobs: u64,
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,
    /// The air times of the last files and settings: found again only when
    /// they change (the DecHAMDRM numbers compress each file).
    times: Option<(u64, Times)>,
    auto: Auto,
    started: Instant,
}

impl App {
    pub fn new(modem: Modem, format: Option<Format>, max_side: Option<u32>, auto: Auto) -> App {
        let (tx, rx) = mpsc::channel();
        App {
            items: Vec::new(),
            folder: None,
            set: Settings::new(modem),
            repaired: false,
            note: String::new(),
            bad: false,
            format,
            max_side,
            target_s: auto.fit.unwrap_or(300.0),
            fitting: None,
            fit_note: String::new(),
            jobs: 0,
            tx,
            rx,
            times: None,
            auto,
            started: Instant::now(),
        }
    }

    fn say(&mut self, text: String) {
        self.note = text;
        self.bad = false;
    }

    fn fail(&mut self, text: String) {
        self.note = text;
        self.bad = true;
    }

    /// Opens a page (the pictures it names come with it) or a `.rnei` file.
    pub fn open(&mut self, path: &Path) {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => return self.fail(format!("cannot read {}: {e}", path.display())),
        };
        self.folder = path.parent().map(Path::to_path_buf);
        if modem::modem_of(&bytes).is_some() || bytes.starts_with(b"RNEI 2") {
            match modem::read(&bytes, &self.set) {
                Ok((set, files)) => {
                    self.set = set;
                    self.items = files
                        .into_iter()
                        .enumerate()
                        .map(|(i, (n, d))| Item::new(n, d, false, i == 0))
                        .collect();
                    self.repaired = false;
                    self.say(format!(
                        "opened {} ({}) to change it",
                        path.display(),
                        self.set.modem.label()
                    ));
                }
                Err(e) => self.fail(e),
            }
            return;
        }
        let mut page = match Item::read(path, false, true) {
            Ok(p) => p,
            Err(e) => return self.fail(e),
        };
        // A page saved from a browser has lost the first value of its statistics,
        // and its script stops: put the value back (`modem::repair_page`).
        self.repaired = match modem::repair_page(&page.data) {
            Some(data) => {
                page.data = data;
                true
            }
            None => false,
        };
        self.items = vec![page];
        let mut found = 0;
        match modem::pictures_of(path) {
            Ok(paths) => {
                for p in paths {
                    match Item::read(&p, true, false) {
                        Ok(item) => {
                            self.items.push(item);
                            found += 1;
                        }
                        Err(e) => return self.fail(e),
                    }
                }
            }
            Err(e) => return self.fail(format!("cannot look for the pictures: {e}")),
        }
        let mut text = match found {
            0 => "the page names no file that is beside it".to_string(),
            n => format!("found {n} file(s) that the page names"),
        };
        if self.repaired {
            text.push_str(
                ". The page was saved from a browser and had no first data00 value: \
                 the value is put back, so its script runs. Your file is not changed.",
            );
        }
        self.say(text);
    }

    /// Adds a file after the others. A file with a name that is there already
    /// takes the place of the old one.
    fn add(&mut self, path: &Path) {
        if self.items.is_empty() {
            return self.open(path);
        }
        match Item::read(path, false, false) {
            Ok(item) => match self.items.iter().position(|i| i.name == item.name) {
                Some(at) => self.items[at] = item,
                None => self.items.push(item),
            },
            Err(e) => self.fail(e),
        }
    }

    /// The result of a picture, if it is current for the transcoder settings.
    fn current<'a>(&self, pic: &'a Pic) -> Option<&'a Encoded> {
        let f = self.format?;
        pic.out
            .as_ref()
            .filter(|o| o.format == f && o.max_side == self.max_side && o.quality == pic.quality)
    }

    /// The files as they go on the air: transcoded pictures with their new
    /// names, and the page with its links changed to those names.
    fn files(&self) -> Vec<NamedFile> {
        let mut renames = Vec::new();
        let mut files: Vec<NamedFile> = self
            .items
            .iter()
            .map(|i| match i.pic.as_ref().and_then(|p| self.current(p)) {
                Some(e) => {
                    let new = transcode::new_name(&i.name, e.format);
                    if new != i.name {
                        renames.push((i.name.clone(), new.clone()));
                    }
                    (new, e.bytes.clone())
                }
                None => (i.name.clone(), i.data.clone()),
            })
            .collect();
        if let Some(page) = files.first_mut()
            && !renames.is_empty()
        {
            page.1 = transcode::rewrite_links(&page.1, &renames);
        }
        files
    }

    /// True while a picture waits for the transcoder.
    fn waiting(&self) -> bool {
        self.fitting.is_some()
            || (self.format.is_some()
                && self
                    .items
                    .iter()
                    .filter_map(|i| i.pic.as_ref())
                    .any(|p| p.error.is_none() && self.current(p).is_none()))
    }

    fn bundle(&self) -> Result<Vec<u8>, String> {
        if self.items.is_empty() {
            return Err("choose a page".into());
        }
        if self.waiting() {
            return Err("the transcoder is not ready".into());
        }
        self.set.write(self.files())
    }

    fn save(&mut self, path: &Path) {
        match self.bundle() {
            Ok(bytes) => match std::fs::write(path, &bytes) {
                Ok(()) => self.say(format!(
                    "saved {} ({} bytes) for {}. Load it in {}.",
                    path.display(),
                    bytes.len(),
                    self.set.modem.label(),
                    match self.set.modem {
                        Modem::Dsss => "DecDSSS: Choose… in the Transmit panel",
                        Modem::Hamdrm => "DecHAMDRM: Carousel, then Open .rnei…",
                    }
                )),
                Err(e) => self.fail(format!("cannot write {}: {e}", path.display())),
            },
            Err(e) => self.fail(e),
        }
    }

    /// Seconds of each file in one pass, and of the whole transmission.
    fn times(&mut self) -> Times {
        use std::hash::{Hash, Hasher};
        let files = self.files();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        format!("{:?}", self.set).hash(&mut h);
        for (n, d) in &files {
            n.hash(&mut h);
            d.hash(&mut h);
        }
        let key = h.finish();
        if self.times.as_ref().is_none_or(|(k, _)| *k != key) {
            let t = if files.is_empty() {
                Err("choose a page".to_string())
            } else {
                self.set.times(&files)
            };
            self.times = Some((key, t));
        }
        self.times.as_ref().expect("set above").1.clone()
    }

    // ------------------------------------------------------------ transcoder

    /// Starts an encode for each picture whose result is not current.
    fn schedule(&mut self, ctx: &egui::Context) {
        let Some(format) = self.format else {
            return;
        };
        if self.fitting.is_some() {
            return;
        }
        let max_side = self.max_side;
        for i in 0..self.items.len() {
            let Some(p) = self.items[i].pic.as_ref() else {
                continue;
            };
            if p.pending.is_some() || p.error.is_some() || self.current(p).is_some() {
                continue;
            }
            self.jobs += 1;
            let job = self.jobs;
            let (name, src, q) = (self.items[i].name.clone(), p.src.clone(), p.quality);
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let result = transcode::encode_checked(&src, format, q, max_side);
                let _ = tx.send(Msg::Encoded { name, job, result });
                ctx.request_repaint();
            });
            if let Some(p) = self.items[i].pic.as_mut() {
                p.pending = Some(job);
            }
        }
    }

    /// Fits all pictures to the target air time, in a thread.
    fn start_fit(&mut self, ctx: &egui::Context) {
        let Some(format) = self.format else {
            return;
        };
        let pics: Vec<(String, Arc<RgbaImage>)> = self
            .items
            .iter()
            .filter_map(|i| i.pic.as_ref().map(|p| (i.name.clone(), p.src.clone())))
            .collect();
        if pics.is_empty() {
            self.fit_note = "there is no picture to transcode".into();
            return;
        }
        // The carousel as the fit sees it: the other files as they are (the
        // page with its new links), and a place for each picture.
        let renames: Vec<(String, String)> = pics
            .iter()
            .map(|(n, _)| (n.clone(), transcode::new_name(n, format)))
            .collect();
        let mut k = 0;
        let layout: Vec<Slot> = self
            .items
            .iter()
            .enumerate()
            .map(|(at, i)| {
                if i.pic.is_some() {
                    k += 1;
                    Slot::Pic(k - 1, transcode::new_name(&i.name, format))
                } else if at == 0 {
                    Slot::File(i.name.clone(), transcode::rewrite_links(&i.data, &renames))
                } else {
                    Slot::File(i.name.clone(), i.data.clone())
                }
            })
            .collect();
        self.jobs += 1;
        let job = self.jobs;
        self.fitting = Some(job);
        self.fit_note = "measuring the pictures…".into();
        let (set, target, max_side) = (self.set.clone(), self.target_s, self.max_side);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = run_fit(&set, &layout, &pics, format, max_side, target, &|m| {
                let _ = tx.send(Msg::Progress(m));
                ctx.request_repaint();
            });
            let _ = tx.send(Msg::Fitted { job, result });
            ctx.request_repaint();
        });
    }

    /// The results of the threads.
    fn receive(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Encoded { name, job, result } => {
                    if let Some(p) = self
                        .items
                        .iter_mut()
                        .find(|i| i.name == name)
                        .and_then(|i| i.pic.as_mut())
                        .filter(|p| p.pending == Some(job))
                    {
                        p.pending = None;
                        match result {
                            Ok(e) => {
                                p.out = Some(e);
                                p.error = None;
                            }
                            Err(e) => p.error = Some(e),
                        }
                    }
                }
                Msg::Progress(text) => {
                    if self.fitting.is_some() {
                        self.fit_note = text;
                    }
                }
                Msg::Fitted { job, result } => {
                    if self.fitting != Some(job) {
                        continue;
                    }
                    self.fitting = None;
                    match result {
                        Ok((fit, outs)) => {
                            for (name, e) in outs {
                                if let Some(p) = self
                                    .items
                                    .iter_mut()
                                    .find(|i| i.name == name)
                                    .and_then(|i| i.pic.as_mut())
                                {
                                    p.quality = e.quality;
                                    p.slider = e.quality;
                                    p.out = Some(e);
                                    p.pending = None;
                                    p.error = None;
                                }
                            }
                            self.fit_note = match fit.quality {
                                Some(q) => format!(
                                    "all pictures at quality {q}: {} on the air",
                                    air_time(fit.seconds)
                                ),
                                None => format!(
                                    "does not fit: at the lowest quality the carousel lasts {}",
                                    air_time(fit.seconds)
                                ),
                            };
                        }
                        Err(e) => self.fit_note = e,
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------ the form

    /// The page row and the list of the other files with the transcoder.
    fn files_ui(&mut self, ui: &mut egui::Ui) {
        ui.label("Page");
        ui.horizontal(|ui| {
            if ui.button("Choose…").clicked()
                && let Some(p) = rfd::FileDialog::new()
                    .add_filter("Pages", &["html", "htm"])
                    .add_filter("Radiogram set (.rnei)", &["rnei"])
                    .add_filter("All files", &["*"])
                    .pick_file()
            {
                self.open(&p);
            }
            if ui.button("Open .rnei…").clicked()
                && let Some(p) = rfd::FileDialog::new()
                    .add_filter("Radiogram set (.rnei)", &["rnei"])
                    .pick_file()
            {
                self.open(&p);
            }
            match self.items.first() {
                Some(page) => {
                    ui.label(RichText::new(&page.name).strong().color(TEXT));
                    ui.label(RichText::new(kb(page.data.len())).color(DIM));
                    if self.repaired {
                        ui.label(RichText::new("repaired").color(GOOD).small())
                            .on_hover_text(
                                "The page was saved from a browser, which removed the first \
                                 value of its reception statistics. Its script then stops and \
                                 nothing on the page moves. The value is back in the copy that \
                                 goes into the .rnei file.",
                            );
                    }
                    no_stats(ui, &page.name);
                }
                None => {
                    ui.label(
                        RichText::new("none: choose a page, or drop one on the window")
                            .color(FAINT),
                    );
                }
            }
        });
        ui.end_row();

        ui.label("Pictures");
        ui.vertical(|ui| {
            self.fit_line(ui);
            self.picture_rows(ui);
        });
        ui.end_row();
    }

    /// Mockup 1, the line on top: format, air time, Fit, largest side.
    fn fit_line(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Transcode").color(DIM));
            let mut f = self.format;
            ui.selectable_value(&mut f, None, "off")
                .on_hover_text("The pictures go as they are.");
            ui.selectable_value(&mut f, Some(Format::Avif), "AVIF")
                .on_hover_text("The smallest files. All current browsers show AVIF.");
            ui.selectable_value(&mut f, Some(Format::Webp), "WebP")
                .on_hover_text("Small files. All current browsers show WebP.");
            if f != self.format {
                self.format = f;
                self.fit_note.clear();
            }
            if self.format.is_none() {
                return;
            }
            ui.label(RichText::new("fit to").color(DIM));
            let mut minutes = self.target_s / 60.0;
            ui.spacing_mut().slider_width = 110.0;
            ui.add(egui::Slider::new(&mut minutes, 1.0..=30.0).show_value(false))
                .on_hover_text(
                    "The air time of the whole carousel, with all passes. Fit finds the highest \
                 quality, the same for all pictures, at which it is this long or shorter.",
                );
            // Whole seconds; a value from --fit stays as it is.
            let secs = (minutes * 60.0).round();
            if (secs - self.target_s).abs() >= 1.0 {
                self.target_s = secs;
            }
            ui.label(RichText::new(air_time(self.target_s)).strong().color(TEXT));
            let busy = self.fitting.is_some();
            if ui
                .add_enabled(!busy && !self.items.is_empty(), egui::Button::new("Fit"))
                .clicked()
            {
                self.start_fit(&ctx);
            }
            ui.label(RichText::new("max").color(DIM));
            egui::ComboBox::from_id_salt("max_side")
                .width(70.0)
                .selected_text(side_label(self.max_side))
                .show_ui(ui, |ui| {
                    for s in MAX_SIDES {
                        ui.selectable_value(&mut self.max_side, s, side_label(s));
                    }
                })
                .response
                .on_hover_text("The longest side of each picture after the transcoder.");
        });
        if self.format.is_some() {
            if !self.fit_note.is_empty() {
                let bad = self.fit_note.starts_with("does not fit");
                ui.label(
                    RichText::new(&self.fit_note)
                        .color(if bad { BAD } else { DIM })
                        .small(),
                );
            }
            if self.set.cuts_extensions() {
                ui.label(
                    RichText::new(
                        "HamDRM with Reed–Solomon keeps 3 characters of an extension: \
                         .avif and .webp arrive as .avi and .web, and a browser does not \
                         show them. Set Reed–Solomon off or use SuperHAMDRM.",
                    )
                    .color(AMBER)
                    .small(),
                );
            }
        }
    }

    /// One row for each file after the page.
    fn picture_rows(&mut self, ui: &mut egui::Ui) {
        let per = self.times().ok().map(|(p, _)| p);
        let format = self.format;
        // The row to remove or move, done after the loop (the list is on loan
        // to the loop while it runs).
        let mut remove = None;
        let mut up = None;
        let mut hovered = None;
        for i in 1..self.items.len() {
            let current = self.items[i]
                .pic
                .as_ref()
                .and_then(|p| self.current(p))
                .map(|e| e.bytes.len());
            let item = &mut self.items[i];
            let row = ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(dot, 1.0, COLOURS[i % COLOURS.len()]);
                ui.add_sized(
                    [140.0, 18.0],
                    egui::Label::new(RichText::new(&item.name).color(TEXT)).truncate(),
                );
                match (format, item.pic.as_mut()) {
                    (Some(_), Some(p)) => {
                        ui.label(RichText::new(format!("{} →", kb(item.data.len()))).color(DIM));
                        match (&p.error, current) {
                            (Some(e), _) => {
                                ui.label(RichText::new("error").color(BAD)).on_hover_text(e);
                            }
                            (None, Some(n)) => {
                                ui.add_sized(
                                    [52.0, 18.0],
                                    egui::Label::new(RichText::new(kb(n)).color(GOOD)),
                                );
                            }
                            (None, None) => {
                                ui.add_sized([52.0, 18.0], egui::Spinner::new().size(12.0));
                            }
                        }
                        ui.spacing_mut().slider_width = 80.0;
                        let s = ui
                            .add(egui::Slider::new(&mut p.slider, 1..=100).show_value(false))
                            .on_hover_text("The quality of this picture: 1 is the smallest file.");
                        // Encode again when the slider stops, not at each step.
                        if p.slider != p.quality && !s.dragged() {
                            p.quality = p.slider;
                            p.error = None;
                        }
                        ui.label(RichText::new(format!("q {:>3}", p.slider)).color(DIM));
                    }
                    _ => {
                        ui.label(RichText::new(kb(item.data.len())).color(DIM));
                    }
                }
                if let Some(s) = per.as_ref().and_then(|p| p.get(i)) {
                    ui.label(RichText::new(format!("{} a pass", air_time(*s))).color(DIM));
                }
                if item.found {
                    ui.label(RichText::new("found in page").color(FAINT).small());
                }
                no_stats(ui, &item.name);
                if i > 1
                    && ui
                        .small_button("▲")
                        .on_hover_text("Send it earlier")
                        .clicked()
                {
                    up = Some(i);
                }
                if ui
                    .small_button("✖")
                    .on_hover_text("Remove from the set")
                    .clicked()
                {
                    remove = Some(i);
                }
            });
            if row.response.contains_pointer() || self.auto.hover == Some(i) {
                hovered = Some((i, row.response.rect));
            }
        }
        if let Some((i, rect)) = hovered {
            self.preview(ui, i, rect);
        }
        if let Some(i) = up {
            self.items.swap(i, i - 1);
        }
        if let Some(i) = remove {
            self.items.remove(i);
        }
        if self.items.len() <= 1 {
            ui.label(RichText::new("none").color(FAINT));
        }
        if ui
            .add_enabled(!self.items.is_empty(), egui::Button::new("Add…"))
            .clicked()
            && let Some(paths) = rfd::FileDialog::new().pick_files()
        {
            for p in paths {
                self.add(&p);
            }
        }
    }

    /// Before and after of picture `i`, beside its row.
    fn preview(&mut self, ui: &mut egui::Ui, i: usize, row: egui::Rect) {
        let Some(format) = self.format else {
            return;
        };
        let max_side = self.max_side;
        let current = self.items[i]
            .pic
            .as_ref()
            .and_then(|p| self.current(p))
            .cloned();
        let Some(e) = current else {
            return;
        };
        let name = self.items[i].name.clone();
        let orig = self.items[i].data.len();
        let Some(p) = self.items[i].pic.as_mut() else {
            return;
        };
        let key = format!("{format:?} {} {max_side:?} {}", e.quality, e.bytes.len());
        if p.tex.as_ref().is_none_or(|(k, _, _)| *k != key) {
            let before = transcode::scaled(&p.src, max_side);
            let tex = |name: &str, img: &RgbaImage| {
                let (w, h) = img.dimensions();
                ui.ctx().load_texture(
                    name,
                    egui::ColorImage::from_rgba_unmultiplied(
                        [w as usize, h as usize],
                        img.as_raw(),
                    ),
                    egui::TextureOptions::LINEAR,
                )
            };
            p.tex = Some((key, tex("before", &before), tex("after", &e.after)));
        }
        let (_, before, after) = p.tex.clone().expect("set above");
        // Each picture at most 300 points wide, side by side, below the row.
        let size = before.size_vec2();
        let k = (300.0 / size.x).min(220.0 / size.y).min(1.0);
        let shown = size * k;
        egui::Area::new(egui::Id::new("preview"))
            .order(egui::Order::Tooltip)
            .fixed_pos(row.left_bottom() + egui::vec2(16.0, 4.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).fill(PANEL).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(format!("before: {name}, {}", kb(orig))).color(DIM),
                            );
                            ui.image((before.id(), shown));
                        });
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "after: {} q {}, {}",
                                    format.label(),
                                    e.quality,
                                    kb(e.bytes.len())
                                ))
                                .color(GOOD),
                            );
                            ui.image((after.id(), shown));
                        });
                    });
                });
            });
    }

    fn settings_ui(&mut self, ui: &mut egui::Ui) {
        ui.label("Modem");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.set.modem, Modem::Dsss, "DecDSSS")
                .on_hover_text("Spread-spectrum modes of DecDSSS (RNEI uses the 4 kHz profile).");
            ui.selectable_value(&mut self.set.modem, Modem::Hamdrm, "DecHAMDRM")
                .on_hover_text("HamDRM (EasyPal, EasyDRF, QSSTV) or SuperHAMDRM.");
        });
        ui.end_row();

        ui.label("Callsign");
        ui.add(
            egui::TextEdit::singleline(self.set.call_mut())
                .char_limit(9)
                .desired_width(110.0),
        );
        ui.end_row();

        match self.set.modem {
            Modem::Dsss => self.dsss_ui(ui),
            Modem::Hamdrm => self.ham_ui(ui),
        }

        ui.label("Passes");
        ui.add(egui::Slider::new(self.set.repeat_mut(), 1..=8))
            .on_hover_text(
                "Pass 1 of all files goes first, then pass 2 of all files. A receiver that \
             missed a part in pass 1 gets it in pass 2.",
            );
        ui.end_row();

        ui.label("Waterfall ID");
        ui.checkbox(
            self.set.wfid_mut(),
            "write the callsign on the waterfall first",
        );
        ui.end_row();
    }

    /// The DecDSSS settings (as its own maker had them).
    fn dsss_ui(&mut self, ui: &mut egui::Ui) {
        let b = &mut self.set.dsss;
        ui.label("Bandwidth");
        ui.horizontal(|ui| {
            for p in decdsss_core::Profile::ALL {
                ui.selectable_value(&mut b.profile, p, p.label());
            }
        });
        ui.end_row();

        ui.label("Mode");
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("mode")
                .selected_text(b.mode.name())
                .show_ui(ui, |ui| {
                    for m in decdsss_core::Mode::all() {
                        ui.selectable_value(&mut b.mode, m, m.name());
                    }
                });
            ui.label("depth");
            for d in decdsss_phy::framing::DEPTHS {
                ui.selectable_value(&mut b.depth, d, d.to_string());
            }
        });
        ui.end_row();

        ui.label("Coded frames");
        ui.add(
            egui::Slider::new(&mut b.parity, 0.0..=100.0)
                .suffix(" % extra")
                .fixed_decimals(0),
        );
        ui.end_row();

        ui.label("Preamble every");
        ui.add(
            egui::Slider::new(&mut b.resync, 5.0..=120.0)
                .suffix(" s")
                .fixed_decimals(0),
        );
        ui.end_row();
    }

    /// The DecHAMDRM settings: HamDRM or SuperHAMDRM.
    fn ham_ui(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.set.ham;
        ui.label("Kind");
        ui.horizontal(|ui| {
            let mut sup = s.sup.is_some();
            ui.selectable_value(&mut sup, false, "HamDRM")
                .on_hover_text("EasyPal, EasyDRF and QSSTV receive it too.");
            ui.selectable_value(&mut sup, true, "SuperHAMDRM")
                .on_hover_text(
                    "LDPC + BCH codes and a fountain code for each file. Only DecHAMDRM \
                 receives it.",
                );
            match (sup, s.sup) {
                (true, None) => s.sup = Some(3),
                (false, Some(_)) => {
                    s.sup = None;
                    // HamDRM has no 4 kHz layout.
                    if s.bandwidth == Bandwidth::Four {
                        s.bandwidth = Bandwidth::Wide;
                    }
                }
                _ => {}
            }
        });
        ui.end_row();

        ui.label("OFDM mode");
        ui.horizontal(|ui| {
            for m in OfdmMode::ALL {
                ui.selectable_value(&mut s.ofdm, m, m.to_string());
            }
        });
        ui.end_row();

        ui.label("Bandwidth");
        ui.horizontal(|ui| {
            for bw in Bandwidth::ALL {
                ui.selectable_value(&mut s.bandwidth, bw, bw.to_string());
            }
            if s.sup.is_some() {
                ui.selectable_value(&mut s.bandwidth, Bandwidth::Four, "4 kHz")
                    .on_hover_text(
                        "400 Hz to 4.3 kHz: the path must pass audio to 4.4 kHz (an AM \
                         or FM transmitter, not an SSB filter of 2.7 kHz).",
                    );
            }
        });
        ui.end_row();

        match s.sup {
            Some(mut m) => {
                ui.label("Mode");
                egui::ComboBox::from_id_salt("super")
                    .selected_text(format!("Super {m} ({})", hamdrm_super::LADDER[m]))
                    .show_ui(ui, |ui| {
                        for (i, mc) in hamdrm_super::LADDER.iter().enumerate() {
                            ui.selectable_value(&mut m, i, format!("Super {i} ({mc})"));
                        }
                    });
                s.sup = Some(m);
                ui.end_row();

                ui.label("Guard");
                ui.horizontal(|ui| {
                    for g in Guard::ALL {
                        if s.ofdm.with_guard(g).is_some() {
                            ui.selectable_value(
                                &mut s.guard,
                                g,
                                hamdrm_engine::rnei::guard_name(g),
                            );
                        }
                    }
                });
                if s.ofdm.with_guard(s.guard).is_none() {
                    s.guard = Guard::Standard;
                }
                ui.end_row();

                ui.label("Interleave");
                ui.horizontal(|ui| {
                    for d in hamdrm_super::DEPTHS {
                        let t = if d == 1 {
                            "off".to_string()
                        } else {
                            format!("{d} groups")
                        };
                        ui.selectable_value(&mut s.depth, d, t);
                    }
                });
                ui.end_row();

                ui.label("Extra");
                ui.add(egui::Slider::new(&mut s.extra, 0..=100).suffix(" % repair blocks"))
                    .on_hover_text(
                        "Repair blocks in each pass, in percent of the file. Each later \
                         pass sends new blocks.",
                    );
                ui.end_row();
            }
            None => {
                ui.label("QAM");
                ui.horizontal(|ui| {
                    for q in Qam::ALL {
                        ui.selectable_value(&mut s.qam, q, q.to_string());
                    }
                });
                ui.end_row();

                ui.label("Protection");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut s.protection, 0, "normal");
                    ui.selectable_value(&mut s.protection, 1, "low");
                    let mut long = s.interleave == Interleave::Long;
                    ui.checkbox(&mut long, "long interleave");
                    s.interleave = if long {
                        Interleave::Long
                    } else {
                        Interleave::Short
                    };
                    if s.qam == Qam::Qam4 && s.protection == 0 {
                        ui.label(RichText::new("non-compliant").color(AMBER).small())
                            .on_hover_text(
                                "4-QAM normal is DecHAMDRM's own rate 1/2: EasyPal, EasyDRF \
                                 and QSSTV cannot receive it. Pick low to work with them.",
                            );
                    }
                });
                ui.end_row();

                ui.label("Reed–Solomon");
                ui.horizontal(|ui| {
                    for (v, t) in [(0u8, "off"), (1, "1"), (2, "2"), (3, "3"), (4, "4")] {
                        ui.selectable_value(&mut s.rs, v, t);
                    }
                });
                ui.end_row();
            }
        }
    }

    /// The bar: each file in each pass, as wide as its time on the air.
    fn timeline(&mut self, ui: &mut egui::Ui) {
        let (each, total) = match self.times() {
            Ok(t) => t,
            Err(e) => {
                ui.label(RichText::new(e).color(FAINT));
                return;
            }
        };
        let names: Vec<String> = self.files().into_iter().map(|(n, _)| n).collect();
        let passes = self.set.repeat();
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 1.0, PANEL);
        let px = f64::from(rect.width()) / total;
        let mut at = 0.0;
        for pass in 0..passes {
            let start = at;
            for (i, secs) in each.iter().enumerate() {
                let x0 = rect.left() + (at * px) as f32;
                let x1 = rect.left() + ((at + secs) * px) as f32;
                let piece =
                    egui::Rect::from_x_y_ranges(x0..=(x1 - 1.0).max(x0 + 1.0), rect.y_range());
                p.rect_filled(piece, 0.0, COLOURS[i % COLOURS.len()]);
                // The name, if the piece has the room for it.
                let text = short(&names[i]);
                let font = egui::FontId::proportional(11.0);
                let width = p
                    .layout_no_wrap(text.clone(), font.clone(), Color32::BLACK)
                    .size()
                    .x;
                if width + 6.0 < piece.width() {
                    p.text(
                        piece.center(),
                        egui::Align2::CENTER_CENTER,
                        text,
                        font,
                        Color32::from_gray(20),
                    );
                }
                if ui.rect_contains_pointer(piece) {
                    egui::Tooltip::always_open(
                        ui.ctx().clone(),
                        ui.layer_id(),
                        egui::Id::new("piece"),
                        egui::PopupAnchor::Pointer,
                    )
                    .show(|ui| {
                        ui.label(format!(
                            "{}, pass {} of {passes}: {}",
                            names[i],
                            pass + 1,
                            air_time(*secs)
                        ));
                    });
                }
                at += secs;
            }
            if pass > 0 {
                let x = rect.left() + (start * px) as f32;
                p.line_segment(
                    [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                    egui::Stroke::new(2.0, BG),
                );
            }
        }
        let pass_s: f64 = each.iter().sum();
        let bytes: usize = self.files().iter().map(|(_, d)| d.len()).sum();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "each pass {} · {} in all",
                    air_time(pass_s),
                    kb(bytes)
                ))
                .color(DIM)
                .small(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} files · {passes} passes · {} on the air",
                        names.len(),
                        air_time(total)
                    ))
                    .strong()
                    .color(TEXT),
                );
            });
        });
    }

    /// The unattended steps: fit, save, a picture of the window, then close.
    fn unattended(&mut self, ctx: &egui::Context) {
        ctx.request_repaint_after(Duration::from_millis(100));
        if self.auto.fit.take().is_some() && !self.items.is_empty() {
            self.start_fit(ctx);
            return;
        }
        if self.waiting() {
            return;
        }
        if let Some(path) = self.auto.save.take() {
            self.save(&path);
            eprintln!("{}", self.note);
            if !self.fit_note.is_empty() {
                eprintln!("{}", self.fit_note);
            }
            if self.auto.screenshot.is_none() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        let Some(path) = self.auto.screenshot.clone() else {
            return;
        };
        if self.started.elapsed().as_secs_f64() < self.auto.after {
            return;
        }
        let image = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = image {
            let rgba: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
            let (w, h) = (image.size[0] as u32, image.size[1] as u32);
            match image::save_buffer(&path, &rgba, w, h, image::ColorType::Rgba8) {
                Ok(()) => eprintln!("screenshot saved to {}", path.display()),
                Err(e) => eprintln!("cannot save screenshot {}: {e}", path.display()),
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        match self.auto.requested_at {
            None => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                self.auto.requested_at = Some(Instant::now());
            }
            Some(t) if t.elapsed() > Duration::from_secs(3) => {
                eprintln!("screenshot not delivered; quitting");
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => {}
        }
    }

    fn unattended_run(&self) -> bool {
        self.auto.save.is_some() || self.auto.screenshot.is_some() || self.auto.fit.is_some()
    }
}

/// Fits the pictures: encodes them at sample qualities, finds the common
/// quality, and returns the result of each picture at it.
fn run_fit(
    set: &Settings,
    layout: &[Slot],
    pics: &[(String, Arc<RgbaImage>)],
    format: Format,
    max_side: Option<u32>,
    target_s: f64,
    progress: &dyn Fn(String),
) -> Result<(transcode::Fit, Vec<(String, Encoded)>), String> {
    use std::cell::RefCell;
    let scaled: Vec<RgbaImage> = pics
        .iter()
        .map(|(_, img)| transcode::scaled(img, max_side))
        .collect();
    let names: Vec<String> = pics
        .iter()
        .map(|(n, _)| transcode::new_name(n, format))
        .collect();
    let bytes: RefCell<HashMap<(usize, u8), Vec<u8>>> = RefCell::new(HashMap::new());
    let seconds: RefCell<HashMap<Vec<usize>, f64>> = RefCell::new(HashMap::new());
    // The modem's own timeline of the whole carousel, with noise of the
    // picture's size in place of each picture (a picture does not compress).
    let total_s = |sizes: &[usize]| -> f64 {
        if let Some(t) = seconds.borrow().get(sizes) {
            return *t;
        }
        let files: Vec<NamedFile> = layout
            .iter()
            .map(|slot| match slot {
                Slot::File(n, d) => (n.clone(), d.clone()),
                Slot::Pic(k, n) => (n.clone(), modem::noise(sizes[*k])),
            })
            .collect();
        let t = set.times(&files).map_or(f64::INFINITY, |(_, t)| t);
        seconds.borrow_mut().insert(sizes.to_vec(), t);
        t
    };
    let encode = |i: usize, q: u8| -> Result<usize, String> {
        if let Some(b) = bytes.borrow().get(&(i, q)) {
            return Ok(b.len());
        }
        let b = transcode::encode(&scaled[i], format, q)?;
        let n = b.len();
        bytes.borrow_mut().insert((i, q), b);
        Ok(n)
    };
    let fit = transcode::fit(pics.len(), target_s, &total_s, &encode, progress)?;
    // At no quality that fits: the lowest, so the user sees how far off it is.
    let q = fit.quality.unwrap_or(transcode::Q_MIN);
    let mut out = Vec::new();
    for (i, (name, _)) in pics.iter().enumerate() {
        encode(i, q)?;
        let b = bytes.borrow().get(&(i, q)).cloned().expect("encoded above");
        let after = transcode::decode(&names[i], &b)?;
        out.push((
            name.clone(),
            Encoded {
                format,
                quality: q,
                max_side,
                bytes: b,
                after: Arc::new(after),
            },
        ));
    }
    Ok((fit, out))
}

fn side_label(s: Option<u32>) -> String {
    match s {
        Some(n) => format!("{n} px"),
        None => "as is".into(),
    }
}

fn kb(n: usize) -> String {
    format!("{:.1} kB", n as f64 / 1000.0)
}

/// A warning beside a file that will get no reception statistics.
fn no_stats(ui: &mut egui::Ui, name: &str) {
    if !modem::has_stats(name) {
        ui.label(RichText::new("no statistics").color(AMBER).small())
            .on_hover_text(
                "A receiver writes reception statistics only for a file whose name \
                 starts with RNEI, RCAR or SWRG.",
            );
    }
}

/// The end of a name, for a small piece of the timeline: `RNEI31-2.jpg` is `-2.jpg`.
fn short(name: &str) -> String {
    match name.rfind('-') {
        Some(at) if name.len() - at <= 8 => name[at..].to_string(),
        _ => name.rsplit('.').next().unwrap_or(name).to_string(),
    }
}

pub fn air_time(s: f64) -> String {
    let s = s.round() as u64;
    if s < 60 {
        format!("{s} s")
    } else {
        format!("{} min {:02} s", s / 60, s % 60)
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive();
        // Files dropped on the window: a page or a .rnei file opens, others are added.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        for p in dropped {
            let opens = p.extension().is_some_and(|e| {
                ["html", "htm", "rnei"]
                    .iter()
                    .any(|x| e.eq_ignore_ascii_case(x))
            });
            if opens { self.open(&p) } else { self.add(&p) }
        }
        // While a thread works, the spinners turn.
        if self.waiting() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        egui::Frame::new()
            .fill(BG)
            .inner_margin(14.0)
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("RNEI maker").strong().size(18.0).color(TEXT));
                    ui.label(RichText::new(format!("v{VERSION}")).color(DIM));
                    ui.label(
                        RichText::new(
                            "A page, its pictures and the transmit settings in one .rnei file \
                             for DecDSSS or DecHAMDRM.",
                        )
                        .color(FAINT),
                    );
                });
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .max_height(ui.available_height() - 110.0)
                    .show(ui, |ui| {
                        egui::Grid::new("form")
                            .num_columns(2)
                            .spacing([14.0, 8.0])
                            .show(ui, |ui| {
                                self.files_ui(ui);
                                self.settings_ui(ui);
                            });
                    });
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(4.0);
                self.timeline(ui);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let ready = self.bundle().is_ok();
                    let button =
                        egui::Button::new(RichText::new("Save .rnei…").strong().size(15.0))
                            .min_size(egui::vec2(140.0, 32.0));
                    if ui.add_enabled(ready, button).clicked() {
                        let name = self.items.first().map_or("show".into(), |p| {
                            Path::new(&p.name)
                                .with_extension("rnei")
                                .to_string_lossy()
                                .into_owned()
                        });
                        let mut dialog = rfd::FileDialog::new()
                            .add_filter("Radiogram set (.rnei)", &["rnei"])
                            .set_file_name(name);
                        if let Some(dir) = &self.folder {
                            dialog = dialog.set_directory(dir);
                        }
                        if let Some(p) = dialog.save_file() {
                            self.save(&p);
                        }
                    }
                    let colour = if self.bad { BAD } else { DIM };
                    ui.add(egui::Label::new(RichText::new(&self.note).color(colour)).wrap());
                });
            });
        self.schedule(&ctx);
        if self.unattended_run() {
            self.unattended(&ctx);
        }
    }
}
