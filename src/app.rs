use crate::{
    content::Content,
    engine::{Control, DrumProcessor},
    model::*,
    Result,
};
use base64::Engine as _;
use crug::{
    paint::{alpha, glow_line, mix, shade},
    skin::{DisplayLook, Interaction, PadKind, PadLook, SurfaceKind},
    Accent, CompressorCurve, Icon, IconButton, Knob, LevelFader, Meter, Module, NumberBox,
    PillButton, PresetAction, PresetBar, Segmented, Selector, Switch, ToggleChip,
};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, UiBuilder, Vec2,
};
use soniclaw_device::{event_channel, OutputHost, Telemetry};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

const ORANGE: Color32 = Color32::from_rgb(244, 137, 77);
const TEAL: Color32 = Color32::from_rgb(92, 195, 177);
const YELLOW: Color32 = Color32::from_rgb(240, 210, 80);
/// One accent per mixer channel, used by pads, the editor grid and strip name plates.
const CHANNEL_COLORS: [Color32; CHANNELS] = [
    ORANGE,                           // kick
    YELLOW,                           // snare
    TEAL,                             // hi-hat
    Color32::from_rgb(164, 104, 255), // rack tom
    Color32::from_rgb(206, 128, 255), // floor tom
    Color32::from_rgb(104, 140, 255), // crash L
    Color32::from_rgb(120, 180, 255), // crash R
    Color32::from_rgb(90, 220, 150),  // ride
    Color32::from_rgb(236, 120, 226), // china
    Color32::from_rgb(110, 214, 240), // splash
    Color32::from_rgb(255, 112, 92),  // cowbell
];
const SNAPS: [f64; 3] = [1., 0.5, 1. / 3.];
const SIGNATURES: [&str; 9] = [
    "4/4", "3/4", "5/4", "5/8", "6/8", "7/8", "9/8", "11/8", "12/8",
];

/// The Iron Room look: crug's skeuomorphic skin on a graphite palette with
/// Iron Room's copper accent.
fn iron_theme() -> crug::Theme {
    let mut palette = crug::Palette::graphite();
    palette.background = Color32::from_rgb(21, 22, 25);
    palette.accent = ORANGE;
    palette.accents = [ORANGE, TEAL, Accent::VIOLET, YELLOW];
    let typography = crug::Typography {
        heading_size: 15.,
        ..Default::default()
    };
    crug::Theme::skeuomorphic()
        .with_palette(palette)
        .with_typography(typography)
}
fn to_db(gain: f32) -> f32 {
    if gain <= 0.001 {
        -60.
    } else {
        (20. * gain.log10()).max(-60.)
    }
}
fn from_db(db: f32) -> f32 {
    if db <= -59.9 {
        0.
    } else {
        10f32.powf(db / 20.)
    }
}
fn peak_db(peak: f32) -> f32 {
    if peak <= 0. {
        -120.
    } else {
        20. * peak.log10()
    }
}
fn percent(v: f32) -> String {
    format!("{:.0}%", v * 100.)
}
fn decibels(v: f32) -> String {
    format!("{v:+.1} dB")
}
fn pan_text(v: f32) -> String {
    if v.abs() < 0.01 {
        "C".into()
    } else if v < 0. {
        format!("L{:.0}", -v * 100.)
    } else {
        format!("R{:.0}", v * 100.)
    }
}
fn milliseconds(v: f32) -> String {
    if v >= 100. {
        format!("{v:.0} ms")
    } else {
        format!("{v:.1} ms")
    }
}
/// Paints `text` on one line, cut with "…" to fit `width`. Returns true if it was cut.
fn text_elided(
    p: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> bool {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.));
    let galley = p.layout_job(job);
    let cut = galley.elided;
    let rect = align.anchor_size(pos, galley.size());
    p.galley(rect.min, galley, color);
    cut
}
fn panel_frame(fill: Color32, margin: Margin) -> egui::Frame {
    egui::Frame::new().fill(fill).inner_margin(margin)
}
const KIT_NAMES: [&str; 5] = [
    "Studio birch",
    "Dry birch",
    "Bright rock",
    "Loose hats",
    "Dark ride",
];
const MIX_NAMES: [&str; 6] = [
    "Studio natural",
    "Modern punch",
    "Big room",
    "Dry & intimate",
    "Vintage warmth",
    "Crisp funk",
];
type DragState = (f64, usize, Vec<(usize, f64, String)>);
type ImportResult = std::result::Result<(usize, Vec<CustomSample>), String>;
type SoundResult = std::result::Result<(DrumProcessor, Control), String>;
struct Audio {
    host: OutputHost,
    control: Control,
    _midi: Option<soniclaw_midi::native::Connection>,
}
struct ExportJob {
    rx: mpsc::Receiver<std::result::Result<String, String>>,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU32>,
}

pub struct IronRoom {
    content: Arc<Content>,
    project: Project,
    audio: Option<Audio>,
    sound: Option<mpsc::Receiver<SoundResult>>,
    sound_dirty: bool,
    schedule_dirty: bool,
    device: Option<usize>,
    midi: Option<usize>,
    devices: Vec<String>,
    ports: Vec<String>,
    tab: usize,
    query: String,
    family: String,
    groove: Option<usize>,
    selected_lane: usize,
    selected_channel: usize,
    selected_hits: Vec<usize>,
    snap: f64,
    tool: usize,
    drag: Option<DragState>,
    marquee: Option<Pos2>,
    clipboard: Vec<Hit>,
    undo: Vec<Project>,
    redo: Vec<Project>,
    status: String,
    project_path: Option<PathBuf>,
    settings: bool,
    job: Option<ExportJob>,
    import: Option<mpsc::Receiver<ImportResult>>,
    no_audio: bool,
    autosave: PathBuf,
    autosave_at: Instant,
    autosave_dirty: bool,
    peaks: [f32; CHANNELS],
    master_peak: f32,
    kit_name: usize,
    mix_name: usize,
    playing_after_prepare: bool,
    ui_smoke: Option<PathBuf>,
    smoke_frames: u32,
    theme: crug::Theme,
    flash: [f32; LANES],
    /// Kit tab view: 0 = drum kit illustration, 1 = pads.
    kit_view: usize,
    /// Visible height of the tab area, so the kit illustration fits without scrolling.
    content_height: f32,
    /// The kit picture, decoded on first use (or why it couldn't be).
    kit_photo: Option<std::result::Result<egui::TextureHandle, String>>,
}
impl IronRoom {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        content: Arc<Content>,
        project: Project,
        no_audio: bool,
        ui_smoke: Option<PathBuf>,
    ) -> Self {
        let theme = iron_theme();
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        crug::set_theme(&cc.egui_ctx, theme.clone());
        theme.apply_to_egui(&cc.egui_ctx);
        // Native egui controls (text fields, menus, the settings window) pick up the palette.
        let pal = &theme.palette;
        let mut style = (*cc.egui_ctx.style_of(egui::Theme::Dark)).clone();
        style.spacing.item_spacing = Vec2::new(8., 7.);
        style.spacing.button_padding = Vec2::new(10., 5.);
        style.visuals.widgets.inactive.bg_fill = pal.module;
        style.visuals.widgets.inactive.weak_bg_fill = pal.module;
        style.visuals.widgets.hovered.weak_bg_fill = shade(pal.module, 0.12);
        style.visuals.widgets.active.weak_bg_fill = shade(pal.module, 0.2);
        style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1., alpha(pal.text, 0.06));
        style.visuals.window_corner_radius = 14.into();
        style.visuals.menu_corner_radius = 8.into();
        style.visuals.text_edit_bg_color = Some(pal.well);
        cc.egui_ctx.set_style_of(egui::Theme::Dark, style);
        let autosave = data_dir().join("autosave.ironroom-s");
        let mut app = Self {
            content,
            project,
            audio: None,
            sound: None,
            sound_dirty: false,
            schedule_dirty: false,
            device: None,
            midi: None,
            devices: OutputHost::devices().unwrap_or_default(),
            ports: soniclaw_midi::native::input_ports().unwrap_or_default(),
            tab: 0,
            query: String::new(),
            family: "All styles".into(),
            groove: Some(0),
            selected_lane: 0,
            selected_channel: 0,
            selected_hits: vec![],
            snap: 1.,
            tool: 0,
            drag: None,
            marquee: None,
            clipboard: vec![],
            undo: vec![],
            redo: vec![],
            status: "Loading acoustic engine…".into(),
            project_path: None,
            settings: false,
            job: None,
            import: None,
            no_audio,
            autosave,
            autosave_at: Instant::now(),
            autosave_dirty: false,
            peaks: [0.; CHANNELS],
            master_peak: 0.,
            kit_name: 0,
            mix_name: 0,
            playing_after_prepare: false,
            ui_smoke,
            smoke_frames: 0,
            theme,
            flash: [0.; LANES],
            kit_view: 0,
            content_height: 400.,
            kit_photo: None,
        };
        if no_audio {
            app.status = "Offline editing · WAV and MIDI export available".into();
        } else {
            app.prepare_sound();
        }
        app
    }
    fn checkpoint(&mut self) {
        self.undo.push(self.project.clone());
        trim_history(&mut self.undo);
        self.redo.clear();
    }
    fn changed(&mut self) {
        self.schedule_dirty = true;
        self.autosave_dirty = true;
    }
    fn sound_changed(&mut self) {
        self.sound_dirty = true;
        self.changed();
    }
    fn prepare_sound(&mut self) {
        if self.sound.is_some() {
            return;
        }
        self.playing_after_prepare = self
            .audio
            .as_ref()
            .is_some_and(|a| a.control.shared.running.load(Ordering::Relaxed));
        self.sound_dirty = false;
        let content = self.content.clone();
        let project = self.project.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(DrumProcessor::new(content, &project).map_err(|e| e.to_string()));
        });
        self.sound = Some(rx);
        self.status = "Preparing sample voices and mixer…".into();
    }
    fn accept_sound(&mut self) {
        let result = self.sound.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(result) = result {
            self.sound = None;
            match result.and_then(|(processor, control)| {
                // Keep the old audio owner alive until replacement construction succeeds.
                self.audio = None;
                let telemetry = Arc::new(Telemetry::default());
                let (mut sender, receiver) = event_channel(512, telemetry.clone());
                let midi = self
                    .midi
                    .map(|port| {
                        soniclaw_midi::native::connect_input(port, move |message| {
                            sender.send_timed(message);
                        })
                    })
                    .transpose()
                    .map_err(|e| e.to_string())?;
                let mut engine = soniclaw_engine::Engine::default();
                engine.push(processor);
                let host = OutputHost::start(engine, self.device, 512, vec![receiver], telemetry)
                    .map_err(|e| e.to_string())?;
                Ok(Audio {
                    host,
                    control,
                    _midi: midi,
                })
            }) {
                Ok(audio) => {
                    if self.playing_after_prepare {
                        audio.control.play();
                    }
                    self.status = format!(
                        "{} · {} Hz",
                        audio.host.device_name, audio.host.spec.sample_rate
                    );
                    self.audio = Some(audio);
                    self.schedule_dirty = true;
                }
                Err(error) => {
                    self.status =
                        format!("Audio unavailable: {error}. Edit and export remain available.")
                }
            }
        }
    }
    fn tick(&mut self) {
        self.accept_sound();
        if let Some(audio) = &mut self.audio {
            audio.control.collect();
            if self.schedule_dirty {
                match Schedule::build(&self.project, &self.content) {
                    Ok(s) => {
                        if audio.control.publish(s) {
                            self.schedule_dirty = false;
                        }
                    }
                    Err(e) => {
                        self.status = e.to_string();
                        self.schedule_dirty = false;
                    }
                }
            }
            for (i, v) in self.peaks.iter_mut().enumerate() {
                *v = f32::from_bits(audio.control.shared.peaks[i].load(Ordering::Relaxed))
                    .max(*v * 0.88);
            }
            self.master_peak = f32::from_bits(audio.control.shared.peak.load(Ordering::Relaxed))
                .max(self.master_peak * 0.9);
        }
        for f in &mut self.flash {
            *f *= 0.82;
        }
        let mut recorded = Vec::new();
        if let Some(audio) = &mut self.audio {
            while let Ok(hit) = audio.control.recorded.pop() {
                recorded.push(hit);
            }
        }
        if !recorded.is_empty() {
            self.checkpoint();
            for h in recorded {
                let mut step = h.step;
                let mut pattern = self.project.selected;
                if self.project.song_mode && !self.project.song.is_empty() {
                    'song: for clip in &self.project.song {
                        let length = self.project.patterns[clip.pattern].length();
                        for _ in 0..clip.repeats {
                            if step < length {
                                pattern = clip.pattern;
                                break 'song;
                            }
                            step -= length;
                        }
                    }
                }
                if step < self.project.patterns[pattern].length()
                    && self.project.patterns[pattern].events.len() < 8192
                {
                    self.project.patterns[pattern].events.push(Hit {
                        lane: self.content.library.lanes[h.lane].id.clone(),
                        step,
                        velocity: h.velocity,
                        ..Default::default()
                    });
                }
            }
            self.changed();
        }
        if let Some(result) = self.job.as_ref().and_then(|j| j.rx.try_recv().ok()) {
            self.status = result.unwrap_or_else(|e| e);
            self.job = None;
        }
        if let Some(result) = self.import.as_ref().and_then(|j| j.try_recv().ok()) {
            self.import = None;
            match result {
                Ok((lane, samples)) => {
                    self.checkpoint();
                    self.project.custom[lane] = samples;
                    self.sound_changed();
                    if !self.no_audio {
                        self.prepare_sound();
                    }
                    self.status =
                        "Custom recordings imported; save the project to keep a portable copy."
                            .into();
                }
                Err(e) => self.status = e,
            }
        }
        if self.autosave_dirty && self.autosave_at.elapsed() > Duration::from_secs(15) {
            if self.project.custom.iter().all(Vec::is_empty) {
                if let Some(parent) = self.autosave.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if self.project.save(&self.autosave, &self.content).is_ok() {
                    self.autosave_dirty = false;
                }
            }
            self.autosave_at = Instant::now();
        }
    }
    fn audition(&mut self, lane: usize, soft: bool) {
        self.trigger(lane, if soft { 55 } else { 108 });
    }
    fn trigger(&mut self, lane: usize, velocity: u8) {
        self.selected_lane = lane;
        self.selected_channel = self.content.channel_index(lane);
        self.flash[lane] = f32::from(velocity) / 127.;
        if let Some(audio) = &mut self.audio {
            if !audio.control.trigger(lane, velocity) {
                self.status = "Audition queue full".into();
            }
        }
    }
    fn play_stop(&mut self) {
        if let Some(audio) = &self.audio {
            if audio.control.shared.running.load(Ordering::Relaxed) {
                audio.control.stop();
            } else {
                audio.control.play();
            }
        } else if !self.no_audio {
            self.prepare_sound();
            self.playing_after_prepare = true;
        }
    }
    fn undo(&mut self, redo: bool) {
        let next = if redo {
            self.redo.pop()
        } else {
            self.undo.pop()
        };
        if let Some(next) = next {
            if redo {
                self.undo.push(self.project.clone());
                trim_history(&mut self.undo);
            } else {
                self.redo.push(self.project.clone());
                trim_history(&mut self.redo);
            }
            self.project = next;
            self.selected_hits.clear();
            self.sound_changed();
        }
    }
    fn save(&mut self, save_as: bool) {
        let path = if save_as || self.project_path.is_none() {
            rfd::FileDialog::new()
                .add_filter("Iron Room Soniclaw project", &["ironroom-s"])
                .set_file_name("session.ironroom-s")
                .save_file()
        } else {
            self.project_path.clone()
        };
        if let Some(path) = path {
            match self.project.save(&path, &self.content) {
                Ok(()) => {
                    self.status = format!("Saved {}", path.display());
                    self.project_path = Some(path);
                    self.autosave_dirty = false;
                }
                Err(e) => self.status = e.to_string(),
            }
        }
    }
    fn open(&mut self, path: Option<PathBuf>) {
        let path = path.or_else(|| {
            rfd::FileDialog::new()
                .add_filter("Iron Room Soniclaw project", &["ironroom-s"])
                .pick_file()
        });
        if let Some(path) = path {
            match Project::open(&path, &self.content) {
                Ok(p) => {
                    self.checkpoint();
                    self.project = p;
                    self.project_path = Some(path);
                    self.selected_hits.clear();
                    self.sound_changed();
                    if !self.no_audio {
                        self.prepare_sound();
                    }
                }
                Err(e) => self.status = e.to_string(),
            }
        }
    }
    fn export(&mut self, wav: bool) {
        if self.job.is_some() {
            return;
        }
        let path = if wav {
            rfd::FileDialog::new()
                .add_filter("24-bit WAV", &["wav"])
                .set_file_name("iron-room-mix.wav")
                .save_file()
        } else {
            rfd::FileDialog::new()
                .add_filter("Standard MIDI", &["mid"])
                .set_file_name("iron-room-groove.mid")
                .save_file()
        };
        let Some(path) = path else {
            return;
        };
        let content = self.content.clone();
        let project = self.project.clone();
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicU32::new(0));
        let c = cancel.clone();
        let p = progress.clone();
        std::thread::spawn(move || {
            let result = if wav {
                crate::export::wav(content, &project, &path, 44100, &c, &p)
                    .map(|n| format!("Exported {} · {n} stereo frames", path.display()))
            } else {
                crate::export::midi(&content, &project, &path)
                    .map(|n| format!("Exported {} · {n} drum hits", path.display()))
            };
            let _ = tx.send(result.map_err(|e| e.to_string()));
        });
        self.job = Some(ExportJob {
            rx,
            cancel,
            progress,
        });
        self.status = "Exporting on a background worker…".into();
    }
    fn import_samples(&mut self) {
        if self.import.is_some() {
            return;
        }
        let Some(paths) = rfd::FileDialog::new()
            .add_filter("Audio samples", &["wav", "mp3", "flac", "aiff", "aif"])
            .pick_files()
        else {
            return;
        };
        let lane = self.selected_lane;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = (|| -> Result<_> {
                if paths.len() > 64 {
                    return Err("Choose at most 64 recordings".into());
                }
                let mut out = Vec::new();
                let mut total = 0;
                for path in paths {
                    let metadata = std::fs::metadata(&path)?;
                    if metadata.len() > 32 * 1024 * 1024 {
                        return Err("Sample exceeds 32 MiB".into());
                    }
                    total += metadata.len();
                    if total > 64 * 1024 * 1024 {
                        return Err("Import exceeds 64 MiB".into());
                    }
                    let bytes = std::fs::read(&path)?;
                    crate::content::decode(&bytes)?;
                    let name = path.file_name().unwrap().to_string_lossy().to_string();
                    let velocity = name
                        .split('_')
                        .find_map(|s| {
                            s.strip_prefix('v')
                                .and_then(|x| x.split('.').next()?.parse::<u8>().ok())
                        })
                        .unwrap_or(127);
                    if velocity == 0 || velocity > 127 {
                        return Err("Velocity filename must use v1…v127".into());
                    }
                    out.push(CustomSample {
                        velocity,
                        name,
                        data: base64::prelude::BASE64_STANDARD.encode(bytes),
                    });
                }
                Ok((lane, out))
            })();
            let _ = tx.send(result.map_err(|e| e.to_string()));
        });
        self.import = Some(rx);
    }
    fn playing(&self) -> bool {
        self.audio
            .as_ref()
            .is_some_and(|a| a.control.shared.running.load(Ordering::Relaxed))
    }
    fn recording(&self) -> bool {
        self.audio
            .as_ref()
            .is_some_and(|a| a.control.shared.record.load(Ordering::Relaxed))
    }
    fn header(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme.clone();
        ui.horizontal(|ui| {
            ui.set_height(40.);
            ui.add_space(6.);
            let font = theme.typography.heading(1.5);
            let pos = ui.cursor().left_center();
            let r = ui
                .painter()
                .text(pos, Align2::LEFT_CENTER, "IRON ROOM", font.clone(), ORANGE);
            ui.painter().text(
                pos + Vec2::new(0.6, 0.),
                Align2::LEFT_CENTER,
                "IRON ROOM",
                font,
                ORANGE,
            );
            ui.add_space(r.width() + 12.);
            ui.vertical(|ui| {
                ui.add_space(14.);
                crug::caption(ui, "ACOUSTIC DRUM STUDIO");
            });
            ui.add_space(26.);
            let name = self
                .project_path
                .as_ref()
                .and_then(|p| p.file_stem())
                .map_or("Untitled session".to_string(), |s| {
                    s.to_string_lossy().to_string()
                });
            match PresetBar::new(&name).width(300.).arrows(false).show(ui) {
                Some(PresetAction::Save) => self.save(false),
                Some(PresetAction::Load | PresetAction::Browse) => self.open(None),
                _ => {}
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(4.);
                if ui
                    .add(
                        IconButton::new(Icon::Gear)
                            .ghost()
                            .diameter(30.)
                            .tooltip("Audio / MIDI / Recovery"),
                    )
                    .clicked()
                {
                    self.settings = true;
                }
                ui.add_space(4.);
                if ui.add(PillButton::new("EXPORT MIDI")).clicked() {
                    self.export(false);
                }
                if ui.add(PillButton::new("EXPORT WAV")).clicked() {
                    self.export(true);
                }
                ui.add_space(6.);
                if ui.add(PillButton::new("SAVE AS")).clicked() {
                    self.save(true);
                }
                if ui.add(PillButton::new("NEW")).clicked() {
                    self.checkpoint();
                    self.project = Project::factory(&self.content);
                    self.project.patterns[0].events.clear();
                    self.project_path = None;
                    self.sound_changed();
                }
            });
        });
        ui.add_space(10.);
        Module::new("")
            .id_salt("transport")
            .radius(18.)
            .margin(Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.;
                    let playing = self.playing();
                    if ui
                        .add(IconButton::new(Icon::Stop).diameter(34.).tooltip("Stop"))
                        .clicked()
                        && playing
                    {
                        self.play_stop();
                    }
                    let mut play = playing;
                    if ui
                        .add(
                            IconButton::toggle(&mut play, Icon::Play)
                                .diameter(42.)
                                .accent(Accent::GREEN)
                                .tooltip("Play / stop (Space)"),
                        )
                        .changed()
                    {
                        self.play_stop();
                    }
                    let mut recording = self.recording();
                    if ui
                        .add(
                            IconButton::toggle(&mut recording, Icon::Record)
                                .diameter(34.)
                                .accent(Accent::RED)
                                .tooltip("Overdub MIDI input"),
                        )
                        .changed()
                    {
                        if let Some(a) = &self.audio {
                            a.control.shared.record.store(recording, Ordering::Relaxed);
                        }
                    }
                    if ui
                        .add(
                            IconButton::toggle(&mut self.project.looping, Icon::Loop)
                                .diameter(34.)
                                .accent(ORANGE)
                                .tooltip("Loop"),
                        )
                        .changed()
                    {
                        self.changed();
                    }
                    self.position_display(ui, recording);
                    let mut bpm = self.project.bpm as f32;
                    if ui
                        .add(
                            NumberBox::new(&mut bpm, 30.0..=300.0)
                                .label("BPM")
                                .decimals(1)
                                .speed(0.2)
                                .width(110.),
                        )
                        .changed()
                    {
                        self.project.bpm = f64::from(bpm);
                        self.changed();
                    }
                    let mut mode = usize::from(self.project.song_mode);
                    if ui
                        .add(Segmented::new(&mut mode, &["PATTERN", "SONG"]).height(30.))
                        .changed()
                    {
                        self.project.song_mode = mode == 1;
                        self.changed();
                    }
                    ui.add_space(6.);
                    let mut swing = self.project.swing as f32;
                    if ui
                        .add(
                            Knob::new(&mut swing, 0.0..=0.65)
                                .diameter(30.)
                                .arc(true)
                                .label("SWING")
                                .default_value(0.)
                                .formatter(percent),
                        )
                        .changed()
                    {
                        self.project.swing = f64::from(swing);
                        self.changed();
                    }
                    let mut feel = self.project.humanize as f32;
                    if ui
                        .add(
                            Knob::new(&mut feel, 0.0..=30.0)
                                .diameter(30.)
                                .arc(true)
                                .label("FEEL")
                                .default_value(0.)
                                .formatter(milliseconds),
                        )
                        .changed()
                    {
                        self.project.humanize = f64::from(feel);
                        self.changed();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(!self.redo.is_empty(), PillButton::new("REDO"))
                            .clicked()
                        {
                            self.undo(true);
                        }
                        if ui
                            .add_enabled(!self.undo.is_empty(), PillButton::new("UNDO"))
                            .clicked()
                        {
                            self.undo(false);
                        }
                        if self.sound_dirty {
                            ui.add_space(6.);
                            if ui
                                .add(PillButton::new("APPLY SOUND EDITS").accent(ORANGE))
                                .on_hover_text("Rebuild EQ, compression, tuning and decay")
                                .clicked()
                            {
                                self.apply_sound();
                            }
                            ui.add(crug::Led::new(1.).color(ORANGE));
                        }
                    });
                });
            });
        ui.add_space(4.);
    }
    fn apply_sound(&mut self) {
        if self.no_audio {
            self.sound_dirty = false;
        } else {
            self.prepare_sound();
        }
    }
    /// Backlit `bar.step` readout of the playhead.
    fn position_display(&self, ui: &mut egui::Ui, recording: bool) {
        let theme = &self.theme;
        let (r, _) = ui.allocate_exact_size(Vec2::new(150., 42.), Sense::hover());
        let tint = if recording {
            Accent::RED
        } else {
            theme.palette.accent
        };
        theme.skin.display(
            ui.painter(),
            &DisplayLook {
                rect: r,
                radius: 8.,
                tint,
                lit: true,
                state: Interaction::idle(),
            },
            &theme.palette,
        );
        let pattern = self.project.pattern();
        let per_bar = (pattern.length() / f64::from(pattern.bars.max(1))).max(1.);
        let mut position = self.audio.as_ref().map_or(0., |a| {
            f64::from_bits(a.control.shared.position.load(Ordering::Relaxed))
        });
        if !self.project.song_mode {
            position %= pattern.length().max(1.);
        }
        let bar = (position / per_bar).floor() as u32 + 1;
        let step = (position % per_bar).floor() as u32 + 1;
        ui.painter().text(
            r.center() + Vec2::new(0., -3.),
            Align2::CENTER_CENTER,
            format!("{bar:03}.{step:02}"),
            FontId::monospace(18.),
            mix(tint, Color32::WHITE, 0.35),
        );
    }
    fn browser(&mut self, ui: &mut egui::Ui) {
        let pal = self.theme.palette.clone();
        let avail = ui.available_size();
        Module::new("GROOVES")
            .id_salt("grooves")
            .radius(18.)
            .margin(Margin {
                left: 14,
                right: 14,
                top: 10,
                bottom: 12,
            })
            .min_size(avail)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.;
                crug::caption(ui, "2,375 ORIGINAL PATTERNS");
                ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text("Search grooves…")
                        .margin(Vec2::new(10., 6.))
                        .desired_width(f32::INFINITY),
                );
                let mut families: Vec<&str> = self
                    .content
                    .library
                    .grooves
                    .iter()
                    .map(|g| g.family.as_str())
                    .collect();
                families.sort();
                families.dedup();
                families.insert(0, "All styles");
                let mut index = families.iter().position(|f| *f == self.family).unwrap_or(0);
                if ui
                    .add(
                        Selector::new(&mut index, &families)
                            .caption("STYLE")
                            .size(Vec2::new(ui.available_width(), 58.)),
                    )
                    .changed()
                {
                    self.family = families[index].to_string();
                }
                let query = self.query.to_lowercase();
                let filtered: Vec<usize> = self
                    .content
                    .library
                    .grooves
                    .iter()
                    .enumerate()
                    .filter(|(_, g)| {
                        (self.family == "All styles" || g.family == self.family)
                            && (query.is_empty()
                                || format!("{} {} {} {}", g.name, g.family, g.feel, g.signature)
                                    .to_lowercase()
                                    .contains(&query))
                    })
                    .map(|(i, _)| i)
                    .collect();
                crug::caption(ui, &format!("{} RESULTS", filtered.len()));
                let height = (ui.available_height() - 66.).max(80.);
                let (well, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
                crug::paint_surface(ui, well, 10., SurfaceKind::Well);
                let mut list = ui.new_child(
                    UiBuilder::new()
                        .max_rect(well.shrink2(Vec2::new(5., 6.)))
                        .layout(Layout::top_down(Align::Min)),
                );
                list.spacing_mut().item_spacing.y = 2.;
                egui::ScrollArea::vertical()
                    .id_salt("groove-list")
                    .auto_shrink(false)
                    .show_rows(&mut list, 38., filtered.len(), |ui, rows| {
                        for row in rows {
                            let i = filtered[row];
                            let g = &self.content.library.grooves[i];
                            let (r, response) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 38.),
                                Sense::click(),
                            );
                            let selected = self.groove == Some(i);
                            let p = ui.painter();
                            if selected {
                                p.rect_filled(r, 6., alpha(pal.accent, 0.16));
                                p.rect_filled(
                                    Rect::from_min_size(
                                        r.min + Vec2::new(0., 7.),
                                        Vec2::new(3., r.height() - 14.),
                                    ),
                                    1.5,
                                    pal.accent,
                                );
                            } else if response.hovered() {
                                p.rect_filled(r, 6., alpha(pal.text, 0.05));
                            }
                            let width = r.width() - 20.;
                            let cut = text_elided(
                                p,
                                r.left_top() + Vec2::new(12., 7.),
                                Align2::LEFT_TOP,
                                &g.name,
                                FontId::proportional(12.5),
                                if selected {
                                    mix(pal.text, Color32::WHITE, 0.4)
                                } else {
                                    pal.text
                                },
                                width,
                            );
                            text_elided(
                                p,
                                r.left_bottom() + Vec2::new(12., -6.),
                                Align2::LEFT_BOTTOM,
                                &format!("{} · {} · {} bars", g.family, g.signature, g.bars),
                                FontId::proportional(10.5),
                                if selected {
                                    alpha(pal.accent, 0.9)
                                } else {
                                    pal.text_dim
                                },
                                width,
                            );
                            let response = if cut {
                                response.on_hover_text(&g.name)
                            } else {
                                response
                            };
                            if response.clicked() {
                                self.groove = Some(i);
                            }
                            if response.double_clicked() {
                                self.load_groove(i);
                            }
                        }
                    });
                ui.add_space(2.);
                if ui
                    .add_enabled(
                        self.groove.is_some(),
                        PillButton::new("LOAD INTO PATTERN")
                            .size(Vec2::new(ui.available_width(), 32.)),
                    )
                    .clicked()
                {
                    if let Some(i) = self.groove {
                        self.load_groove(i);
                    }
                }
                crug::caption(ui, "DOUBLE-CLICK TO LOAD · METERS KEPT");
            });
    }
    fn load_groove(&mut self, index: usize) {
        self.checkpoint();
        self.project.patterns[self.project.selected] =
            Pattern::from_groove(&self.content.library.grooves[index]);
        self.selected_hits.clear();
        self.changed();
        self.tab = 1;
    }
    fn kit(&mut self, ui: &mut egui::Ui) {
        let pal = self.theme.palette.clone();
        let view = std::cell::Cell::new(self.kit_view);
        let kit = std::cell::Cell::new(self.kit_name);
        Module::new("THE LIVE ROOM")
            .id_salt("kit")
            .radius(20.)
            .header(|ui| {
                let mut v = view.get();
                if ui
                    .add(
                        Segmented::new(&mut v, &["DRUM KIT", "PADS"])
                            .height(28.)
                            .segment_width(86.),
                    )
                    .changed()
                {
                    view.set(v);
                }
                ui.add_space(6.);
                let mut k = kit.get();
                if ui
                    .add(
                        Selector::new(&mut k, &KIT_NAMES)
                            .caption("KIT")
                            .size(Vec2::new(190., 40.)),
                    )
                    .changed()
                {
                    kit.set(k);
                }
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if view.get() == 0 {
                    self.kit_image(ui);
                } else {
                    ui.label(
                        RichText::new(
                            "Strike a pad — higher on the pad plays louder — or press the letter \
                             shown on it. Hold Shift for a softer hit.",
                        )
                        .color(pal.text_dim),
                    );
                    ui.add_space(8.);
                    self.pads(ui);
                }
            });
        self.kit_view = view.get();
        if kit.get() != self.kit_name {
            self.checkpoint();
            self.kit_name = kit.get();
            self.project.kit(self.kit_name);
            self.sound_changed();
            if !self.no_audio {
                self.prepare_sound();
            }
        }
        ui.add_space(10.);
        self.articulation(ui);
    }
    /// The playable kit picture.
    fn kit_image(&mut self, ui: &mut egui::Ui) {
        if self.kit_photo.is_none() {
            self.kit_photo = Some(crate::kit_view::load(ui.ctx(), &self.content.root));
        }
        let texture = match self.kit_photo.clone() {
            Some(Ok(texture)) => texture,
            Some(Err(error)) => {
                ui.label(
                    RichText::new(format!(
                        "Couldn't load the kit picture ({error}). Showing the pads instead."
                    ))
                    .color(Accent::RED),
                );
                ui.add_space(8.);
                self.pads(ui);
                return;
            }
            None => return,
        };
        let mut lit = [0.; LANES];
        for (i, l) in lit.iter_mut().enumerate() {
            let ch = self.content.channel_index(i);
            *l = self.flash[i].max((self.peaks[ch] * 0.7).min(0.6));
        }
        let width = ui.available_width();
        // The title row and module margins take ~72 pt of the visible area.
        let height = (self.content_height - 72.).clamp(240., width * crate::kit_view::ASPECT);
        let lanes = &self.content.library.lanes;
        let midi = self.project.midi;
        let hit = crate::kit_view::show(
            ui,
            &texture,
            Vec2::new(width, height),
            &lit,
            "Click to play  ·  rim, bell, cymbal edge and hi-hat pedal have their own sounds  ·  \
             Shift for softer",
            |i| {
                format!(
                    "{}   ·   key {}   ·   MIDI {}",
                    lanes[i].name,
                    lanes[i].key.to_uppercase(),
                    midi[i]
                )
            },
            |i| CHANNEL_COLORS[self.content.channel_index(i)],
        );
        if let Some((lane, velocity)) = hit {
            self.trigger(lane, velocity);
        }
    }
    fn pads(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme.clone();
        let pal = &theme.palette;
        let cols = 6;
        let rows = LANES.div_ceil(cols);
        let gap = 10.;
        let w = ((ui.available_width() - gap * (cols - 1) as f32) / cols as f32).max(110.);
        let h = 86.;
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(
                cols as f32 * w + gap * (cols - 1) as f32,
                rows as f32 * h + gap * (rows - 1) as f32,
            ),
            Sense::hover(),
        );
        let shift = ui.input(|i| i.modifiers.shift);
        let press = crate::kit_view::press_position(ui);
        let mut hit = None;
        for i in 0..LANES {
            let (c, r) = (i % cols, i / cols);
            let pr = Rect::from_min_size(
                rect.min + Vec2::new(c as f32 * (w + gap), r as f32 * (h + gap)),
                Vec2::new(w, h),
            );
            let response = ui.interact(pr, ui.scope_id().with(("pad", i)), Sense::click());
            let down = response.is_pointer_button_down_on();
            if let Some(pos) = press.filter(|p| pr.contains(*p) && response.contains_pointer()) {
                let v = (1. - (pos.y - pr.top()) / pr.height()).clamp(0.05, 1.);
                hit = Some((i, if shift { 55 } else { (36. + 91. * v) as u8 }));
            }
            if !ui.is_rect_visible(pr) {
                continue;
            }
            let lane = &self.content.library.lanes[i];
            let ch = self.content.channel_index(i);
            let accent = CHANNEL_COLORS[ch];
            let lit = self.flash[i]
                .max((self.peaks[ch] * 0.7).min(0.6))
                .max(if down { 1. } else { 0. });
            let p = ui.painter();
            theme.skin.pad(
                p,
                &PadLook {
                    rect: pr,
                    radius: 10.,
                    on: lit > 0.03,
                    level: lit,
                    accent,
                    kind: PadKind::Pad,
                    state: Interaction::from_response(&response),
                },
                pal,
            );
            if self.selected_lane == i {
                p.rect_stroke(
                    pr.expand(2.5),
                    12.,
                    Stroke::new(1.5, alpha(accent, 0.85)),
                    StrokeKind::Outside,
                );
            }
            let bright = lit > 0.03;
            p.text(
                pr.left_top() + Vec2::new(12., 11.),
                Align2::LEFT_TOP,
                &lane.name,
                FontId::proportional(12.5),
                if bright {
                    mix(pal.text, Color32::WHITE, 0.6)
                } else {
                    pal.text
                },
            );
            let chip =
                Rect::from_min_size(pr.left_bottom() + Vec2::new(10., -28.), Vec2::new(22., 18.));
            p.rect_filled(chip, 4., Color32::from_black_alpha(70));
            p.rect_stroke(
                chip,
                4.,
                Stroke::new(1., alpha(accent, 0.5)),
                StrokeKind::Inside,
            );
            p.text(
                chip.center(),
                Align2::CENTER_CENTER,
                lane.key.to_uppercase(),
                FontId::monospace(11.),
                mix(accent, Color32::WHITE, 0.3),
            );
            p.text(
                pr.right_bottom() + Vec2::new(-12., -10.),
                Align2::RIGHT_BOTTOM,
                format!("MIDI {}", self.project.midi[i]),
                FontId::proportional(10.),
                pal.text_dim,
            );
        }
        if let Some((lane, velocity)) = hit {
            self.trigger(lane, velocity);
        }
    }
    fn articulation(&mut self, ui: &mut egui::Ui) {
        let i = self.selected_lane;
        let lane = self.content.library.lanes[i].clone();
        let color = CHANNEL_COLORS[self.content.channel_index(i)];
        let pal = self.theme.palette.clone();
        Module::new(format!("ARTICULATION · {}", lane.name.to_uppercase()))
            .id_salt("articulation")
            .radius(20.)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let options: Vec<&str> =
                        lane.variants.iter().map(|v| v.label.as_str()).collect();
                    let mut variant = self.project.variants[i];
                    if ui
                        .add(
                            Selector::new(&mut variant, &options)
                                .caption("LAYERS")
                                .tint(color)
                                .size(Vec2::new(240., 58.)),
                        )
                        .changed()
                    {
                        self.project.variants[i] = variant;
                        self.changed();
                    }
                    ui.add_space(8.);
                    if ui.add(PillButton::new("IMPORT RECORDINGS…")).clicked() {
                        self.import_samples();
                    }
                    if !self.project.custom[i].is_empty() {
                        ui.add(crug::Led::new(1.).color(TEAL));
                        ui.label(format!(
                            "{} custom recordings",
                            self.project.custom[i].len()
                        ));
                        if ui.add(PillButton::new("RESTORE FACTORY")).clicked() {
                            self.checkpoint();
                            self.project.custom[i].clear();
                            self.sound_changed();
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "KEY {}  ·  MIDI NOTE {}",
                                lane.key.to_uppercase(),
                                self.project.midi[i]
                            ))
                            .color(pal.text_dim),
                        );
                    });
                });
            });
    }
    fn editor(&mut self, ui: &mut egui::Ui) {
        Module::new("")
            .id_salt("editor-tools")
            .radius(18.)
            .margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let names: Vec<String> = self
                        .project
                        .patterns
                        .iter()
                        .map(|p| p.name.clone())
                        .collect();
                    let options: Vec<&str> = names.iter().map(String::as_str).collect();
                    let mut selected = self.project.selected;
                    if ui
                        .add(
                            Selector::new(&mut selected, &options)
                                .caption("PATTERN")
                                .size(Vec2::new(210., 58.)),
                        )
                        .changed()
                    {
                        self.project.selected = selected;
                        self.selected_hits.clear();
                        self.changed();
                    }
                    let signature = self.project.pattern().signature.clone();
                    let mut meter = SIGNATURES.iter().position(|s| *s == signature).unwrap_or(0);
                    if ui
                        .add(
                            Selector::new(&mut meter, &SIGNATURES)
                                .caption("METER")
                                .size(Vec2::new(110., 58.)),
                        )
                        .changed()
                    {
                        self.checkpoint();
                        self.project.pattern_mut().signature = SIGNATURES[meter].into();
                        let length = self.project.pattern().length();
                        self.project
                            .pattern_mut()
                            .events
                            .retain(|h| h.step < length);
                        self.selected_hits.clear();
                        self.changed();
                    }
                    ui.add_space(4.);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 6.;
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.project.pattern_mut().name)
                                    .margin(Vec2::new(8., 6.))
                                    .desired_width(160.),
                            );
                            let old = self.project.pattern().bars;
                            let mut bars = old as f32;
                            if ui
                                .add(
                                    NumberBox::new(&mut bars, 1.0..=16.0)
                                        .label("BARS")
                                        .decimals(0)
                                        .speed(0.05)
                                        .width(96.),
                                )
                                .changed()
                            {
                                let bars = (bars.round() as u32).clamp(1, 16);
                                if bars != old {
                                    self.project.pattern_mut().bars = bars;
                                    let length = self.project.pattern().length();
                                    self.project
                                        .pattern_mut()
                                        .events
                                        .retain(|h| h.step < length);
                                    self.selected_hits.clear();
                                    self.changed();
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui.add(PillButton::new("+ PATTERN")).clicked()
                                && self.project.patterns.len() < 128
                            {
                                self.checkpoint();
                                self.project.patterns.push(Pattern {
                                    name: format!("Pattern {}", self.project.patterns.len() + 1),
                                    bars: 2,
                                    signature: "4/4".into(),
                                    events: vec![],
                                });
                                self.project.selected = self.project.patterns.len() - 1;
                                self.selected_hits.clear();
                                self.changed();
                            }
                            if ui.add(PillButton::new("DUPLICATE")).clicked()
                                && self.project.patterns.len() < 128
                            {
                                self.checkpoint();
                                let mut p = self.project.pattern().clone();
                                p.name.push_str(" copy");
                                self.project.patterns.push(p);
                                self.project.selected = self.project.patterns.len() - 1;
                                self.changed();
                            }
                            if ui.add(PillButton::new("+ SONG CLIP")).clicked()
                                && self.project.song.len() < 128
                            {
                                self.checkpoint();
                                self.project.song.push(Clip {
                                    pattern: self.project.selected,
                                    repeats: 1,
                                });
                                self.changed();
                            }
                        });
                    });
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 6.;
                            ui.add(
                                Segmented::new(&mut self.tool, &["DRAW", "SELECT", "ERASE"])
                                    .height(28.)
                                    .segment_width(72.),
                            );
                            let mut snap = SNAPS
                                .iter()
                                .position(|s| (*s - self.snap).abs() < 1e-9)
                                .unwrap_or(0);
                            if ui
                                .add(
                                    Segmented::new(&mut snap, &["1/16", "1/32", "1/16T"])
                                        .accent(TEAL)
                                        .height(28.)
                                        .segment_width(72.),
                                )
                                .changed()
                            {
                                self.snap = SNAPS[snap];
                            }
                        });
                    });
                });
            });
        ui.add_space(8.);
        self.grid(ui);
        ui.add_space(8.);
        Module::new("")
            .id_salt("editor-edit")
            .radius(18.)
            .margin(Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    crug::caption(
                        ui,
                        &format!(
                            "{} HITS · {} SELECTED",
                            self.project.pattern().events.len(),
                            self.selected_hits.len()
                        ),
                    );
                    ui.add_space(8.);
                    let length = self.project.pattern().length();
                    if ui.add(PillButton::new("QUANTIZE")).clicked() {
                        self.checkpoint();
                        let snap = self.snap;
                        let selected = self.selected_hits.clone();
                        for (i, h) in self.project.pattern_mut().events.iter_mut().enumerate() {
                            if selected.is_empty() || selected.contains(&i) {
                                h.step = (h.step / snap).round() * snap;
                                h.step = h.step.min(length - 0.00001);
                            }
                        }
                        self.changed();
                    }
                    if ui.add(PillButton::new("GHOST")).clicked() {
                        self.set_velocity(42);
                    }
                    if ui.add(PillButton::new("FLAM")).clicked() {
                        self.add_repeats(2, 0.025 * self.project.bpm / 15.);
                    }
                    if ui.add(PillButton::new("ROLL")).clicked() {
                        self.add_repeats(4, 0.5);
                    }
                    if ui
                        .add(PillButton::new("DELETE").accent(Accent::RED))
                        .clicked()
                    {
                        self.delete_selection();
                    }
                    if let Some(&i) = self.selected_hits.first() {
                        if i < self.project.pattern().events.len() {
                            ui.add_space(10.);
                            let mut velocity = f32::from(self.project.pattern().events[i].velocity);
                            if ui
                                .add(
                                    Knob::new(&mut velocity, 1.0..=127.0)
                                        .diameter(30.)
                                        .arc(true)
                                        .label("VELOCITY")
                                        .step(1.)
                                        .formatter(|v| format!("{v:.0}")),
                                )
                                .changed()
                            {
                                self.set_velocity(velocity.round().clamp(1., 127.) as u8);
                            }
                            let mut probability = self.project.pattern().events[i].prob;
                            if ui
                                .add(
                                    Knob::new(&mut probability, 0.0..=1.0)
                                        .diameter(30.)
                                        .arc(true)
                                        .accent(TEAL)
                                        .label("CHANCE")
                                        .default_value(1.)
                                        .formatter(percent),
                                )
                                .changed()
                            {
                                for j in self.selected_hits.clone() {
                                    self.project.pattern_mut().events[j].prob = probability;
                                }
                                self.changed();
                            }
                        }
                    }
                });
            });
    }
    /// The drum grid: lanes × steps, drawn on a recessed crug screen.
    fn grid(&mut self, ui: &mut egui::Ui) {
        let pal = self.theme.palette.clone();
        let length = self.project.pattern().length();
        let per_bar = (length / f64::from(self.project.pattern().bars.max(1))).max(1.) as usize;
        let col = 26.;
        let row = 23.;
        let left = 140.;
        let top = 26.;
        let position = self.audio.as_ref().map_or(0., |a| {
            f64::from_bits(a.control.shared.position.load(Ordering::Relaxed)) % length
        });
        let playing = self.playing();
        egui::ScrollArea::both()
            .id_salt("drum-grid")
            .max_height(LANES as f32 * row + top + 22.)
            .show(ui, |ui| {
                let (size, response) = ui.allocate_exact_size(
                    Vec2::new(
                        (left + length as f32 * col + 10.).max(ui.available_width()),
                        top + LANES as f32 * row + 10.,
                    ),
                    Sense::click_and_drag(),
                );
                crug::paint_surface(ui, size, 12., SurfaceKind::Screen);
                let painter = ui.painter_at(size);
                let grid_right = size.left() + left + length as f32 * col;
                painter.rect_filled(
                    Rect::from_min_max(
                        size.min + Vec2::new(4., top),
                        Pos2::new(size.left() + left - 2., size.bottom() - 6.),
                    ),
                    6.,
                    Color32::from_black_alpha(40),
                );
                for i in 0..LANES {
                    let y = size.top() + top + i as f32 * row;
                    if i % 2 == 0 {
                        painter.rect_filled(
                            Rect::from_min_max(
                                Pos2::new(size.left() + left, y),
                                Pos2::new(grid_right, y + row),
                            ),
                            0.,
                            alpha(pal.text, 0.025),
                        );
                    }
                    let color = CHANNEL_COLORS[self.content.channel_index(i)];
                    let selected = i == self.selected_lane;
                    painter.circle_filled(
                        Pos2::new(size.left() + 16., y + row / 2.),
                        3.,
                        if selected { color } else { alpha(color, 0.55) },
                    );
                    painter.text(
                        Pos2::new(size.left() + 26., y + row / 2.),
                        Align2::LEFT_CENTER,
                        &self.content.library.lanes[i].name,
                        FontId::proportional(11.),
                        if selected {
                            mix(color, Color32::WHITE, 0.25)
                        } else {
                            pal.text_dim
                        },
                    );
                }
                for s in 0..=length as usize {
                    let x = size.left() + left + s as f32 * col;
                    let bar = s % per_bar == 0;
                    let beat = s % 4 == 0;
                    painter.line_segment(
                        [
                            Pos2::new(x, size.top() + top),
                            Pos2::new(x, size.bottom() - 6.),
                        ],
                        Stroke::new(
                            if bar { 1.2 } else { 1. },
                            if bar {
                                alpha(pal.accent, 0.35)
                            } else if beat {
                                alpha(pal.text, 0.12)
                            } else {
                                alpha(pal.text, 0.045)
                            },
                        ),
                    );
                    if beat && s < length as usize {
                        painter.text(
                            Pos2::new(x + 4., size.top() + 14.),
                            Align2::LEFT_CENTER,
                            if bar {
                                format!("{}", s / per_bar + 1)
                            } else {
                                format!("{}.{}", s / per_bar + 1, (s % per_bar) / 4 + 1)
                            },
                            FontId::monospace(if bar { 11. } else { 9.5 }),
                            if bar {
                                alpha(pal.accent, 0.9)
                            } else {
                                pal.text_dim
                            },
                        );
                    }
                }
                let mut under = None;
                let pointer = response.interact_pointer_pos();
                for (i, h) in self.project.pattern().events.iter().enumerate() {
                    let lane = self.content.lane_index(&h.lane).unwrap();
                    let x = size.left() + left + h.step as f32 * col;
                    let y = size.top() + top + lane as f32 * row;
                    let r = Rect::from_min_size(
                        Pos2::new(x + 1.5, y + 3.5),
                        Vec2::new((col * self.snap as f32 - 3.).max(7.), row - 7.),
                    );
                    let color = CHANNEL_COLORS[self.content.channel_index(lane)];
                    let v = f32::from(h.velocity) / 127.;
                    let selected = self.selected_hits.contains(&i);
                    let fill = if selected {
                        mix(TEAL, Color32::WHITE, 0.25)
                    } else {
                        mix(shade(color, -0.6), color, 0.35 + 0.65 * v)
                    };
                    let fill = alpha(fill, 0.45 + 0.55 * h.prob.clamp(0., 1.));
                    painter.rect_filled(r.expand(1.5), 4., alpha(fill, 0.18 * v));
                    painter.rect_filled(r, 3., fill);
                    painter.line_segment(
                        [
                            r.left_top() + Vec2::new(2., 1.),
                            r.right_top() + Vec2::new(-2., 1.),
                        ],
                        Stroke::new(1., alpha(Color32::WHITE, 0.25)),
                    );
                    if selected {
                        painter.rect_stroke(
                            r,
                            3.,
                            Stroke::new(1., Color32::WHITE),
                            StrokeKind::Outside,
                        );
                    }
                    if pointer.is_some_and(|p| r.contains(p)) {
                        under = Some(i);
                    }
                }
                if playing {
                    let x = size.left() + left + position as f32 * col;
                    glow_line(
                        &painter,
                        Pos2::new(x, size.top() + 4.),
                        Pos2::new(x, size.bottom() - 6.),
                        1.5,
                        TEAL,
                        6.,
                    );
                }
                let snap = self.snap;
                let locate = |p: Pos2| -> Option<(usize, f64)> {
                    let x = p.x - size.left() - left;
                    let y = p.y - size.top() - top;
                    if x < 0. || y < 0. || y >= row * LANES as f32 {
                        return None;
                    }
                    Some((
                        (y / row) as usize,
                        (f64::from(x / col) / snap).round() * snap,
                    ))
                };
                if response.drag_started() {
                    if let Some(pos) = pointer {
                        if let Some((lane, step)) = locate(pos) {
                            if let Some(hit) = under {
                                if !self.selected_hits.contains(&hit) {
                                    self.selected_hits = vec![hit];
                                }
                                self.checkpoint();
                                let originals = self
                                    .selected_hits
                                    .iter()
                                    .map(|i| {
                                        (
                                            *i,
                                            self.project.pattern().events[*i].step,
                                            self.project.pattern().events[*i].lane.clone(),
                                        )
                                    })
                                    .collect();
                                self.drag = Some((step, lane, originals));
                            } else if self.tool == 1 {
                                self.marquee = Some(pos);
                            }
                        }
                    }
                }
                if response.dragged() {
                    if let Some(pos) = pointer {
                        if let Some((lane, step)) = locate(pos) {
                            if let Some((start, origin, originals)) = &self.drag {
                                let delta = step - *start;
                                let shift = lane as isize - *origin as isize;
                                let min = originals
                                    .iter()
                                    .map(|(_, s, _)| *s)
                                    .fold(f64::INFINITY, f64::min);
                                let max = originals.iter().map(|(_, s, _)| *s).fold(0., f64::max);
                                let delta = delta.clamp(-min, (length - 0.00001 - max).max(-min));
                                for (index, old, id) in originals {
                                    let old_lane = self.content.lane_index(id).unwrap();
                                    let target = (old_lane as isize + shift)
                                        .clamp(0, LANES as isize - 1)
                                        as usize;
                                    let name = self.content.library.lanes[target].id.clone();
                                    let hit = &mut self.project.pattern_mut().events[*index];
                                    hit.step = *old + delta;
                                    hit.lane = name;
                                }
                                self.changed();
                            }
                        }
                        if let Some(start) = self.marquee {
                            let r = Rect::from_two_pos(start, pos);
                            painter.rect_filled(r, 2., alpha(TEAL, 0.08));
                            painter.rect_stroke(r, 2., Stroke::new(1., TEAL), StrokeKind::Inside);
                            self.selected_hits = self
                                .project
                                .pattern()
                                .events
                                .iter()
                                .enumerate()
                                .filter_map(|(i, h)| {
                                    let lane = self.content.lane_index(&h.lane).unwrap();
                                    let p = Pos2::new(
                                        size.left() + left + h.step as f32 * col,
                                        size.top() + top + (lane as f32 + 0.5) * row,
                                    );
                                    r.contains(p).then_some(i)
                                })
                                .collect();
                        }
                    }
                }
                if response.drag_stopped() {
                    self.drag = None;
                    self.marquee = None;
                }
                if response.clicked() {
                    if let Some(pos) = pointer {
                        if pos.x < size.left() + left {
                            let lane = ((pos.y - size.top() - top) / row).floor() as isize;
                            if (0..LANES as isize).contains(&lane) {
                                self.audition(lane as usize, false);
                            }
                        } else if let Some((lane, step)) = locate(pos) {
                            self.selected_lane = lane;
                            if let Some(index) = under {
                                if self.tool == 2 {
                                    self.checkpoint();
                                    self.project.pattern_mut().events.remove(index);
                                    self.selected_hits.clear();
                                    self.changed();
                                } else if ui.input(|i| i.modifiers.shift) {
                                    if self.selected_hits.contains(&index) {
                                        self.selected_hits.retain(|n| *n != index);
                                    } else {
                                        self.selected_hits.push(index);
                                    }
                                } else {
                                    self.selected_hits = vec![index];
                                }
                            } else if self.tool == 0
                                && step < length
                                && self.project.pattern().events.len() < 8192
                            {
                                self.checkpoint();
                                let id = self.content.library.lanes[lane].id.clone();
                                let index = self.project.pattern().events.len();
                                self.project.pattern_mut().events.push(Hit {
                                    lane: id,
                                    step,
                                    velocity: 100,
                                    ..Default::default()
                                });
                                self.selected_hits = vec![index];
                                self.audition(lane, false);
                                self.changed();
                            } else {
                                self.selected_hits.clear();
                            }
                        }
                    }
                }
                if response.secondary_clicked() {
                    if let Some(i) = under {
                        self.checkpoint();
                        self.project.pattern_mut().events.remove(i);
                        self.selected_hits.clear();
                        self.changed();
                    }
                }
            });
    }
    fn set_velocity(&mut self, v: u8) {
        for i in self.selected_hits.clone() {
            if let Some(h) = self.project.pattern_mut().events.get_mut(i) {
                h.velocity = v;
            }
        }
        self.changed();
    }
    fn delete_selection(&mut self) {
        if self.selected_hits.is_empty() {
            return;
        }
        self.checkpoint();
        let selected = self.selected_hits.clone();
        let mut i = 0;
        self.project.pattern_mut().events.retain(|_| {
            let keep = !selected.contains(&i);
            i += 1;
            keep
        });
        self.selected_hits.clear();
        self.changed();
    }
    fn add_repeats(&mut self, count: usize, spacing: f64) {
        self.checkpoint();
        let selected: Vec<_> = self
            .selected_hits
            .iter()
            .filter_map(|i| self.project.pattern().events.get(*i).cloned())
            .collect();
        let length = self.project.pattern().length();
        for h in selected {
            for n in 1..count {
                let mut hit = h.clone();
                hit.step += n as f64 * spacing;
                if hit.step < length && self.project.pattern().events.len() < 8192 {
                    self.project.pattern_mut().events.push(hit);
                }
            }
        }
        self.changed();
    }
    fn song(&mut self, ui: &mut egui::Ui) {
        let pal = self.theme.palette.clone();
        Module::new("SONG ARRANGEMENT")
            .id_salt("song")
            .radius(20.)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(
                        "Add clips from the drum editor. Every clip refers to its source pattern.",
                    )
                    .color(pal.text_dim),
                );
                ui.add_space(6.);
                let mut action = None;
                for i in 0..self.project.song.len() {
                    let clip = self.project.song[i].clone();
                    let name = self.project.patterns[clip.pattern].name.clone();
                    let (row, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 48.), Sense::hover());
                    crug::paint_surface(ui, row, 12., SurfaceKind::Well);
                    let mut ui = ui.new_child(
                        UiBuilder::new()
                            .max_rect(row.shrink2(Vec2::new(14., 6.)))
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    ui.spacing_mut().item_spacing.x = 10.;
                    let (n, _) = ui.allocate_exact_size(Vec2::new(30., 24.), Sense::hover());
                    ui.painter().text(
                        n.left_center(),
                        Align2::LEFT_CENTER,
                        format!("{:02}", i + 1),
                        FontId::monospace(16.),
                        pal.accent,
                    );
                    let (t, label) = ui.allocate_exact_size(Vec2::new(260., 24.), Sense::hover());
                    if text_elided(
                        ui.painter(),
                        t.left_center(),
                        Align2::LEFT_CENTER,
                        &name,
                        FontId::proportional(13.),
                        pal.text,
                        t.width(),
                    ) {
                        label.on_hover_text(&name);
                    }
                    let mut repeats = clip.repeats as f32;
                    if ui
                        .add(
                            NumberBox::new(&mut repeats, 1.0..=32.0)
                                .label("REPEAT")
                                .unit("×")
                                .decimals(0)
                                .speed(0.05)
                                .width(120.),
                        )
                        .changed()
                    {
                        let repeats = (repeats.round() as u32).clamp(1, 32);
                        if repeats != clip.repeats {
                            self.checkpoint();
                            self.project.song[i].repeats = repeats;
                            self.changed();
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.;
                        if ui
                            .add(
                                IconButton::new(Icon::Close)
                                    .ghost()
                                    .diameter(26.)
                                    .accent(Accent::RED)
                                    .tooltip("Remove clip"),
                            )
                            .clicked()
                        {
                            action = Some((i, 2));
                        }
                        if ui
                            .add_enabled(
                                i + 1 < self.project.song.len(),
                                IconButton::new(Icon::ChevronDown)
                                    .ghost()
                                    .diameter(26.)
                                    .tooltip("Move later"),
                            )
                            .clicked()
                        {
                            action = Some((i, 1));
                        }
                        if ui
                            .add_enabled(
                                i > 0,
                                IconButton::new(Icon::ChevronUp)
                                    .ghost()
                                    .diameter(26.)
                                    .tooltip("Move earlier"),
                            )
                            .clicked()
                        {
                            action = Some((i, 0));
                        }
                        if ui.add(PillButton::new("EDIT")).clicked() {
                            self.project.selected = clip.pattern;
                            self.tab = 1;
                            self.selected_hits.clear();
                            self.changed();
                        }
                    });
                }
                if let Some((i, a)) = action {
                    self.checkpoint();
                    match a {
                        0 => self.project.song.swap(i, i - 1),
                        1 => self.project.song.swap(i, i + 1),
                        _ => {
                            self.project.song.remove(i);
                        }
                    }
                    self.changed();
                }
                if self.project.song.is_empty() {
                    ui.add_space(30.);
                    ui.vertical_centered(|ui| {
                        crug::caption(ui, "YOUR SONG STARTS WITH A PATTERN");
                        ui.label(
                            RichText::new("Open Drum editor and choose + SONG CLIP.")
                                .color(pal.text_dim),
                        );
                    });
                    ui.add_space(30.);
                }
            });
    }
    fn mixer(&mut self, ui: &mut egui::Ui) {
        // Everything in a strip except the fader is ~145 pt tall; keep a margin for the
        // horizontal scrollbar so the panel never grows to fit its own content.
        let fader = (ui.available_height() - 156.).clamp(80., 340.);
        // Fill the panel so its height stays where the user dragged it instead of
        // shrinking to (and feeding back into) the fader height.
        egui::ScrollArea::horizontal()
            .id_salt("mixerscroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    let mut height: f32 = 0.;
                    for i in 0..CHANNELS {
                        height = height.max(self.strip(ui, i, fader));
                    }
                    ui.add_space(4.);
                    self.master_strip(ui, fader, height);
                });
            });
    }
    /// Name plate under a strip; click to select the channel for Channel FX.
    fn name_plate(ui: &mut egui::Ui, name: &str, color: Color32, selected: bool) -> egui::Response {
        let theme = crug::theme(ui.ctx());
        let (r, response) = ui.allocate_exact_size(Vec2::new(98., 24.), Sense::click());
        let p = ui.painter();
        let k = if selected {
            0.5
        } else if response.hovered() {
            0.32
        } else {
            0.2
        };
        p.rect_filled(r, 5., alpha(color, k));
        p.rect_filled(
            Rect::from_min_size(r.min, Vec2::new(r.width(), 3.)),
            1.5,
            color,
        );
        p.text(
            r.center() + Vec2::new(0., 1.),
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(theme.typography.label_size * 1.1),
            if selected {
                Color32::WHITE
            } else {
                theme.palette.text
            },
        );
        response
    }
    /// Draws one channel strip and returns its outer height.
    fn strip(&mut self, ui: &mut egui::Ui, i: usize, fader: f32) -> f32 {
        let color = CHANNEL_COLORS[i];
        let selected = self.selected_channel == i;
        let name = self.content.library.channels[i].name.clone();
        let level = peak_db(self.peaks[i]);
        let (mut changed, mut sound, mut select) = (false, false, false);
        let height = Module::new("")
            .id_salt(("strip", i))
            .radius(14.)
            .margin(Margin::symmetric(3, 8))
            .show(ui, |ui| {
                ui.set_width(104.);
                ui.spacing_mut().item_spacing = Vec2::new(2., 5.);
                ui.vertical_centered(|ui| {
                    let s = &mut self.project.channels[i];
                    ui.horizontal(|ui| {
                        ui.add_space(4.);
                        sound |= ui
                            .add(
                                Knob::new(&mut s.room, 0.0..=1.0)
                                    .diameter(26.)
                                    .label("ROOM")
                                    .accent(Accent::VIOLET)
                                    .formatter(percent),
                            )
                            .changed();
                        changed |= ui
                            .add(
                                Knob::new(&mut s.pan, -1.0..=1.0)
                                    .diameter(26.)
                                    .bipolar()
                                    .arc(true)
                                    .label("PAN")
                                    .accent(color)
                                    .default_value(0.)
                                    .formatter(pan_text),
                            )
                            .changed();
                    });
                    ui.horizontal(|ui| {
                        ui.add_space(9.);
                        ui.spacing_mut().item_spacing.x = 4.;
                        let chip = Vec2::new(26., 22.);
                        changed |= ui
                            .add(ToggleChip::new(&mut s.mute, "M").accent(ORANGE).size(chip))
                            .changed();
                        changed |= ui
                            .add(ToggleChip::new(&mut s.solo, "S").accent(YELLOW).size(chip))
                            .changed();
                        sound |= ui
                            .add(
                                IconButton::toggle(&mut s.polarity, Icon::Phase)
                                    .diameter(24.)
                                    .accent(TEAL)
                                    .tooltip("Invert polarity"),
                            )
                            .changed();
                    });
                    let mut db = to_db(s.volume);
                    let shown = if s.mute { -120. } else { level };
                    if ui
                        .add(
                            LevelFader::new(&mut db, -60.0..=3.5)
                                .levels(shown, shown)
                                .height(fader)
                                .marks(&[0., -12., -24., -48.])
                                .colors([(0.0, Accent::GREEN), (0.85, YELLOW), (1.0, Accent::RED)])
                                .default_value(0.),
                        )
                        .changed()
                    {
                        s.volume = from_db(db).min(1.5);
                        changed = true;
                    }
                    select = Self::name_plate(ui, &name, color, selected).clicked();
                });
            })
            .response
            .rect
            .height();
        if select {
            self.selected_channel = i;
        }
        if sound {
            self.sound_changed();
        } else if changed {
            self.changed();
        }
        height
    }
    /// The master strip, laid out to the same outer `height` as the channel strips.
    fn master_strip(&mut self, ui: &mut egui::Ui, fader: f32, height: f32) {
        let level = peak_db(self.master_peak);
        let mut preset = self.mix_name;
        let (mut changed, mut pick) = (false, false);
        Module::new("")
            .id_salt("master-strip")
            .radius(14.)
            .margin(Margin::symmetric(3, 8))
            .min_size(Vec2::new(0., height))
            .show(ui, |ui| {
                let top = ui.min_rect().top();
                ui.set_width(104.);
                ui.spacing_mut().item_spacing = Vec2::new(2., 5.);
                ui.vertical_centered(|ui| {
                    pick = ui
                        .add(
                            Selector::new(&mut preset, &MIX_NAMES)
                                .caption("MIX")
                                .size(Vec2::new(100., 40.)),
                        )
                        .on_hover_text(MIX_NAMES[preset])
                        .changed();
                    ui.horizontal(|ui| {
                        ui.add_space(4.);
                        changed |= ui
                            .add(
                                Knob::new(&mut self.project.room, 0.0..=1.0)
                                    .diameter(24.)
                                    .label("ROOM")
                                    .accent(Accent::VIOLET)
                                    .formatter(percent),
                            )
                            .on_hover_text("Shared room return")
                            .changed();
                        changed |= ui
                            .add(
                                Knob::new(&mut self.project.parallel, 0.0..=1.0)
                                    .diameter(24.)
                                    .label("PARALLEL")
                                    .accent(TEAL)
                                    .formatter(percent),
                            )
                            .on_hover_text("Parallel compression blend")
                            .changed();
                    });
                    let mut db = to_db(self.project.master);
                    // Give the fader whatever is left so the name plate lines up with
                    // the channel strips: inner height minus what's used, the plate
                    // and two gaps.
                    let used = ui.min_rect().bottom() - top;
                    let fader = if height > 0. {
                        (height - 16. - used - 24. - 10.).max(60.)
                    } else {
                        (fader - 13.).max(80.)
                    };
                    if ui
                        .add(
                            LevelFader::new(&mut db, -60.0..=3.5)
                                .levels(level, level)
                                .height(fader)
                                .marks(&[0., -12., -24., -48.])
                                .colors([(0.0, Accent::GREEN), (0.85, YELLOW), (1.0, Accent::RED)])
                                .default_value(0.),
                        )
                        .changed()
                    {
                        self.project.master = from_db(db).min(1.5);
                        changed = true;
                    }
                    Self::name_plate(ui, "MASTER", ORANGE, false);
                });
            });
        if pick {
            self.checkpoint();
            self.mix_name = preset;
            self.project.mix_preset(preset);
            self.sound_changed();
        } else if changed {
            self.changed();
        }
    }
    fn channel_fx(&mut self, ui: &mut egui::Ui) {
        let i = self.selected_channel;
        let color = CHANNEL_COLORS[i];
        let pal = self.theme.palette.clone();
        let level = peak_db(self.peaks[i]);
        let before = self.project.channels[i];
        let before_decay = self.project.room_decay;
        let name = self.content.library.channels[i].name.to_uppercase();
        let dirty = self.sound_dirty;
        let mut apply = false;
        const D: f32 = 42.;
        Module::new(format!("{name} · CHANNEL PROCESSING"))
            .id_salt("channel-fx")
            .radius(20.)
            .header(|ui| {
                crug::caption(ui, "CLICK A NAME IN THE MIXER TO SWITCH CHANNEL");
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(
                        "Level, pan, mute and solo update live. EQ, dynamics, tuning, decay and \
                         room settings take effect when you apply sound edits.",
                    )
                    .color(pal.text_dim),
                );
                ui.add_space(6.);
                let s = &mut self.project.channels[i];
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.;
                    Module::new("EQ")
                        .id_salt("fx-eq")
                        .radius(16.)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.add(
                                    Knob::new(&mut s.hpf, 20.0..=2000.0)
                                        .diameter(D)
                                        .logarithmic()
                                        .arc(true)
                                        .label("HIGH-PASS")
                                        .accent(color)
                                        .default_value(25.)
                                        .range_labels("20", "2k")
                                        .formatter(crug::format_hz),
                                );
                                for (value, label) in [
                                    (&mut s.low, "LOW"),
                                    (&mut s.mid, "MID 1.5K"),
                                    (&mut s.high, "HIGH"),
                                ] {
                                    ui.add(
                                        Knob::new(value, -18.0..=18.0)
                                            .diameter(D)
                                            .bipolar()
                                            .arc(true)
                                            .label(label)
                                            .accent(color)
                                            .default_value(0.)
                                            .range_labels("-18", "+18")
                                            .formatter(decibels),
                                    );
                                }
                            });
                        });
                    Module::new("DYNAMICS")
                        .id_salt("fx-dyn")
                        .radius(16.)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.add(
                                    CompressorCurve::new(&mut s.threshold, &mut s.ratio)
                                        .size(Vec2::splat(104.))
                                        .floor(-60.)
                                        .input_level(level)
                                        .accent(ORANGE),
                                );
                                ui.add(
                                    Knob::new(&mut s.threshold, -60.0..=0.0)
                                        .diameter(D)
                                        .arc(true)
                                        .label("THRESHOLD")
                                        .default_value(-18.)
                                        .formatter(|v| format!("{v:.1} dB")),
                                );
                                ui.add(
                                    Knob::new(&mut s.ratio, 1.0..=20.0)
                                        .diameter(D)
                                        .arc(true)
                                        .logarithmic()
                                        .label("RATIO")
                                        .default_value(1.)
                                        .formatter(|v| format!("{v:.1}:1")),
                                );
                                ui.add(
                                    Knob::new(&mut s.attack, 0.1..=100.0)
                                        .diameter(D)
                                        .arc(true)
                                        .logarithmic()
                                        .label("ATTACK")
                                        .default_value(10.)
                                        .formatter(milliseconds),
                                );
                                ui.add(
                                    Knob::new(&mut s.release, 10.0..=1000.0)
                                        .diameter(D)
                                        .arc(true)
                                        .logarithmic()
                                        .label("RELEASE")
                                        .default_value(100.)
                                        .formatter(milliseconds),
                                );
                                ui.add(
                                    Knob::new(&mut s.makeup, 0.0..=18.0)
                                        .diameter(D)
                                        .arc(true)
                                        .label("MAKEUP")
                                        .default_value(0.)
                                        .formatter(|v| format!("+{v:.1} dB")),
                                );
                            });
                        });
                });
                ui.add_space(10.);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.;
                    Module::new("TONE")
                        .id_salt("fx-tone")
                        .radius(16.)
                        .header(|ui| {
                            ui.add(
                                IconButton::toggle(&mut s.polarity, Icon::Phase)
                                    .diameter(26.)
                                    .accent(TEAL)
                                    .tooltip("Invert polarity"),
                            );
                        })
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.add(
                                    Knob::new(&mut s.tune, -12.0..=12.0)
                                        .diameter(D)
                                        .bipolar()
                                        .arc(true)
                                        .label("TUNING")
                                        .accent(Accent::VIOLET)
                                        .default_value(0.)
                                        .range_labels("-12", "+12")
                                        .formatter(|v| format!("{v:+.1} st")),
                                );
                                ui.add(
                                    Knob::new(&mut s.decay, 0.05..=1.0)
                                        .diameter(D)
                                        .arc(true)
                                        .label("DECAY")
                                        .accent(Accent::VIOLET)
                                        .default_value(1.)
                                        .formatter(percent),
                                );
                                ui.add(
                                    Knob::new(&mut s.room, 0.0..=1.0)
                                        .diameter(D)
                                        .arc(true)
                                        .label("ROOM SEND")
                                        .accent(Accent::VIOLET)
                                        .formatter(percent),
                                );
                            });
                        });
                    Module::new("ROOM")
                        .id_salt("fx-room")
                        .radius(16.)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.add(
                                    Knob::new(&mut self.project.room_decay, 0.1..=10.0)
                                        .diameter(D)
                                        .arc(true)
                                        .logarithmic()
                                        .label("DECAY")
                                        .accent(Accent::VIOLET)
                                        .formatter(|v| format!("{v:.1} s")),
                                );
                                ui.add_space(6.);
                                ui.vertical(|ui| {
                                    ui.add_space(12.);
                                    apply = ui
                                        .add(PillButton::new("APPLY SOUND EDITS").accent(ORANGE))
                                        .clicked();
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            crug::Led::new(if dirty { 1. } else { 0. })
                                                .color(ORANGE),
                                        );
                                        crug::caption(
                                            ui,
                                            if dirty { "EDITS PENDING" } else { "UP TO DATE" },
                                        );
                                    });
                                });
                            });
                        });
                });
                s.threshold = s.threshold.clamp(-60., 0.);
                s.ratio = s.ratio.clamp(1., 20.);
            });
        if before != self.project.channels[i] || before_decay != self.project.room_decay {
            self.sound_changed();
        }
        if apply && !self.no_audio {
            self.prepare_sound();
        }
    }
    fn settings(&mut self, ctx: &egui::Context) {
        let mut open = self.settings;
        egui::Window::new("Audio / MIDI / Recovery")
            .open(&mut open)
            .default_width(520.)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 8.;
                crug::caption(ui, "AUDIO OUTPUT");
                let label = self
                    .device
                    .and_then(|i| self.devices.get(i))
                    .map_or("System default", String::as_str)
                    .to_string();
                egui::ComboBox::from_id_salt("device")
                    .selected_text(label)
                    .width(320.)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.device, None, "System default");
                        for (i, name) in self.devices.iter().enumerate() {
                            ui.selectable_value(&mut self.device, Some(i), name);
                        }
                    });
                crug::caption(ui, "MIDI INPUT");
                let label = self
                    .midi
                    .and_then(|i| self.ports.get(i))
                    .map_or("None", String::as_str)
                    .to_string();
                egui::ComboBox::from_id_salt("midiport")
                    .selected_text(label)
                    .width(320.)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.midi, None, "None");
                        for (i, name) in self.ports.iter().enumerate() {
                            ui.selectable_value(&mut self.midi, Some(i), name);
                        }
                    });
                ui.horizontal(|ui| {
                    if ui.add(PillButton::new("REFRESH DEVICES")).clicked() {
                        self.devices = OutputHost::devices().unwrap_or_default();
                        self.ports = soniclaw_midi::native::input_ports().unwrap_or_default();
                    }
                    if ui
                        .add(PillButton::new("CONNECT / RESTART AUDIO").accent(Accent::GREEN))
                        .clicked()
                    {
                        self.no_audio = false;
                        self.prepare_sound();
                    }
                });
                ui.small("The device's default sample rate is negotiated by Soniclaw. Internal blocks are bounded to 512 frames.");
                ui.separator();
                ui.horizontal(|ui| {
                    let mut channel = f32::from(self.project.midi_channel);
                    if ui
                        .add(
                            NumberBox::new(&mut channel, 0.0..=16.0)
                                .label("MIDI CH")
                                .decimals(0)
                                .speed(0.05)
                                .width(120.),
                        )
                        .changed()
                    {
                        self.project.midi_channel = channel.round().clamp(0., 16.) as u8;
                        self.changed();
                    }
                    ui.small("0 accepts all channels");
                });
                ui.horizontal(|ui| {
                    if ui
                        .add(Switch::new(&mut self.project.pedal_closed_high))
                        .changed()
                    {
                        self.changed();
                    }
                    ui.label("CC4: high values close the hi-hat");
                });
                crug::caption(ui, "NOTE MAP");
                egui::ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                    egui::Grid::new("midi-map")
                        .num_columns(2)
                        .spacing([16., 6.])
                        .show(ui, |ui| {
                            for i in 0..LANES {
                                ui.label(&self.content.library.lanes[i].name);
                                let mut note = f32::from(self.project.midi[i]);
                                if ui
                                    .add(
                                        NumberBox::new(&mut note, 0.0..=127.0)
                                            .label("NOTE")
                                            .decimals(0)
                                            .speed(0.1)
                                            .width(110.),
                                    )
                                    .changed()
                                {
                                    self.project.midi[i] = note.round().clamp(0., 127.) as u8;
                                    self.changed();
                                }
                                ui.end_row();
                            }
                        });
                });
                ui.separator();
                if ui
                    .add_enabled(
                        self.autosave.is_file(),
                        PillButton::new("RESTORE LATEST AUTOSAVE"),
                    )
                    .clicked()
                {
                    self.open(Some(self.autosave.clone()));
                }
                ui.small("Factory-only edits autosave every 15 seconds. Save projects containing custom recordings explicitly.");
                ui.small("Hardware latency, macOS and Windows audio require testing on the target machine.");
            });
        self.settings = open;
    }
    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let command = ctx.input(|i| i.modifiers.command);
        if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
            self.play_stop();
        }
        if command {
            if ctx.input(|i| i.key_pressed(egui::Key::S)) {
                self.save(ctx.input(|i| i.modifiers.shift));
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Z)) {
                self.undo(ctx.input(|i| i.modifiers.shift));
            }
            if self.tab == 1 {
                if ctx.input(|i| i.key_pressed(egui::Key::A)) {
                    self.selected_hits = (0..self.project.pattern().events.len()).collect();
                }
                if ctx.input(|i| i.key_pressed(egui::Key::C)) {
                    self.clipboard = self
                        .selected_hits
                        .iter()
                        .filter_map(|i| self.project.pattern().events.get(*i).cloned())
                        .collect();
                }
                if ctx.input(|i| i.key_pressed(egui::Key::V)) && !self.clipboard.is_empty() {
                    self.checkpoint();
                    let offset = self
                        .clipboard
                        .iter()
                        .map(|h| h.step)
                        .fold(f64::INFINITY, f64::min);
                    let length = self.project.pattern().length();
                    self.selected_hits.clear();
                    for mut h in self.clipboard.clone() {
                        h.step = (h.step - offset + 4.).min(length - 0.00001);
                        if self.project.pattern().events.len() < 8192 {
                            self.selected_hits.push(self.project.pattern().events.len());
                            self.project.pattern_mut().events.push(h);
                        }
                    }
                    self.changed();
                }
            }
            return;
        }
        if self.tab == 1
            && ctx
                .input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
        {
            self.delete_selection();
        }
        if ctx.input(|i| i.key_pressed(egui::Key::X)) {
            if let Some(a) = &self.audio {
                a.control.shared.panic.store(true, Ordering::Release);
            }
        }
        let keys = [
            egui::Key::B,
            egui::Key::F,
            egui::Key::D,
            egui::Key::G,
            egui::Key::H,
            egui::Key::J,
            egui::Key::K,
            egui::Key::L,
            egui::Key::R,
            egui::Key::T,
            egui::Key::Q,
            egui::Key::W,
            egui::Key::E,
            egui::Key::Y,
            egui::Key::U,
            egui::Key::I,
            egui::Key::O,
        ];
        for (i, key) in keys.iter().enumerate() {
            if ctx.input(|input| input.key_pressed(*key)) {
                self.audition(i, ctx.input(|i| i.modifiers.shift));
            }
        }
    }
}
impl eframe::App for IronRoom {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        crug::set_theme(&ctx, self.theme.clone());
        ctx.request_repaint_after(Duration::from_millis(33));
        self.tick();
        self.shortcuts(&ctx);
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for f in dropped {
            let path = f.path();
            if path.extension().is_some_and(|e| e == "ironroom-s") {
                self.open(Some(path.to_path_buf()));
            }
        }
        let pal = self.theme.palette.clone();
        let bg = pal.background;
        egui::Panel::top("transport")
            .frame(panel_frame(
                bg,
                Margin {
                    left: 16,
                    right: 16,
                    top: 12,
                    bottom: 4,
                },
            ))
            .show_separator_line(false)
            .show(root, |ui| self.header(ui));
        egui::Panel::bottom("footer")
            .frame(panel_frame(bg, Margin::symmetric(18, 6)))
            .show_separator_line(false)
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&self.status).small().color(pal.text_dim));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        crug::caption(ui, "SONICLAW 0.144 · NATIVE RUST");
                        ui.add_space(6.);
                        ui.add(
                            Meter::db(peak_db(self.master_peak), -60.)
                                .horizontal()
                                .size(Vec2::new(120., 8.)),
                        );
                    });
                });
                if let Some(job) = &self.job {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::ProgressBar::new(
                                job.progress.load(Ordering::Relaxed) as f32 / 1000.,
                            )
                            .desired_width(260.)
                            .fill(ORANGE),
                        );
                        if ui.add(PillButton::new("CANCEL EXPORT")).clicked() {
                            job.cancel.store(true, Ordering::Release);
                        }
                    });
                }
            });
        egui::Panel::bottom("mixer")
            .frame(panel_frame(
                bg,
                Margin {
                    left: 16,
                    right: 16,
                    top: 6,
                    bottom: 4,
                },
            ))
            .show_separator_line(false)
            .resizable(true)
            .default_size(296.)
            .min_size(240.)
            .show(root, |ui| self.mixer(ui));
        egui::Panel::left("browser")
            .frame(panel_frame(
                bg,
                Margin {
                    left: 16,
                    right: 8,
                    top: 6,
                    bottom: 6,
                },
            ))
            .show_separator_line(false)
            .resizable(true)
            .default_size(260.)
            .min_size(220.)
            .show(root, |ui| self.browser(ui));
        egui::CentralPanel::default()
            .frame(panel_frame(
                bg,
                Margin {
                    left: 8,
                    right: 16,
                    top: 6,
                    bottom: 6,
                },
            ))
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    let mut tab = self.tab;
                    if ui
                        .add(
                            Segmented::new(&mut tab, &["KIT", "DRUM EDITOR", "SONG", "CHANNEL FX"])
                                .height(32.),
                        )
                        .changed()
                    {
                        self.tab = tab;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        crug::caption(
                            ui,
                            &format!("{} SAMPLES · 17 ARTICULATIONS", self.content.sample_count),
                        );
                    });
                });
                ui.add_space(8.);
                self.content_height = ui.available_height();
                egui::ScrollArea::vertical()
                    .id_salt("maincontent")
                    .show(ui, |ui| match self.tab {
                        0 => self.kit(ui),
                        1 => self.editor(ui),
                        2 => self.song(ui),
                        _ => self.channel_fx(ui),
                    });
            });
        if self.settings {
            self.settings(&ctx);
        }
        self.smoke_frames += 1;
        if self.ui_smoke.is_some() && self.smoke_frames == 12 {
            self.tab = 1;
        }
        if self.ui_smoke.is_some() && self.smoke_frames == 35 {
            if let Some(audio) = &self.audio {
                audio.control.play();
            }
        }
        if let Some(path) = &self.ui_smoke {
            if self.smoke_frames == 120 {
                let receipt = serde_json::json!({"frames":self.smoke_frames,"tab":"drum editor","grooves":self.content.library.grooves.len(),"samples":self.content.sample_count,"pattern_hits":self.project.pattern().events.len(),"project_valid":self.project.validate(&self.content).is_ok(),"backend":"eframe native glow","audio_connected":self.audio.is_some(),"audio_peak":self.audio.as_ref().map(|a|a.host.telemetry.take_peak()),"stream_errors":self.audio.as_ref().map(|a|a.host.telemetry.stream_errors.load(Ordering::Relaxed)),"process_errors":self.audio.as_ref().map(|a|a.host.telemetry.process_errors.load(Ordering::Relaxed))});
                let _ = std::fs::write(path, receipt.to_string());
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}
fn trim_history(history: &mut Vec<Project>) {
    let bytes = |p: &Project| {
        p.custom
            .iter()
            .flatten()
            .map(|s| s.data.len())
            .sum::<usize>()
    };
    let mut encoded = history.iter().map(bytes).sum::<usize>();
    while history.len() > 48 || (encoded > 128 * 1024 * 1024 && history.len() > 1) {
        encoded = encoded.saturating_sub(bytes(&history.remove(0)));
    }
}

pub fn data_dir() -> PathBuf {
    if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("IronRoomSoniclaw")
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Library/Application Support/IronRoomSoniclaw")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(std::env::temp_dir)
                    .join(".local/share")
            })
            .join("iron-room-soniclaw")
    }
}
