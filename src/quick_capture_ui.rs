//! Captura rápida (item 22): o estado e a janelinha. O atalho global (em `quick_capture_win`)
//! avisa por um canal; a cada quadro o app olha o canal, e, com a opção ligada, abre a janelinha
//! por cima das outras, num viewport próprio do egui: aparece mesmo com a janela principal
//! minimizada e não a traz para a frente. Enter grava, Shift+Enter quebra a linha, Esc fecha sem
//! gravar. Gravar na nota fica com o app (`app/captura.rs`).
use crate::theme::space;
use eframe::egui::{
    self, Key, RichText, ViewportBuilder, ViewportClass, ViewportCommand, ViewportId,
};
use rustidian::{i18n::t, quick_capture::Shortcut, quick_capture_win::Hotkey};
use std::sync::mpsc::{Receiver, Sender};

/// O tamanho da janelinha, em pontos.
const SIZE: egui::Vec2 = egui::vec2(420.0, 160.0);

/// O que o dono decidiu na janelinha.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Save(String),
    Cancel,
}

struct Window {
    text: String,
    /// Quadros desde que abriu (ou desde o último aperto do atalho com ela aberta): nos
    /// primeiros a janela pede o foco do sistema.
    frames: u32,
    /// O campo já recebeu o foco: depois disso o clique do dono manda.
    focused: bool,
}

pub struct Capture {
    sender: Sender<()>,
    events: Receiver<()>,
    hotkey: Option<Hotkey>,
    /// O atalho que está valendo (registrado; nos testes, só marcado, sem chamar o Windows).
    registered: Option<Shortcut>,
    /// A última tentativa que falhou: não se repete até o atalho mudar.
    failed: Option<Shortcut>,
    window: Option<Window>,
    window_rect: Option<egui::Rect>,
    /// O texto do atalho enquanto o dono o edita nas Configurações.
    pub draft: Option<String>,
    /// O motivo do último registro que falhou, mostrado nas Configurações.
    pub warning: Option<String>,
}

impl Default for Capture {
    fn default() -> Self {
        let (sender, events) = std::sync::mpsc::channel();
        Self {
            sender,
            events,
            hotkey: None,
            registered: None,
            failed: None,
            window: None,
            window_rect: None,
            draft: None,
            warning: None,
        }
    }
}

impl Capture {
    /// O lado de quem avisa "o atalho foi apertado" (os testes usam no lugar do Windows).
    #[cfg(test)]
    pub fn sender(&self) -> Sender<()> {
        self.sender.clone()
    }

    pub fn is_open(&self) -> bool {
        self.window.is_some()
    }

    #[cfg(test)]
    pub fn registered(&self) -> Option<Shortcut> {
        self.registered
    }

    /// Onde a janelinha foi desenhada no último quadro (os testes recortam a captura por ele).
    #[cfg(test)]
    pub fn window_rect(&self) -> Option<egui::Rect> {
        self.window_rect
    }

    /// O id do campo de texto da janelinha.
    pub fn field_id() -> egui::Id {
        egui::Id::unique("quick-capture-field")
    }

    pub fn close(&mut self) {
        self.window = None;
    }

    /// Cada quadro: ajusta o atalho ao que as Configurações pedem e atende os avisos do canal.
    /// Devolve o aviso de um registro que acabou de falhar.
    pub fn sync(&mut self, ctx: &egui::Context, enabled: bool, shortcut: &str) -> Option<String> {
        while self.events.try_recv().is_ok() {
            // Desligada, o aperto é ignorado.
            if !enabled {
                continue;
            }
            match &mut self.window {
                Some(window) => {
                    window.frames = 0;
                    window.focused = false;
                }
                None => {
                    self.window = Some(Window {
                        text: String::new(),
                        frames: 0,
                        focused: false,
                    });
                }
            }
        }
        if !enabled {
            self.window = None;
        }
        let wanted = if enabled {
            Shortcut::parse(shortcut).ok()
        } else {
            None
        };
        if wanted == self.registered {
            return None;
        }
        // Solta o que estava antes: o Windows só aceita a combinação nova depois disso.
        self.hotkey = None;
        self.registered = None;
        let Some(wanted) = wanted else {
            self.failed = None;
            self.warning = None;
            return None;
        };
        if self.failed == Some(wanted) {
            return None;
        }
        self.failed = None;
        self.warning = None;
        // Nos testes o atalho de verdade não é registrado.
        #[cfg(test)]
        {
            let _ = ctx;
            self.registered = Some(wanted);
            None
        }
        #[cfg(not(test))]
        {
            use rustidian::quick_capture_win::{self, RegisterError};
            let (sender, ctx) = (self.sender.clone(), ctx.clone());
            let notify = move || {
                let _ = sender.send(());
                ctx.request_repaint();
            };
            match quick_capture_win::register(&wanted, notify) {
                Ok(hotkey) => {
                    self.hotkey = Some(hotkey);
                    self.registered = Some(wanted);
                    None
                }
                Err(error) => {
                    self.failed = Some(wanted);
                    let message = match error {
                        RegisterError::InUse => t(
                            "The shortcut {} is already used by another program; choose another in Settings",
                        )
                        .replace("{}", &wanted.text()),
                        RegisterError::Failed(why) => format!(
                            "{} ({why})",
                            t("Could not register the quick capture shortcut")
                        ),
                    };
                    self.warning = Some(message.clone());
                    Some(message)
                }
            }
        }
    }

    /// Desenha a janelinha, se estiver aberta. `destination` diz onde o texto vai parar.
    /// Devolve à janela o texto que não pôde ser gravado.
    pub fn keep(&mut self, text: String) {
        if let Some(window) = &mut self.window {
            window.text = text;
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, destination: &str) -> Option<Outcome> {
        let window = self.window.as_mut()?;
        let id = ViewportId::from_hash_of("quick-capture");
        let mut builder = ViewportBuilder::default()
            .with_title(t("Quick capture"))
            .with_inner_size(SIZE)
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(true)
            .with_always_on_top();
        // No centro da tela, quando o sistema diz o tamanho dela.
        if let Some(monitor) = ctx.input(|input| input.viewport().monitor_size)
            && monitor.x > SIZE.x
            && monitor.y > SIZE.y
        {
            builder = builder.with_position(((monitor - SIZE) / 2.0).to_pos2());
        }
        let mut outcome = None;
        let mut rect = None;
        ctx.show_viewport_immediate(id, builder, |ui, class| {
            let native = class != ViewportClass::EmbeddedWindow;
            if native && ui.input(|input| input.viewport().close_requested()) {
                outcome = Some(Outcome::Cancel);
                return;
            }
            if native && window.frames < 3 {
                ui.ctx().send_viewport_cmd_to(id, ViewportCommand::Focus);
            }
            window.frames = window.frames.saturating_add(1);
            let (result, used) = contents(ui, window, destination, native);
            outcome = result;
            rect = Some(used);
        });
        if let Some(rect) = rect {
            self.window_rect = Some(rect);
            crate::ui_probe::record(ctx, "quick-capture", rect);
        }
        outcome
    }
}

/// O que há dentro da janelinha. `native`: a janela é de verdade (sem moldura de janela do egui),
/// então o fundo e a borda são desenhados aqui.
fn contents(
    ui: &mut egui::Ui,
    window: &mut Window,
    destination: &str,
    native: bool,
) -> (Option<Outcome>, egui::Rect) {
    let mut result = None;
    let mut body = |ui: &mut egui::Ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("Quick capture")).strong());
            ui.label(RichText::new(destination).size(12.0).weak());
        });
        ui.add_space(space::S);
        // Enter grava; Shift+Enter fica para o campo, que quebra a linha. O Enter é tirado da
        // fila antes do campo, senão ele também entraria no texto como uma quebra.
        let submit = ui.input_mut(|input| {
            let before = input.events.len();
            input.events.retain(|event| {
                !matches!(
                    event,
                    egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. }
                        if !modifiers.shift
                )
            });
            input.events.len() != before
        });
        let cancel = ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape));
        let response = ui.add(
            egui::TextEdit::multiline(&mut window.text)
                .id(Capture::field_id())
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .hint_text(t("Write a note")),
        );
        if !window.focused {
            response.request_focus();
            window.focused = response.has_focus();
        }
        ui.add_space(space::XS);
        ui.label(
            RichText::new(t("Enter saves · Shift+Enter new line · Esc cancels"))
                .size(12.0)
                .weak(),
        );
        if cancel {
            result = Some(Outcome::Cancel);
        } else if submit {
            result = Some(Outcome::Save(std::mem::take(&mut window.text)));
        }
    };
    if native {
        let frame = egui::Frame::new()
            .fill(ui.visuals().window_fill)
            .stroke(ui.visuals().window_stroke)
            .inner_margin(space::margin(space::L, space::M));
        let rect = egui::CentralPanel::default()
            .frame(frame)
            .show(ui, |ui| {
                body(ui);
                ui.min_rect()
            })
            .inner;
        (result, rect)
    } else {
        body(ui);
        (result, ui.min_rect())
    }
}
