//! As janelas da edição: o link de um elemento e a biblioteca de formas.

use super::*;
use crate::excalidraw::biblioteca::{self, Item};

/// O campo "Adicionar link…" aberto.
#[derive(Debug, Clone)]
pub(super) struct CampoDeLink {
    id: String,
    texto: String,
    /// Os quadros em que o campo ainda pede o foco (o primeiro da janela é invisível).
    focar: u8,
}

/// A biblioteca aberta, para escolher um item ou para guardar a seleção.
#[derive(Debug, Clone)]
pub(super) struct Biblioteca {
    guardar: bool,
    nome: String,
    /// Lidos do arquivo quando a janela aparece.
    itens: Option<Vec<Item>>,
    focar: u8,
}

impl Biblioteca {
    pub(super) fn abrir() -> Biblioteca {
        Biblioteca {
            guardar: false,
            nome: String::new(),
            itens: None,
            focar: 2,
        }
    }

    pub(super) fn guardar() -> Biblioteca {
        Biblioteca {
            guardar: true,
            ..Biblioteca::abrir()
        }
    }
}

impl CampoDeLink {
    pub(super) fn novo(cena: &Cena, id: &str) -> Option<CampoDeLink> {
        let e = cena.elemento(id)?;
        Some(CampoDeLink {
            id: id.to_owned(),
            texto: e.geo.link.clone().unwrap_or_default(),
            focar: 2,
        })
    }
}

/// O campo de uma linha de uma janela: pede o foco ao abrir; `true` se confirmaram com Enter.
fn linha(ui: &mut egui::Ui, texto: &mut String, dica: &str, focar: &mut u8) -> bool {
    let campo = ui.add(
        egui::TextEdit::singleline(texto)
            .hint_text(dica)
            .desired_width(f32::INFINITY),
    );
    if *focar > 0 {
        *focar -= 1;
        campo.request_focus();
    }
    campo.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

impl Edicao {
    pub(in crate::excalidraw) fn janelas(
        &mut self,
        ctx: &egui::Context,
        centro: Ponto,
        base: &Base,
    ) {
        self.janela_do_link(ctx, base);
        self.janela_da_biblioteca(ctx, centro, base);
    }

    fn fechar_janela(&mut self, ctx: &egui::Context) {
        self.focar = true;
        ctx.request_repaint();
    }

    fn janela_do_link(&mut self, ctx: &egui::Context, base: &Base) {
        let Some(campo) = self.link.as_mut() else {
            return;
        };
        let mut confirmar = false;
        let mut fechar = false;
        let id_da_janela = Id::unique(("excalidraw-link", base.aba));
        let modal = egui::Modal::new(id_da_janela).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.strong(t("Element link"));
            confirmar = linha(
                ui,
                &mut campo.texto,
                t("Note or web address"),
                &mut campo.focar,
            );
            ui.horizontal(|ui| {
                confirmar |= ui.button(t("Save")).clicked();
                fechar = ui.button(t("Cancel")).clicked();
            });
        });
        if confirmar {
            let Some(CampoDeLink { id, texto, .. }) = self.link.take() else {
                return;
            };
            let texto = texto.trim().to_owned();
            let mut ficou = id.clone();
            if self.aplicar(base.fonte, |cena| {
                if texto.is_empty() {
                    cena.definir_link(&id, None)
                } else {
                    ficou = cena.dar_link(&id, &texto)?;
                    Ok(())
                }
            }) {
                self.selecao = vec![ficou];
                self.concluir();
            }
            self.fechar_janela(ctx);
        } else if fechar || modal.should_close() {
            self.link = None;
            self.fechar_janela(ctx);
        }
    }

    fn janela_da_biblioteca(&mut self, ctx: &egui::Context, centro: Ponto, base: &Base) {
        let Some(janela) = self.biblioteca.as_mut() else {
            return;
        };
        let Some(vault) = base.vault else {
            self.biblioteca = None;
            return;
        };
        let arquivo = biblioteca::caminho(&vault.root);
        if janela.itens.is_none() {
            match biblioteca::ler(&arquivo) {
                Ok(itens) => {
                    janela.nome = format!("Item {}", itens.len() + 1);
                    janela.itens = Some(itens);
                }
                Err(erro) => {
                    self.erro = Some(erro);
                    self.biblioteca = None;
                    ctx.request_repaint();
                    return;
                }
            }
        }
        let mut confirmar = false;
        let mut escolhido = None;
        let mut fechar = false;
        let id_da_janela = Id::unique(("excalidraw-biblioteca", base.aba));
        let modal = egui::Modal::new(id_da_janela).show(ctx, |ui| {
            ui.set_width(320.0);
            if janela.guardar {
                ui.strong(t("Save to library…"));
                confirmar = linha(ui, &mut janela.nome, t("Item name"), &mut janela.focar);
            } else {
                ui.strong(t("Library"));
                let itens = janela.itens.as_deref().unwrap_or_default();
                if itens.is_empty() {
                    ui.weak(t("The library is empty"));
                }
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(ui, |ui| {
                        for (n, item) in itens.iter().enumerate() {
                            if ui.button(&item.nome).clicked() {
                                escolhido = Some(n);
                            }
                        }
                    });
            }
            ui.horizontal(|ui| {
                if janela.guardar {
                    confirmar |= ui.button(t("Save")).clicked();
                }
                fechar = ui.button(t("Cancel")).clicked();
            });
        });
        if confirmar {
            let nome = janela.nome.trim().to_owned();
            let elementos = biblioteca::preparar(self.cena(base.lido), &self.selecao);
            self.biblioteca = None;
            if elementos.is_empty() {
                self.erro = Some(t("Images cannot go into the library").to_owned());
            } else {
                match biblioteca::acrescentar(&arquivo, &nome, elementos) {
                    Ok(()) => self.aviso = Some(t("Saved to the library").to_owned()),
                    Err(erro) => self.erro = Some(erro),
                }
            }
            self.fechar_janela(ctx);
        } else if let Some(n) = escolhido {
            let item = janela
                .itens
                .as_ref()
                .and_then(|itens| itens.get(n))
                .cloned();
            self.biblioteca = None;
            if let Some(item) = item {
                self.por_item(&item, centro, base.fonte);
            }
            self.fechar_janela(ctx);
        } else if fechar || modal.should_close() {
            self.biblioteca = None;
            self.fechar_janela(ctx);
        }
    }

    /// Põe um item no meio da vista, com ids novos, e o deixa selecionado.
    fn por_item(&mut self, item: &Item, centro: Ponto, fonte: &str) {
        let mut total: Option<Caixa> = None;
        for bruto in &item.elementos {
            let c = envoltoria(&Geometria::de_bruto(bruto));
            match &mut total {
                Some(total) => total.unir(c),
                None => total = Some(c),
            }
        }
        let Some(total) = total else {
            return;
        };
        let dx = centro[0] - (total.x0 + total.x1) / 2.0;
        let dy = centro[1] - (total.y0 + total.y1) / 2.0;
        let mut novos = Vec::new();
        if self.aplicar(fonte, |cena| {
            novos = cena.inserir_copias(&item.elementos, dx, dy)?;
            Ok(())
        }) {
            let cena = self.cena.as_ref().map(CenaEditavel::cena);
            novos.retain(|id| {
                cena.is_some_and(|c| c.elemento(id).is_some_and(|e| selecionavel(c, e)))
            });
            self.selecao = novos;
            self.ferramenta = Ferramenta::Selecao;
            self.concluir();
        }
    }
}
