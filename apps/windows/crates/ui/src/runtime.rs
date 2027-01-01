//! The UI thread serializes all adapters. Only this module dispatches engine effects.
use super::*;
use platform::{TrayAction, input, voice};
use rcharness_core::{
    engine::{Effect, Engine, TapEdge},
    gestures::Input,
};
mod panel;
mod tap_sync;
mod voice_key;
use panel::{Panel, Response};
use std::collections::BTreeSet;
use voice_key::{Source, VoiceKey};

// The engine counts mapped presses, including Alt+Tab. Native mode and
// interactive panels bypass it, but still share the live physical key state.
fn track_button(
    held: &mut BTreeSet<&'static str>,
    key: &'static str,
    input: Input,
    day: u32,
    settings: Option<&mut Settings>,
    captured: bool,
) -> bool {
    if input != Input::Down {
        held.remove(key);
        return false;
    }
    if !held.insert(key) {
        return false;
    }
    let Some(s) = settings else { return false };
    if !s.remote().supports(key) {
        return false;
    }
    if captured || !s.mapping_enabled {
        s.stats.press(day, key);
    }
    true
}

pub(super) struct Runtime {
    pub(super) engine: Engine,
    pub(super) connected: bool,
    pub(super) voice_ready: bool,
    audio_session: u64,
    pub(super) held: BTreeSet<&'static str>,
    pub(super) battery: Option<u8>,
    pub(super) pcm_received: bool,
    pub(super) voice_status: String,
    pub(super) input_status: String,
    pub(super) tray: Option<platform::Tray>,
    pub(super) dirty: Option<Instant>,
    foreground: Foreground,
    foreground_monitor: platform::ForegroundMonitor,
    pub(super) rematch_front: bool,
    pub(super) running: Vec<String>,
    check_running: Instant,
    pub(super) last_key: Option<(&'static str, Instant)>,
    monitor: Option<input::Monitor>,
    voice: Option<voice::Voice>,
    sender: platform::desktop::Sender,
    popup: platform::Popup,
    panel: Option<Panel>,
    start: Instant,
    check_app: Instant,
    voice_key: VoiceKey,
    tap_sync: tap_sync::TapSync,
    last_day: u32,
}

impl Runtime {
    pub(super) fn new(s: &Settings, guide: Option<&Setup>) -> Self {
        let now = Instant::now();
        let mut runtime = Self {
            engine: Engine::default(),
            connected: false,
            voice_ready: false,
            audio_session: 0,
            held: Default::default(),
            battery: None,
            pcm_received: false,
            voice_status: String::new(),
            input_status: String::new(),
            tray: platform::Tray::start().ok(),
            dirty: None,
            foreground: Foreground::default(),
            foreground_monitor: platform::ForegroundMonitor::new(),
            rematch_front: false,
            running: Vec::new(),
            check_running: now,
            last_key: None,
            monitor: None,
            voice: None,
            sender: Default::default(),
            popup: Default::default(),
            panel: None,
            start: now,
            check_app: now,
            voice_key: VoiceKey::default(),
            tap_sync: Default::default(),
            last_day: platform::local_day(),
        };
        runtime.reconnect(s, guide);
        runtime
    }
    pub(super) fn front(&self) -> Option<&str> {
        self.foreground.exe()
    }

    fn elapsed(&self, at: Instant) -> u64 {
        at.saturating_duration_since(self.start).as_millis() as u64
    }
    fn now(&self) -> u64 {
        self.elapsed(Instant::now())
    }
    pub(super) fn listening(&self) -> bool {
        self.monitor.is_some()
    }

    pub(super) fn reconnect(&mut self, s: &Settings, guide: Option<&Setup>) {
        self.monitor.take();
        self.voice.take();
        self.tap_sync = Default::default();
        self.connected = false;
        self.held.clear();
        self.voice_ready = false;
        self.battery = None;
        self.pcm_received = false;
        self.last_key = None;
        self.voice_status = "未启用".into();
        if guide.is_some_and(|g| g.step == GuideStep::Welcome) {
            self.input_status = "等待设置".into();
            return;
        }
        self.input_status = "等待按键连接".into();
        match input::listen(&s.selected_remote) {
            Ok(monitor) => self.monitor = Some(monitor),
            Err(e) => self.input_status = e,
        }
        self.connect_voice(s, guide);
    }
    fn connect_voice(&mut self, s: &Settings, guide: Option<&Setup>) {
        self.voice.take();
        self.voice_ready = false;
        self.pcm_received = false;
        if !s.mapping_enabled {
            self.tap_sync = Default::default();
            self.voice_status = "映射已关闭".into();
            return;
        }
        if !s.remote().is_g10() {
            self.battery = None;
        }
        let r = s.current();
        // G10 gets AC Search and accessory power from HID, independently
        // of microphone permissions and the optional ATVV connection.
        if s.remote().is_g10() && !r.remote_mic && !guide.is_some_and(|g| g.awaiting_receiver) {
            self.tap_sync = Default::default();
            self.voice_status = "遥控器麦克风已关闭".into();
            return;
        }
        self.tap_sync = if r.sync_wechat() {
            tap_sync::TapSync::new(&r.audio_device)
        } else {
            Default::default()
        };
        if s.remote().has_voice() {
            self.voice = voice::connect(
                &s.selected_remote,
                r.remote_mic.then(|| r.audio_device.clone()),
                r.gain_db,
                s.voice_tap_enabled(),
                self.monitor.as_ref(),
            );
            self.voice_status = if self.voice.is_some() {
                "正在连接蓝牙语音…"
            } else {
                "语音连接不可用"
            }
            .into();
        }
    }
    fn dictation_started(&self) {
        if let Some(voice) = &self.voice {
            voice.dictation_started(self.audio_session);
        }
    }
    fn close(&mut self) {
        self.popup.hide();
        self.panel = None;
    }
    fn input_panel(&mut self) -> Option<&mut Panel> {
        self.panel.as_mut().filter(|p| p.captures_input())
    }
    fn toggle_overview(&mut self, s: &Settings) {
        if self.panel.is_some() {
            self.close();
        } else {
            self.panel = Some(Panel::overview(self.engine.mouse_mode(), &self.held));
            self.refresh_panel(s);
        }
    }
    fn refresh_overview(&mut self, s: &Settings) {
        if let Some(Panel::Overview { mouse, held }) = &mut self.panel
            && (*mouse != self.engine.mouse_mode() || *held != self.held)
        {
            *mouse = self.engine.mouse_mode();
            held.clone_from(&self.held);
            self.refresh_panel(s);
        }
    }
    pub(super) fn refresh_shortcuts(&mut self, s: &Settings) {
        if matches!(self.panel, Some(Panel::Overview { .. })) {
            self.refresh_panel(s);
        }
    }
    pub(super) fn refresh_panel(&mut self, s: &Settings) {
        if let Some(p) = &self.panel {
            self.popup.show(&p.content(s, self.front().is_some()));
        }
    }
}

// Application bindings use filenames, but two processes with the same filename
// are distinct input destinations. A missing snapshot must suspend ordinary keys.
#[derive(Default)]
struct Foreground {
    app: Option<(u32, String)>,
    initialized: bool,
}

impl Foreground {
    fn exe(&self) -> Option<&str> {
        self.app.as_ref().map(|(_, exe)| exe.as_str())
    }

    fn observe(
        &mut self,
        settings: &mut Settings,
        engine: &mut Engine,
        observed: Option<(u32, String)>,
        now: u64,
    ) -> (bool, Vec<Effect>) {
        let same_app = match (&self.app, &observed) {
            (Some((pid, exe)), Some((next_pid, next))) => {
                pid == next_pid && exe.eq_ignore_ascii_case(next)
            }
            (None, None) => true,
            _ => false,
        };
        let changed = !self.initialized || !same_app;
        let releases = if changed {
            self.initialized = true;
            self.app = observed;
            engine.foreground_changed(self.exe(), now)
        } else {
            engine.foreground_unchanged(now);
            Vec::new()
        };
        // Rematch the same process after an import, a model change or a rebind.
        let matched = settings.activate_app(self.exe().unwrap_or_default());
        (changed || matched, releases)
    }
}

impl Dashboard {
    pub(super) fn refresh_foreground(&mut self) -> bool {
        let rt = &mut self.runtime;
        rt.rematch_front = false;
        let observed = platform::foreground_app();
        let now = rt.now();
        let (changed, releases) =
            rt.foreground
                .observe(&mut self.settings, &mut rt.engine, observed, now);
        if !changed {
            return false;
        }
        if rt.input_panel().is_some() {
            rt.close();
        }
        rt.refresh_shortcuts(&self.settings);
        self.effects(releases);
        true
    }

    pub(super) fn running_apps(&self) -> Vec<String> {
        platform::running()
    }
    pub(super) fn cancel(&mut self) {
        self.cancel_input(false);
    }
    pub(super) fn cancel_input(&mut self, keep_mouse_mode: bool) {
        self.stop_audio_test();
        let rt = &mut self.runtime;
        rt.close();
        rt.voice_key = VoiceKey::default();
        // A pending HID tap has no engine session to emit Voice(false) yet.
        if let Some(monitor) = &rt.monitor {
            monitor.stop_voice_filter();
        }
        if rt.engine.voice_active() {
            rt.dirty.get_or_insert_with(Instant::now);
        }
        if let Some(g) = &mut self.guide
            && g.step == GuideStep::Trial
        {
            g.reset_trial();
        }
        let settings = self.trial.as_deref_mut().unwrap_or(&mut self.settings);
        let releases = if keep_mouse_mode {
            rt.engine.disconnect(settings, rt.now())
        } else {
            rt.engine.cancel(settings, rt.now())
        };
        self.trial = None;
        self.effects(releases);
        self.runtime.sender.release();
    }
    pub(super) fn shutdown(&mut self) {
        self.cancel();
        self.runtime.monitor.take();
        self.runtime.voice.take();
        self.runtime.tray.take();
        self.flush();
    }
    fn flush(&mut self) {
        if self.runtime.dirty.take().is_some()
            && let Err(e) = self.settings.save(&self.path)
        {
            self.notices
                .error(tr_format!("自动保存失败 · {e}", "Autosave failed · {e}"));
        }
    }
    pub(super) fn restart(&mut self, cx: &mut Context<Self>) -> bool {
        self.cancel_input(true);
        if let Some(g) = &mut self.guide
            && g.step >= GuideStep::Audio
        {
            g.configured = false;
            self.runtime
                .connect_voice(&self.settings, self.guide.as_ref());
        } else {
            if let Some(g) = &mut self.guide {
                g.input_lost();
            }
            self.runtime.reconnect(&self.settings, self.guide.as_ref());
        }
        self.save(cx)
    }
    pub(super) fn toggle_mapping(&mut self, cx: &mut Context<Self>) {
        if self.guide.is_none() {
            if !self.settings.mapping_enabled {
                // Drain native-mode edges before enabling mapped actions.
                self.poll_input();
            }
            self.settings.mapping_enabled = !self.settings.mapping_enabled;
            self.apply_mapping_mode(cx);
        }
    }

    fn apply_mapping_mode(&mut self, cx: &mut Context<Self>) {
        self.cancel();
        // Pausing mapping leaves the HID connection and live indicators intact.
        if self.runtime.listening() {
            self.runtime.connect_voice(&self.settings, None);
        } else {
            self.runtime.reconnect(&self.settings, None);
        }
        self.save(cx);
    }

    pub(super) fn toggle_mouse(&mut self, cx: &mut Context<Self>) {
        if self.guide.is_some() || !self.settings.mapping_enabled {
            return;
        }
        let rt = &mut self.runtime;
        let enabled = !rt.engine.mouse_mode();
        let effects = rt
            .engine
            .set_mouse_mode(&mut self.settings, rt.now(), enabled);
        rt.refresh_overview(&self.settings);
        self.effects(effects);
        cx.notify();
    }

    fn show_modal_panel(&mut self, p: Panel) {
        self.cancel_input(true);
        self.runtime.panel = Some(p);
        self.runtime.refresh_panel(&self.settings);
    }
    fn respond(&mut self, response: Response) {
        match response {
            Response::Stay => {}
            Response::Close => self.runtime.close(),
            Response::Redraw => self.runtime.refresh_panel(&self.settings),
            Response::Execute(Action::OpenApp(exe)) => {
                self.runtime.close();
                if self
                    .settings
                    .apps
                    .iter()
                    .any(|a| a.enabled && a.exe.eq_ignore_ascii_case(&exe))
                    && let Err(e) = platform::activate(&exe)
                {
                    self.notices.error(e);
                }
                self.refresh_foreground();
            }
            Response::Execute(action) => {
                self.runtime.close();
                let rt = &mut self.runtime;
                let effects = rt.engine.run(&mut self.settings, rt.now(), action);
                self.effects(effects);
            }
        }
    }

    fn effects(&mut self, effects: Vec<Effect>) {
        let mut starting_voice = false;
        for effect in effects {
            if matches!(effect, Effect::DrainVoice(_) | Effect::Voice(false))
                && let Some(monitor) = &self.runtime.monitor
            {
                monitor.stop_voice_filter();
            }
            let voice_tap = matches!(effect, Effect::VoiceTap(..));
            let starting_g10 = matches!(effect, Effect::VoiceTap(_, TapEdge::Start))
                && self.settings.remote().is_g10()
                && self.settings.current().remote_mic;
            let effect = if let Effect::VoiceTap(keys, edge) = effect {
                let rt = &mut self.runtime;
                let Some(shortcut) = rt.tap_sync.edge(rt.now(), keys, edge) else {
                    // The paired input is already recording, so no Start key is needed.
                    if starting_g10 {
                        rt.dictation_started();
                    }
                    continue;
                };
                shortcut
            } else {
                effect
            };
            match effect {
                Effect::DrainVoice(id) => {
                    self.runtime.voice_key.capture(false);
                    if let Some(g) = &mut self.guide {
                        g.draining(id);
                    }
                    self.runtime.dirty.get_or_insert_with(Instant::now);
                    if let Some(voice) = &self.runtime.voice {
                        voice.finish(id);
                    } else {
                        // A lost adapter cannot acknowledge successful output.
                        let rt = &mut self.runtime;
                        let releases = rt.engine.handle(
                            self.trial.as_deref_mut().unwrap_or(&mut self.settings),
                            rt.now(),
                            "options",
                            Input::Cancel,
                        );
                        if let Some(g) = &mut self.guide {
                            g.reset_trial();
                        }
                        self.effects(releases);
                    }
                }
                Effect::VoiceStopped(ack) => {
                    if let Some(g) = &mut self.guide {
                        g.ended(ack, self.settings.current().remote_mic);
                    }
                }
                Effect::Voice(on) => {
                    starting_voice = on;
                    self.runtime.voice_key.capture(on);
                    if on {
                        self.stop_audio_test();
                        self.runtime.audio_session = self.runtime.audio_session.wrapping_add(1);
                        self.runtime.pcm_received = false;
                        if let Some(g) = &mut self.guide
                            && !(self.settings.remote().is_g10()
                                && self.settings.current().remote_mic)
                        {
                            g.started();
                        }
                    }
                    self.runtime.dirty.get_or_insert_with(Instant::now);
                    if self.settings.current().remote_mic
                        && let Some(voice) = &self.runtime.voice
                    {
                        if on {
                            voice.open(
                                self.runtime.audio_session,
                                self.runtime.voice_key.via_hid_tap(),
                            );
                        } else {
                            voice.cancel();
                        }
                    }
                }
                Effect::Switcher {
                    trigger,
                    held,
                    at_ms,
                } => {
                    let panel = Panel::switcher(
                        &self.settings,
                        &self.running_apps(),
                        self.runtime.front().unwrap_or_default(),
                        trigger,
                        held,
                        at_ms,
                    );
                    self.show_modal_panel(panel);
                }
                Effect::OpenApp(exe) => {
                    let enabled = self
                        .settings
                        .apps
                        .iter()
                        .any(|a| a.enabled && a.exe.eq_ignore_ascii_case(&exe));
                    if !enabled {
                        self.runtime.engine.app_switch_failed(&exe);
                    } else if let Err(e) = platform::open_app(&exe) {
                        self.runtime.engine.app_switch_failed(&exe);
                        self.notices.error(e);
                    }
                    self.refresh_foreground();
                }
                Effect::Overview => self.runtime.toggle_overview(&self.settings),
                Effect::PhrasePad => self.show_modal_panel(Panel::phrases(&self.settings)),
                _ => {
                    let rt = &mut self.runtime;
                    let voice_start = std::mem::take(&mut starting_voice);
                    // A delayed HID tap already saw its physical break. A
                    // newly held F5 can only belong to another press.
                    let result = if voice_start
                        && !rt.voice_key.via_hid_tap()
                        && let Some(monitor) = &rt.monitor
                    {
                        rt.sender.send_voice_start(&effect, monitor)
                    } else if voice_tap || voice_start {
                        rt.sender.send(&effect)
                    } else {
                        rt.sender.send_mapped(&effect, &self.settings)
                    };
                    if let Err(e) = result {
                        if let Some(monitor) = &rt.monitor {
                            monitor.stop_voice_filter();
                        }
                        if let Some(g) = &mut self.guide {
                            g.reset_trial();
                        }
                        // A rejected hotkey must not leave the microphone
                        // recording or allow the rest of a macro to run.
                        let rt = &mut self.runtime;
                        rt.close();
                        rt.voice_key = VoiceKey::default();
                        rt.held.clear();
                        let releases = rt.engine.cancel(
                            self.trial.as_deref_mut().unwrap_or(&mut self.settings),
                            rt.now(),
                        );
                        if releases.contains(&Effect::Voice(false))
                            && self.settings.current().remote_mic
                            && let Some(voice) = &rt.voice
                        {
                            voice.cancel();
                        }
                        rt.sender.release();
                        rt.tap_sync.reset();
                        self.notices.error(e);
                        break;
                    }
                    if starting_g10 {
                        self.runtime.dictation_started();
                    }
                }
            }
        }
    }

    fn button(
        &mut self,
        key: &'static str,
        input: Input,
        at: Instant,
        source: Source,
        native: Option<input::NativeKey>,
    ) {
        if self.tools.recording().is_some() {
            return;
        }
        // A release can resolve a pending tap. Validate both edges and any
        // overdue timers, even between notifications or while editing.
        if self.settings.mapping_enabled {
            let captured = self.runtime.input_panel().is_some();
            self.refresh_foreground();
            if captured && self.runtime.input_panel().is_none() {
                if input != Input::Down {
                    self.runtime.held.remove(key);
                }
                return;
            }
        }
        let live = self.readiness();
        let rt = &mut self.runtime;
        if key == "options" && self.settings.mapping_enabled {
            let captured = rt.input_panel().is_some();
            let tap = self.settings.voice_tap_enabled() && !rt.engine.switching() && !captured;
            let stopping = rt.engine.voice_busy() && !rt.engine.voice_active();
            if source == Source::HidTap && !tap {
                return;
            }
            let output_missing =
                self.settings.remote().is_g10() && live.needs_audio && !live.output_ready;
            let can_start = !live.needs_audio
                || live.voice_ready && !output_missing
                || rt.engine.voice_active()
                || rt.engine.switching()
                || captured;
            let allowed = can_start && !(tap && stopping);
            let accepted = if self.settings.remote().is_g10() {
                rt.voice_key
                    .accept_g10(input, source, at, allowed && rt.connected)
            } else {
                rt.voice_key.accept(input, source, at, allowed, tap)
            };
            if !accepted {
                // Xiaomi's host-mic tap waits for key-up like Chromecast.
                // Only a verified Xiaomi keyboard owns an F5 repeat filter.
                if input == Input::Down
                    && native.is_some()
                    && rt.voice_key.waiting_for_hid_release()
                    && (self.guide.is_none() || self.trial.is_some())
                    && let Some(monitor) = &rt.monitor
                {
                    monitor.filter_voice_tap_repeats();
                }
                if !can_start && input == Input::Down {
                    if output_missing {
                        self.notices.fault(
                            NoticeSource::Receiver,
                            tr(
                                "请先选择可用的接收设备。",
                                "Choose an available receiver first.",
                            ),
                        );
                    } else {
                        self.notices.fault(
                            NoticeSource::Voice,
                            tr("蓝牙语音尚未连接，请检查遥控器麦克风或改用电脑麦克风。", "Bluetooth voice is offline. Check the remote mic or use the PC mic."),
                        );
                    }
                }
                return;
            }
        }
        let day = platform::local_day();
        let route = self.settings.mapping_enabled
            && self.guide.as_mut().is_none_or(|g| {
                if input == Input::Cancel && key == "options" {
                    g.reset_trial();
                }
                g.observe_key(key, input == Input::Down, live) && self.trial.is_some()
            });
        rt.engine.set_day(day);
        let ms = rt.elapsed(at);
        if route
            && rt.input_panel().is_none()
            && input != Input::Cancel
            && rt.engine.next_deadline_ms().is_some_and(|t| t <= ms)
        {
            let due = rt
                .engine
                .advance(self.trial.as_deref_mut().unwrap_or(&mut self.settings), ms);
            self.effects(due);
            // A due action may itself have switched apps.
            self.refresh_foreground();
        }
        let rt = &mut self.runtime;
        // An overdue gesture may have just opened a panel or paused mapping.
        let captured = rt.input_panel().is_some();
        if track_button(
            &mut rt.held,
            key,
            input,
            day,
            self.guide.is_none().then_some(&mut self.settings),
            captured,
        ) {
            rt.dirty.get_or_insert_with(Instant::now);
        }
        if input == Input::Down {
            rt.last_key = Some((key, Instant::now()));
        }
        if !route || !self.settings.mapping_enabled {
            return;
        }
        if let Some(p) = rt.input_panel() {
            let response = p.handle(key, input, ms);
            self.respond(response);
        } else {
            let effects = rt.engine.handle_with_native(
                self.trial.as_deref_mut().unwrap_or(&mut self.settings),
                ms,
                key,
                input,
                |action| native.is_some_and(|vk| vk.matches(action)),
            );
            self.effects(effects);
        }
    }

    pub(super) fn poll_input(&mut self) -> bool {
        let mut changed = false;
        while let Some(event) = self
            .runtime
            .monitor
            .as_ref()
            .and_then(|m| m.events.try_recv().ok())
        {
            changed = true;
            match event {
                input::Event::Error(e) => self.runtime.input_status = e,
                input::Event::Battery(value) => self.runtime.battery = value,
                input::Event::Connected => {
                    self.runtime.connected = true;
                    self.runtime.input_status = "按键已连接".into();
                    // A brief HID disconnect can fall between two GATT polls.
                    if self.settings.remote().is_g10()
                        && let Some(voice) = &self.runtime.voice
                    {
                        voice.input_connected();
                    }
                }
                input::Event::Disconnected => {
                    self.runtime.connected = false;
                    self.runtime.input_status = "等待按键重连".into();
                    self.runtime.held.clear();
                    self.runtime.last_key = None;
                    if self.settings.remote().is_g10() {
                        self.runtime.battery = None;
                        self.runtime.voice_ready = false;
                        self.runtime.pcm_received = false;
                        if let Some(voice) = &self.runtime.voice {
                            voice.cancel();
                        }
                    }
                    self.guide_input_lost();
                    self.cancel_input(true);
                }
                input::Event::Button {
                    key,
                    input,
                    at,
                    native,
                } => self.button(key, input, at, Source::Hid, native),
            }
        }
        while let Some(event) = self
            .runtime
            .voice
            .as_ref()
            .and_then(|v| v.events.try_recv().ok())
        {
            changed = true;
            match event {
                voice::Event::Status(text) => self.runtime.voice_status = text,
                voice::Event::Ready => {
                    if self.settings.remote().is_g10() && !self.runtime.connected {
                        continue;
                    }
                    self.runtime.voice_ready = true;
                    self.notices.resolve(NoticeSource::Voice);
                    self.runtime.voice_status = "蓝牙语音已连接".into();
                }
                voice::Event::Battery(level) => {
                    if !self.settings.remote().is_g10() {
                        self.runtime.battery = Some(level);
                    }
                }
                voice::Event::Opened(id) => {
                    let rt = &mut self.runtime;
                    if id == rt.audio_session
                        && let Some(start) = rt.engine.voice_opened(rt.now())
                    {
                        if let Some(g) = &mut self.guide {
                            g.started();
                        }
                        self.effects(vec![start]);
                    }
                }
                voice::Event::Button(down, at) => {
                    self.button(
                        "options",
                        if down { Input::Down } else { Input::Up },
                        at,
                        Source::Ble,
                        None,
                    );
                    // A native start may be rejected by the guide, an overlay or a
                    // disconnected input. Do not leave the remote capturing audio.
                    if down
                        && self.settings.remote().is_g10()
                        && !self.runtime.engine.voice_busy()
                        && let Some(voice) = &self.runtime.voice
                    {
                        voice.cancel();
                    }
                }
                voice::Event::AudioStarted(id) => {
                    if id == self.runtime.audio_session && self.runtime.engine.voice_busy() {
                        self.runtime.pcm_received = true;
                        // A retry after a stream timeout reuses the existing
                        // connection, so no new Ready event clears the error.
                        if self.runtime.voice_ready {
                            self.runtime.voice_status = "蓝牙语音已连接".into();
                        }
                        if let Some(g) = &mut self.guide {
                            g.samples();
                        }
                    }
                }
                voice::Event::Drained(id) => {
                    let rt = &mut self.runtime;
                    let now = rt.now();
                    if !rt.engine.waiting_for_drain(id) || rt.tap_sync.defer_drain(now, id) {
                        continue;
                    }
                    let releases = rt.engine.drained(id, now);
                    self.effects(releases);
                }
                voice::Event::Ended(id, at) => {
                    self.refresh_foreground();
                    let rt = &mut self.runtime;
                    if id != rt.audio_session || !rt.engine.voice_active() {
                        continue;
                    }
                    if self.settings.remote().is_g10() {
                        rt.voice_key.g10_native_end(at);
                    } else {
                        rt.voice_key = VoiceKey::default();
                    }
                    rt.held.remove("options");
                    let settings = self.trial.as_deref_mut().unwrap_or(&mut self.settings);
                    let mut effects = rt.engine.finish_voice(settings, rt.now());
                    effects.extend(rt.engine.handle(settings, rt.now(), "options", Input::Up));
                    self.effects(effects);
                }
                voice::Event::Cancel(text) => {
                    self.runtime.voice_status = text;
                    self.runtime.voice_ready = false;

                    if !self.settings.remote().is_g10() {
                        self.runtime.battery = None;
                    }
                    self.runtime.pcm_received = false;
                    if self.runtime.voice_key.depends_on_ble() || self.settings.current().remote_mic
                    {
                        self.runtime.held.remove("options");
                        if let Some(g) = &mut self.guide {
                            g.reset_trial();
                            if self.settings.current().remote_mic && g.step > GuideStep::Audio {
                                self.guide_audio_lost();
                                continue;
                            }
                        }
                        let rt = &mut self.runtime;
                        rt.voice_key = VoiceKey::default();
                        let releases = rt.engine.handle(
                            self.trial.as_deref_mut().unwrap_or(&mut self.settings),
                            rt.now(),
                            "options",
                            Input::Cancel,
                        );
                        self.effects(releases);
                    }
                }
            }
        }
        // Process both queues first, even when a slow UI poll sees the
        // native notification and the fallback deadline in the same frame.
        let now = Instant::now();
        while self.runtime.voice_key.take_hid_tap(now) {
            self.button("options", Input::Down, now, Source::HidTap, None);
            self.button("options", Input::Up, now, Source::HidTap, None);
            changed = true;
        }
        // Give physical input priority over a racing manual IME close.
        let rt = &mut self.runtime;
        let now = rt.now();
        if let Some(action) = rt.tap_sync.poll(now) {
            let effects = match action {
                tap_sync::Action::Drained(id) => rt.engine.drained(id, now),
                tap_sync::Action::Closed | tap_sync::Action::NoResponse => {
                    if action == tap_sync::Action::NoResponse {
                        self.notices.warn(
                            tr("未检测到微信输入法录音，已停止收音。请检查点按快捷键和录音设备。", "WeType is not recording. Capture stopped. Check the tap shortcut and recording device."),
                        );
                        if let Some(guide) = &mut self.guide {
                            guide.reset_trial();
                        }
                    }
                    rt.engine
                        .finish_voice(self.trial.as_deref_mut().unwrap_or(&mut self.settings), now)
                }
            };
            self.effects(effects);
            changed = true;
        }
        changed
    }

    pub(super) fn tray_controls(&self, cx: &App) -> platform::TrayControls {
        // Native pickers run on another thread. The UI still receives commands
        // while the dialog is open, and retains the task after cancellation.
        let picking_file = [&self.backup_task, &self.export_task]
            .into_iter()
            .flatten()
            .any(|task| !task.is_ready());
        platform::TrayControls {
            mapping: self.settings.mapping_enabled,
            mouse: self.runtime.engine.mouse_mode(),
            guide: self.guide.is_some(),
            editing: picking_file || self.has_pending_edit(cx),
            checking_updates: self.updates.pending,
        }
    }

    pub(super) fn poll(&mut self, window: &mut Window, cx: &mut Context<Self>) -> u64 {
        if let Some(tray) = &self.runtime.tray {
            tray.update(
                &self.settings.remote().model,
                self.tray_controls(cx),
                self.runtime.connected,
                self.runtime.voice_ready,
            );
        }
        while let Some(action) = self.runtime.tray.as_ref().and_then(|tray| tray.poll()) {
            if !self.tray_controls(cx).allows(action) {
                continue;
            }
            match action {
                TrayAction::Suspend => {
                    self.cancel_input(true);
                    self.runtime.monitor.take();
                    self.runtime.voice.take();
                    self.runtime.tap_sync = Default::default();
                    self.runtime.connected = false;
                    self.runtime.voice_ready = false;
                    self.runtime.held.clear();
                    self.guide_input_lost();
                    self.flush();
                }
                TrayAction::Resume => {
                    self.cancel_input(true);
                    self.refresh_foreground();
                    self.runtime.reconnect(&self.settings, self.guide.as_ref());
                    cx.notify();
                }
                TrayAction::Exit => {
                    self.shutdown();
                    cx.quit();
                    return 500;
                }
                TrayAction::Repository => cx.open_url(updates::REPOSITORY),
                TrayAction::Website => cx.open_url(updates::WEBSITE),
                TrayAction::About => self.show_about(cx),
                TrayAction::Show
                | TrayAction::Guide
                | TrayAction::Reset
                | TrayAction::Settings
                | TrayAction::Feedback
                | TrayAction::CheckUpdates => {
                    if self.runtime.engine.switching() || self.runtime.input_panel().is_some() {
                        self.cancel_input(true);
                    }
                    cx.activate(true);
                    window.activate_window();
                    match action {
                        TrayAction::Guide => self.open_guide(window, cx),
                        TrayAction::Settings => self.navigate(Page::Settings, window, cx),
                        TrayAction::Feedback => self.open_feedback(window, cx),
                        TrayAction::CheckUpdates => self.check_updates(true, cx),
                        TrayAction::Reset => {
                            self.navigate(Page::Mapping, window, cx);
                            self.confirm_reset =
                                Some(mapping::ProfileTarget::capture(&self.settings));
                            cx.notify();
                        }
                        _ => {}
                    }
                }
                TrayAction::Mapping => self.toggle_mapping(cx),
                TrayAction::Mouse => self.toggle_mouse(cx),
                TrayAction::Overview => {
                    self.refresh_foreground();
                    self.runtime.toggle_overview(&self.settings);
                    cx.notify();
                }
            }
        }
        let mut changed = false;
        let periodic = self.runtime.check_app.elapsed() >= Duration::from_millis(250);
        if self.runtime.foreground_monitor.changed() || self.runtime.rematch_front || periodic {
            changed |= self.refresh_foreground();
        }
        if periodic {
            self.runtime.check_app = Instant::now();
            changed |= self.notices.expire(self.runtime.check_app);
            self.poll_updates(cx);
            if self.page == Page::Statistics {
                let today = platform::local_day();
                if today != self.runtime.last_day {
                    self.runtime.last_day = today;
                    changed = true;
                }
            }
            if self.page == Page::Apps
                && self.runtime.check_running.elapsed() >= Duration::from_secs(2)
            {
                self.runtime.check_running = Instant::now();
                let running = self.running_apps();
                if running != self.runtime.running {
                    self.runtime.running = running;
                    changed = true;
                }
            }
            self.runtime.popup.set_dark(cx.theme().is_dark());
            if let Some(panel @ Panel::Switcher { .. }) = self.runtime.panel.as_mut() {
                let response = panel.refresh_apps(&self.settings, &platform::running());
                self.respond(response);
            }
        }
        if self.runtime.panel.is_some()
            && let Some(action) = self.runtime.popup.poll()
        {
            match action {
                platform::PopupAction::Close => self.runtime.close(),
                platform::PopupAction::AppPress => {
                    if let Some(Panel::Switcher { auto_confirm, .. }) = self.runtime.panel.as_mut()
                    {
                        *auto_confirm = false;
                    }
                }
                platform::PopupAction::App(exe) => {
                    if let Some(panel @ Panel::Switcher { .. }) = self.runtime.panel.as_ref() {
                        let response = panel.click_app(&exe, &self.settings, &platform::running());
                        self.respond(response);
                    }
                }
                platform::PopupAction::Phrase(index) => {
                    let now = self.runtime.now();
                    if let Some(panel @ Panel::Phrases { .. }) = self.runtime.panel.as_mut() {
                        let response = panel.click(index, now);
                        self.respond(response);
                    }
                }
            }
            changed = true;
        }
        let was_mapping = self.settings.mapping_enabled;
        changed |= self.poll_input();
        if self.guide.is_some() || was_mapping {
            let rt = &mut self.runtime;
            let now = rt.now();
            if let Some(panel) = rt.input_panel() {
                let response = panel.advance(now);
                self.respond(response);
            } else if rt.engine.next_deadline_ms().is_some_and(|ms| ms <= now) {
                changed |= self.refresh_foreground();
                let rt = &mut self.runtime;
                let was_mouse = rt.engine.mouse_mode();
                let effects = rt
                    .engine
                    .advance(self.trial.as_deref_mut().unwrap_or(&mut self.settings), now);
                changed |= was_mouse != rt.engine.mouse_mode()
                    || effects.iter().any(|e| !matches!(e, Effect::Move(..)));
                self.effects(effects);
            }
            if self.guide.is_none() && !self.settings.mapping_enabled {
                self.apply_mapping_mode(cx);
                changed = true;
            }
        }
        // A deadline may toggle mouse mode without emitting a desktop effect.
        self.runtime.refresh_overview(&self.settings);
        if self
            .runtime
            .last_key
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_millis(450))
        {
            self.runtime.last_key = None;
            changed = true;
        }
        if self
            .runtime
            .dirty
            .is_some_and(|at| at.elapsed() >= Duration::from_secs(2))
        {
            self.flush();
            changed = true;
        }
        if changed {
            cx.notify();
        }
        if self.runtime.connected
            || self.runtime.panel.is_some()
            || self.runtime.engine.voice_busy()
        {
            12
        } else {
            100
        }
    }
}

#[cfg(test)]
mod button_tests {
    use super::*;
    use Input::{Cancel, Down, Up};

    #[test]
    fn paused_presses_count_once_per_physical_press_and_setup_stays_isolated() {
        let mut s = Settings {
            mapping_enabled: false,
            ..Settings::default()
        };
        let mut held = BTreeSet::new();
        for (day, release) in [(10, Cancel), (11, Up)] {
            for (input, dirty) in [(Down, true), (Down, false), (release, false), (Up, false)] {
                assert_eq!(
                    track_button(&mut held, "dpadUp", input, day, Some(&mut s), false),
                    dirty
                );
            }
            assert!(held.is_empty());
            assert_eq!(s.stats.days[&day].by_key["dpadUp"], 1);
        }
        for edge in [Down, Up] {
            assert!(!track_button(&mut held, "options", edge, 12, None, false));
            assert_eq!(held.contains("options"), edge == Down);
        }
        assert_eq!(s.stats.presses, 2);
        assert!(!s.stats.days.contains_key(&12));
    }

    #[test]
    fn interactive_panels_count_navigation_but_overview_leaves_counting_to_engine() {
        let mut s = Settings::default();
        let mut held = BTreeSet::new();
        let running: Vec<_> = s.apps.iter().take(2).map(|a| a.exe.clone()).collect();
        let mut apps = Panel::switcher(&s, &running, &running[0], "power".into(), false, 0);
        let mut phrases = Panel::phrases(&s);
        for (panel, day) in [(&mut apps, 20), (&mut phrases, 21)] {
            for (at, edge) in [(0, Down), (1, Down), (2, Up)] {
                let dirty = track_button(
                    &mut held,
                    "dpadRight",
                    edge,
                    day,
                    Some(&mut s),
                    panel.captures_input(),
                );
                assert_eq!(dirty, at == 0);
                let _ = panel.handle("dpadRight", edge, at);
            }
            assert_eq!(s.stats.days[&day].presses, 1);
        }
        let overview = Panel::overview(false, &held);
        let mut engine = Engine::default();
        engine.set_day(22);
        for (at, edge) in [(0, Down), (1, Down), (2, Up)] {
            track_button(
                &mut held,
                "dpadRight",
                edge,
                22,
                Some(&mut s),
                overview.captures_input(),
            );
            engine.handle(&mut s, at, "dpadRight", edge);
        }
        assert_eq!(s.stats.days[&22].presses, 1);
        assert_eq!(s.stats.presses, 3);
        assert_eq!(s.stats.by_key["dpadRight"], 3);
    }
}

#[cfg(test)]
mod foreground_tests {
    use super::*;

    fn app(pid: u32, name: &str) -> Option<(u32, String)> {
        Some((pid, name.to_owned()))
    }

    #[test]
    fn launch_waits_for_a_fresh_snapshot_even_if_the_target_is_already_frontmost() {
        let mut s = Settings::default();
        s.macros[0].steps = vec![
            Step {
                action: Action::OpenApp("Cursor.exe".into()),
                delay_ms: 0,
            },
            Step {
                action: Action::Text("next".into()),
                delay_ms: 0,
            },
        ];
        let launch = Action::Macro(s.macros[0].id.clone());
        for name in ["Cursor.exe", "Claude.exe"] {
            let mut front = Foreground::default();
            let mut engine = Engine::default();
            front.observe(&mut s, &mut engine, app(10, name), 0);
            assert_eq!(
                engine.run(&mut s, 1, launch.clone()),
                [Effect::OpenApp("Cursor.exe".into())]
            );
            assert!(engine.advance(&mut s, 2).is_empty());
            assert_eq!(
                front.observe(&mut s, &mut engine, app(10, name), 3),
                (false, vec![])
            );
            if name != "Cursor.exe" {
                assert!(engine.advance(&mut s, 3).is_empty());
                front.observe(&mut s, &mut engine, app(11, "CURSOR.EXE"), 4);
            }
            assert_eq!(engine.advance(&mut s, 5), [Effect::Text("next".into())]);
            assert_eq!(engine.next_deadline_ms(), None);
        }
    }

    #[test]
    fn dashboard_focus_and_editing_do_not_override_the_foreground_profile() {
        let mut s = Settings::default();
        let mut front = Foreground::default();
        let mut engine = Engine::default();
        s.current_mut().active_profile = "claude.exe".into();
        front.observe(&mut s, &mut engine, app(10, "Cursor.exe"), 0);
        assert_eq!(s.profile().id, "cursor.exe");
        front.observe(&mut s, &mut engine, app(20, "RcHarness.exe"), 10);
        assert_eq!(s.profile().id, "default");
        s.current_mut().edited_profile = "chatgpt.exe".into();
        front.observe(&mut s, &mut engine, app(10, "Cursor.exe"), 20);
        assert_eq!(s.profile().id, "cursor.exe");
        assert_eq!(s.edited_profile().id, "chatgpt.exe");
        for (at, input) in [(20, Input::Down), (30, Input::Up), (40, Input::Down)] {
            assert!(engine.handle(&mut s, at, "dpadUp", input).is_empty());
        }
        assert_eq!(
            engine.handle(&mut s, 50, "dpadUp", Input::Up),
            [
                Effect::Shortcut("Ctrl+I".into(), true),
                Effect::Shortcut("Ctrl+I".into(), false),
            ]
        );
        s.apps.push(AppBinding {
            name: "RcHarness".into(),
            exe: "RcHarness.exe".into(),
            enabled: true,
            profiles: [(s.selected_remote.clone(), "claude.exe".into())].into(),
        });
        front.observe(&mut s, &mut engine, app(20, "RcHarness.exe"), 60);
        assert_eq!(s.profile().id, "claude.exe");
    }

    #[test]
    fn same_process_rematches_after_rebind_model_change_and_import() {
        let mut s = Settings::default();
        let mut front = Foreground::default();
        let mut engine = Engine::default();
        let cursor = || app(10, "Cursor.exe");
        front.observe(&mut s, &mut engine, cursor(), 0);
        let app = s.apps.iter_mut().find(|a| a.exe == "Cursor.exe").unwrap();
        app.profiles.remove(&s.selected_remote);
        s.current_mut().default_profile = "claude.exe".into();
        assert!(front.observe(&mut s, &mut engine, cursor(), 1).0);
        assert_eq!(s.profile().id, "claude.exe");
        s.selected_remote = remotes()[1].id.clone();
        front.observe(&mut s, &mut engine, cursor(), 2);
        assert_eq!(s.profile().id, "cursor.exe");
        s = Settings::default();
        front.observe(&mut s, &mut engine, cursor(), 3);
        assert_eq!(s.profile().id, "cursor.exe");
    }

    #[test]
    fn unknown_foreground_blocks_ordinary_keys_from_startup_and_cancels_timers() {
        let mut s = Settings::default();
        let mut front = Foreground::default();
        let mut engine = Engine::default();
        front.observe(&mut s, &mut engine, None, 0);
        for (at, edge) in [(1, Input::Down), (2, Input::Up)] {
            assert!(engine.handle(&mut s, at, "buttonA", edge).is_empty());
        }
        assert_eq!(engine.next_deadline_ms(), None);
        front.observe(&mut s, &mut engine, app(10, "Cursor.exe"), 5);
        engine.handle(&mut s, 10, "buttonA", Input::Down);
        engine.handle(&mut s, 20, "buttonA", Input::Up);
        assert_eq!(engine.next_deadline_ms(), Some(320));
        front.observe(&mut s, &mut engine, None, 320);
        assert!(engine.advance(&mut s, 320).is_empty());
        assert_eq!(engine.next_deadline_ms(), None);
    }

    #[test]
    fn a_new_process_releases_the_old_hold_even_for_the_same_executable() {
        let mut s = Settings::default();
        let mut front = Foreground::default();
        let mut engine = Engine::default();
        front.observe(&mut s, &mut engine, app(10, "Cursor.exe"), 0);
        let change = |s: &mut Settings, key: &str, value: &str| {
            *s.profile_mut().bindings.get_mut(key).unwrap() = Binding {
                single: Action::Shortcut(value.into()),
                ..Binding::default()
            };
        };
        change(&mut s, "dpadUp", "A");
        assert_eq!(
            engine.handle(&mut s, 0, "dpadUp", Input::Down),
            [Effect::Shortcut("A".into(), true)]
        );
        assert_eq!(
            front.observe(&mut s, &mut engine, app(10, "CURSOR.EXE"), 3),
            (false, vec![])
        );
        assert_eq!(
            front.observe(&mut s, &mut engine, app(11, "Cursor.exe"), 5),
            (true, vec![Effect::Shortcut("A".into(), false)])
        );
        front.observe(&mut s, &mut engine, app(21, "Claude.exe"), 6);
        change(&mut s, "dpadUp", "C");
        change(&mut s, "dpadDown", "D");
        assert_eq!(
            engine.handle(&mut s, 10, "dpadDown", Input::Down),
            [Effect::Shortcut("D".into(), true)]
        );
        assert!(engine.handle(&mut s, 20, "dpadUp", Input::Up).is_empty());
        assert_eq!(
            engine.handle(&mut s, 30, "dpadDown", Input::Up),
            [Effect::Shortcut("D".into(), false)]
        );
    }
}
