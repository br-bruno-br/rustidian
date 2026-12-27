//! A busca de texto dentro do desenho (Ctrl+F com o foco nele): acha nos textos, destaca e leva
//! a vista até o achado. Enter vai ao próximo, Shift+Enter ao anterior, Esc fecha.

use super::cena::{Cena, Tipo};
use super::desenho::{self, Ponto};
use crate::i18n::t;
use eframe::egui::{self, EventFilter, Id, Key, Rect, Vec2};

#[derive(Debug, Clone, Default)]
pub(super) struct Busca {
    pub termo: String,
    pub atual: usize,
    /// Os quadros em que o campo ainda pede o foco (o primeiro da caixa é invisível).
    pub focar: u8,
    /// O termo do último achado a que a vista foi.
    visto: String,
    /// A vista precisa ir ao achado atual.
    pub centralizar: bool,
    pub total: usize,
}

/// O que o campo pediu neste quadro.
pub(super) enum Pedido {
    Nada,
    Fechar,
}

/// Os cantos de cada texto que tem o termo, de cima para baixo e da esquerda para a direita.
pub(super) fn achados(cena: &Cena, termo: &str) -> Vec<[Ponto; 4]> {
    let termo = termo.to_lowercase();
    if termo.is_empty() {
        return Vec::new();
    }
    let mut saida: Vec<[Ponto; 4]> = cena
        .vivos()
        .filter(|e| e.geo.tipo == Tipo::Texto)
        .filter(|e| {
            let g = &e.geo;
            // O original não tem as quebras da caixa; o cru tem a marcação dos links.
            let escritos = [
                g.texto_original.as_deref(),
                cena.textos_md.get(&e.id).map(String::as_str),
                Some(g.texto.as_str()),
            ];
            escritos
                .into_iter()
                .flatten()
                .any(|texto| texto.to_lowercase().contains(&termo))
        })
        .map(|e| {
            let g = &e.geo;
            let centro = [g.x + g.largura / 2.0, g.y + g.altura / 2.0];
            [
                [g.x, g.y],
                [g.x + g.largura, g.y],
                [g.x + g.largura, g.y + g.altura],
                [g.x, g.y + g.altura],
            ]
            .map(|p| desenho::girar(p, centro, g.angulo))
        })
        .collect();
    saida.sort_by(|a, b| {
        a[0][1]
            .total_cmp(&b[0][1])
            .then(a[0][0].total_cmp(&b[0][0]))
    });
    saida
}

impl Busca {
    pub(super) fn nova() -> Busca {
        Busca {
            focar: 2,
            ..Busca::default()
        }
    }

    /// Acerta o achado atual quando o termo ou o número de achados muda.
    pub(super) fn contar(&mut self, total: usize) {
        self.total = total;
        if self.termo != self.visto {
            self.visto.clone_from(&self.termo);
            self.atual = 0;
            self.centralizar = total > 0;
        }
        self.atual = self.atual.min(total.saturating_sub(1));
    }

    fn andar(&mut self, passo: isize) {
        if self.total > 0 {
            let total = self.total as isize;
            self.atual = (self.atual as isize + passo).rem_euclid(total) as usize;
            self.centralizar = true;
        }
    }

    /// O campo no canto de cima à esquerda do desenho.
    pub(super) fn campo(&mut self, ui: &egui::Ui, id: Id, area: Rect) -> Pedido {
        let mut pedido = Pedido::Nada;
        let mut passo = 0;
        // Enter e Esc são tirados antes, para o campo não perder o foco.
        if ui.memory(|m| m.has_focus(id)) {
            ui.input_mut(|input| {
                input.events.retain(|evento| match evento {
                    egui::Event::Key {
                        key: Key::Enter,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        passo += if modifiers.shift { -1 } else { 1 };
                        false
                    }
                    egui::Event::Key {
                        key: Key::Escape,
                        pressed: true,
                        ..
                    } => {
                        pedido = Pedido::Fechar;
                        false
                    }
                    _ => true,
                });
            });
        }
        egui::Area::new(id.with("caixa"))
            .order(egui::Order::Middle)
            .fixed_pos(area.left_top() + Vec2::splat(8.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let campo = ui.add(
                            egui::TextEdit::singleline(&mut self.termo)
                                .id(id)
                                .hint_text(t("Find in drawing"))
                                .desired_width(160.0),
                        );
                        if self.focar > 0 {
                            self.focar -= 1;
                            campo.request_focus();
                        }
                        ui.memory_mut(|m| {
                            m.set_focus_lock_filter(
                                id,
                                EventFilter {
                                    horizontal_arrows: true,
                                    vertical_arrows: true,
                                    escape: true,
                                    ..Default::default()
                                },
                            );
                        });
                        if self.total > 0 {
                            ui.label(format!("{}/{}", self.atual + 1, self.total));
                        } else if !self.termo.is_empty() {
                            ui.weak(t("No matches"));
                        }
                        if ui.button("↑").on_hover_text(t("Previous match")).clicked() {
                            passo -= 1;
                        }
                        if ui.button("↓").on_hover_text(t("Next match")).clicked() {
                            passo += 1;
                        }
                        if ui.button("✕").on_hover_text(t("Close search")).clicked() {
                            pedido = Pedido::Fechar;
                        }
                    });
                });
            });
        if passo != 0 {
            self.andar(passo);
        }
        pedido
    }
}
