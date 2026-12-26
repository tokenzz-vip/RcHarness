//! The UI thread serializes all adapters. Only this module dispatches engine effects.
use super::*;
use platform::{TrayAction, input, voice};
use rcharness_core::{
    engine::{Effect, Engine},
    gestures::Input,
};
mod panel;
use panel::{Panel, Response};

pub(super) struct Runtime {
    pub(super) engine: Engine,
    pub(super) connected: bool,
    pub(super) battery: Option<u8>,
    pub(super) pcm_received: bool,
    pub(super) voice_status: String,
    pub(super) input_status: String,
    pub(super) tray: Option<platform::Tray>,
    pub(super) dirty: Option<Instant>,
    pub(super) front: String,
    pub(super) last_key: Option<(&'static str, Instant)>,
    monitor: Option<input::Monitor>,
    voice: Option<voice::Voice>,
    sender: platform::desktop::Sender,
    popup: platform::Popup,
    panel: Option<Panel>,
    opened: Instant,
    start: Instant,
    check_app: Instant,
    voice_edge: Option<bool>,
    last_release: Option<(bool, Instant)>,
}

impl Runtime {
    pub(super) fn new(s: &Settings) -> Self {
        let now = Instant::now();
        let mut runtime = Self {
            engine: Engine::default(),
            connected: false,
            battery: None,
            pcm_received: false,
            voice_status: String::new(),
            input_status: String::new(),
            tray: platform::Tray::start().ok(),
            dirty: None,
            front: String::new(),
            last_key: None,
            monitor: None,
            voice: None,
            sender: Default::default(),
            popup: Default::default(),
            panel: None,
            opened: now,
            start: now,
            check_app: now,
            voice_edge: None,
            last_release: None,
        };
        runtime.reconnect(s);
        runtime
    }
    fn elapsed(&self, at: Instant) -> u64 {
        at.saturating_duration_since(self.start).as_millis() as u64
    }
    fn now(&self) -> u64 {
        self.elapsed(Instant::now())
    }
    pub(super) fn reconnect(&mut self, s: &Settings) {
        self.monitor.take();
        self.voice.take();
        self.connected = false;
        self.battery = None;
        self.pcm_received = false;
        self.last_key = None;
        self.voice_status = "未启用".into();
        self.input_status = if s.setup_done {
            "映射已关闭"
        } else {
            "等待设置"
        }
        .into();
        if !s.setup_done || !s.mapping_enabled {
            return;
        }
        self.input_status = "等待按键连接".into();
        match input::listen(&s.selected_remote) {
            Ok(monitor) => self.monitor = Some(monitor),
            Err(e) => self.input_status = e,
        }
        let r = s.current();
        if s.remote().has_voice() {
            self.voice = voice::connect(
                &s.selected_remote,
                r.remote_mic.then(|| r.audio_device.clone()),
                r.gain_db,
                r.voice_toggle && r.remote_mic,
            );
            self.voice_status = if self.voice.is_some() {
                "正在连接蓝牙语音…"
            } else {
                "语音连接不可用"
            }
            .into();
        }
    }
    fn close(&mut self) {
        self.popup.hide();
        self.panel = None;
    }
    fn refresh_panel(&mut self, s: &Settings) {
        if let Some(p) = &self.panel {
            self.popup.show(&p.label(s));
        }
    }
}

impl Dashboard {
    pub(super) fn running_apps(&self) -> Vec<String> {
        platform::running()
    }
    pub(super) fn cancel(&mut self) {
        let rt = &mut self.runtime;
        rt.close();
        rt.voice_edge = None;
        rt.last_release = None;
        if rt.engine.voice_active() {
            rt.dirty = Some(Instant::now());
        }
        let releases = rt.engine.cancel(&mut self.settings, rt.now());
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
            self.status = format!("自动保存失败 · {e}");
        }
    }
    pub(super) fn restart(&mut self, cx: &mut Context<Self>) {
        self.cancel();
        self.runtime.reconnect(&self.settings);
        self.save(cx);
    }
    pub(super) fn toggle_mapping(&mut self, cx: &mut Context<Self>) {
        if self.settings.setup_done {
            self.settings.mapping_enabled = !self.settings.mapping_enabled;
            self.restart(cx);
        }
    }
    pub(super) fn toggle_mouse(&mut self, cx: &mut Context<Self>) {
        if !self.settings.setup_done || !self.settings.mapping_enabled {
            return;
        }
        let enabled = !self.runtime.engine.mouse_mode();
        self.cancel();
        let rt = &mut self.runtime;
        let effects = rt
            .engine
            .set_mouse_mode(&mut self.settings, rt.now(), enabled);
        self.effects(effects);
        cx.notify();
    }

    fn show_panel(&mut self, p: Panel) {
        self.cancel();
        self.runtime.panel = Some(p);
        self.runtime.opened = Instant::now();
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
                    self.status = e;
                }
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
        for effect in effects {
            match effect {
                Effect::DrainVoice(id) => {
                    self.runtime.dirty = Some(Instant::now());
                    if let Some(voice) = &self.runtime.voice {
                        voice.finish(id);
                    } else {
                        let releases = self.runtime.engine.drained(id);
                        self.effects(releases);
                    }
                }
                Effect::Voice(on) => {
                    if on {
                        self.runtime.pcm_received = false;
                    }
                    self.runtime.dirty = Some(Instant::now());
                    if self.settings.current().remote_mic
                        && let Some(voice) = &self.runtime.voice
                    {
                        voice.set_capture(on);
                    }
                }
                Effect::Switcher => {
                    if let Some(panel) =
                        Panel::switcher(&self.settings, &self.running_apps(), &self.runtime.front)
                    {
                        self.show_panel(panel);
                    } else {
                        self.status = "当前没有已启用且正在运行的应用".into();
                    }
                }
                Effect::OpenApp(exe) => {
                    if self
                        .settings
                        .apps
                        .iter()
                        .any(|a| a.enabled && a.exe.eq_ignore_ascii_case(&exe))
                        && let Err(e) = platform::open_app(&exe)
                    {
                        self.status = e;
                    }
                }
                Effect::Overview => self.show_panel(Panel::Overview),
                Effect::PhrasePad => self.show_panel(Panel::phrases(&self.settings)),
                _ => {
                    if let Err(e) = self.runtime.sender.send(&effect) {
                        self.status = e;
                    }
                }
            }
        }
    }

    fn button(&mut self, key: &'static str, input: Input, at: Instant, ble: bool) {
        let rt = &mut self.runtime;
        // Some remotes deliver the same voice edge over both HID and ATVV.
        // Keep one owner for each press. Never pair an unrelated release with it.
        if key == "options" {
            match input {
                Input::Down
                    if rt.voice_edge.is_some()
                        || rt.last_release.is_some_and(|(source, when)| {
                            source != ble
                                && at.saturating_duration_since(when) < Duration::from_millis(150)
                        }) =>
                {
                    return;
                }
                Input::Down => rt.voice_edge = Some(ble),
                _ if rt.voice_edge != Some(ble) => return,
                _ => {
                    rt.voice_edge = None;
                    rt.last_release = Some((ble, at));
                }
            }
        }
        rt.engine.set_day(platform::local_day());
        let ms = rt.elapsed(at);
        if input == Input::Down {
            rt.last_key = Some((key, Instant::now()));
            rt.dirty = Some(Instant::now());
        }
        if let Some(p) = rt.panel.as_mut() {
            rt.opened = Instant::now();
            let response = p.handle(key, input, ms);
            self.respond(response);
        } else {
            let effects = rt.engine.handle(&mut self.settings, ms, key, input);
            self.effects(effects);
        }
    }

    fn poll_input(&mut self) -> bool {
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
                input::Event::Connected => {
                    self.runtime.connected = true;
                    self.runtime.input_status = "按键已连接".into();
                }
                input::Event::Disconnected => {
                    self.runtime.connected = false;
                    self.runtime.input_status = "等待按键重连".into();
                    self.cancel();
                }
                input::Event::Button { key, input, at } => self.button(key, input, at, false),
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
                voice::Event::Battery(level) => self.runtime.battery = Some(level),
                voice::Event::Button(down) => self.button(
                    "options",
                    if down { Input::Down } else { Input::Up },
                    Instant::now(),
                    true,
                ),
                voice::Event::AudioStarted => self.runtime.pcm_received = true,
                voice::Event::Drained(id) => {
                    let releases = self.runtime.engine.drained(id);
                    self.effects(releases);
                }
                voice::Event::Ended => {
                    let rt = &mut self.runtime;
                    rt.voice_edge = None;
                    let mut effects = rt.engine.finish_voice(&mut self.settings, rt.now());
                    effects.extend(rt.engine.handle(
                        &mut self.settings,
                        rt.now(),
                        "options",
                        Input::Up,
                    ));
                    self.effects(effects);
                }
                voice::Event::Cancel(text) => {
                    self.runtime.voice_status = text;
                    self.runtime.battery = None;
                    self.runtime.pcm_received = false;
                    if self.runtime.voice_edge == Some(true) || self.settings.current().remote_mic {
                        let rt = &mut self.runtime;
                        rt.voice_edge = None;
                        let releases = rt.engine.handle(
                            &mut self.settings,
                            rt.now(),
                            "options",
                            Input::Cancel,
                        );
                        self.effects(releases);
                    }
                }
            }
        }
        changed
    }

    pub(super) fn poll(&mut self, window: &mut Window, cx: &mut Context<Self>) -> u64 {
        while let Some(action) = self.runtime.tray.as_ref().and_then(|tray| tray.poll()) {
            match action {
                TrayAction::Suspend => {
                    self.cancel();
                    self.runtime.monitor.take();
                    self.runtime.voice.take();
                    self.runtime.connected = false;
                    self.flush();
                }
                TrayAction::Resume => {
                    self.cancel();
                    self.runtime.reconnect(&self.settings);
                    cx.notify();
                }
                TrayAction::Exit => {
                    self.shutdown();
                    cx.quit();
                    return 500;
                }
                TrayAction::Show => {
                    if self.runtime.engine.switching() || self.runtime.panel.is_some() {
                        self.cancel();
                    }
                    cx.activate(true);
                    window.activate_window();
                }
                TrayAction::Mapping if !self.settings.setup_done => {
                    cx.activate(true);
                    window.activate_window();
                    self.navigate(Page::Connection, window, cx);
                }
                TrayAction::Mapping => self.toggle_mapping(cx),
                TrayAction::Mouse => self.toggle_mouse(cx),
                TrayAction::Overview => {
                    if self.runtime.panel.is_some() {
                        self.runtime.close();
                    } else {
                        self.show_panel(Panel::Overview);
                    }
                }
            }
        }
        let mut changed = false;
        if self.runtime.check_app.elapsed() >= Duration::from_millis(250) {
            self.runtime.check_app = Instant::now();
            if self.edit.is_none()
                && !self.confirm_reset
                && let Some(exe) = platform::foreground()
                && self.runtime.front != exe
            {
                if matches!(
                    self.runtime.panel,
                    Some(Panel::Phrases { .. } | Panel::Switcher { .. })
                ) {
                    self.runtime.close();
                }
                self.runtime.front = exe;
                if self.settings.activate_app(&self.runtime.front) {
                    self.confirm_reset = false;
                    self.runtime.dirty = Some(Instant::now());
                    if self.runtime.panel.is_some() {
                        self.runtime.refresh_panel(&self.settings);
                    }
                }
                changed = true;
            }
        }
        if self.runtime.panel.is_some() && self.runtime.opened.elapsed() > Duration::from_secs(20) {
            self.runtime.close();
        }
        if self.settings.setup_done && self.settings.mapping_enabled {
            changed |= self.poll_input();
            let rt = &mut self.runtime;
            let now = rt.now();
            if let Some(panel) = rt.panel.as_mut() {
                let response = panel.advance(now);
                self.respond(response);
            } else if rt.engine.next_deadline_ms().is_some_and(|ms| ms <= now) {
                let effects = rt.engine.advance(&mut self.settings, now);
                changed |= effects.iter().any(|e| !matches!(e, Effect::Move(..)));
                self.effects(effects);
            }
            if !self.settings.mapping_enabled {
                self.restart(cx);
                changed = true;
            }
        }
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
            || self.runtime.engine.voice_active()
        {
            12
        } else {
            100
        }
    }
}
