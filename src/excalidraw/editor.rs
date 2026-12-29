//! A edição do desenho na tela (fatias G4b e G4c do `docs/bruno/PLANO-U27B.md`): ferramentas,
//! seleção, gestos, teclado, texto e imagem. Quem muda o arquivo é a `CenaEditavel`; aqui só se
//! decide o que ela faz, e **só se grava no fim do gesto** (`pendente`), nunca no meio do arrasto.
//!
//! Durante um arrasto, cada quadro desfaz o passo aberto (`cancelar_passo`) e aplica de novo a
//! partir do começo do gesto: nada acumula erro, e o Esc é só mais um `cancelar_passo`.

use super::cena::{
    Alinhamento, AlinhamentoVertical, Cena, Elemento, EstiloTraco, Geometria, Preenchimento, Tipo,
};
use super::desenho::{self, Caixa, Ponto};
use super::escrita::{CaixaNova, CenaEditavel, ErroEscrita, TextoMedido, texto_novo};
use super::icones::{self, Icone};
use super::secoes::ArquivoEmbutido;
use super::vista::Camera;
use super::{ModoTexto, ligacoes};
use crate::{i18n::t, vault::Vault};
use eframe::egui::{
    self, Color32, CursorIcon, EventFilter, FontId, Id, Key, Modifiers, Pos2, Rect, Shape, Stroke,
    Vec2,
};
use janelas::{Biblioteca, CampoDeLink};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::path::{Path, PathBuf};

mod estilo;
mod janelas;

/// Quanto o ponteiro anda (pontos da tela) para o aperto virar arrasto.
const LIMIAR: f32 = 3.0;
/// Meio lado de uma alça, na tela.
const ALCA: f32 = 4.0;
/// A folga para acertar uma alça, na tela.
const FOLGA_DA_ALCA: f32 = 8.0;
/// A distância da alça de rotação ao topo da seleção, na tela.
const DISTANCIA_DO_GIRO: f32 = 24.0;
/// A folga para acertar um traço, na tela.
const FOLGA_DO_TRACO: f64 = 6.0;
/// A folga do texto preso dentro da forma, em unidades do desenho.
const FOLGA_DO_TEXTO: f64 = 5.0;
/// O maior lado de uma imagem recém-posta, em unidades do desenho.
const MAIOR_IMAGEM: f64 = 400.0;
/// A que distância de uma forma a ponta de uma seta nova se prende, em unidades do desenho.
const FOLGA_DA_LIGACAO: f64 = 8.0;
/// Até onde o `gap` de uma ligação que já existe a mantém.
const TETO_DA_LIGACAO: f64 = 32.0;
/// Quantas imagens a lista mostra de uma vez.
const IMAGENS_NA_LISTA: usize = 200;

/// A ferramenta escolhida na barra.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Ferramenta {
    #[default]
    Selecao,
    /// Seleção livre: o que o laço cercar.
    Laco,
    Retangulo,
    Elipse,
    Losango,
    Linha,
    Seta,
    Texto,
    Lapis,
}

/// Ferramenta, nome na barra, tecla (só com o foco no desenho) e nome para o teste de tela.
const FERRAMENTAS: [(Ferramenta, &str, Key, &str, Icone); 9] = [
    (
        Ferramenta::Selecao,
        "Select",
        Key::V,
        "desenho-selecao",
        Icone::Selecao,
    ),
    (
        Ferramenta::Laco,
        "Lasso",
        Key::Q,
        "desenho-laco",
        Icone::Laco,
    ),
    (
        Ferramenta::Retangulo,
        "Rectangle",
        Key::R,
        "desenho-retangulo",
        Icone::Retangulo,
    ),
    (
        Ferramenta::Elipse,
        "Ellipse",
        Key::O,
        "desenho-elipse",
        Icone::Elipse,
    ),
    (
        Ferramenta::Losango,
        "Diamond",
        Key::D,
        "desenho-losango",
        Icone::Losango,
    ),
    (
        Ferramenta::Linha,
        "Line",
        Key::L,
        "desenho-linha",
        Icone::Linha,
    ),
    (
        Ferramenta::Seta,
        "Arrow",
        Key::A,
        "desenho-seta",
        Icone::Seta,
    ),
    (
        Ferramenta::Texto,
        "Text",
        Key::T,
        "desenho-texto",
        Icone::Texto,
    ),
    (
        Ferramenta::Lapis,
        "Pencil",
        Key::P,
        "desenho-lapis",
        Icone::Lapis,
    ),
];

#[derive(Debug, Clone, Copy)]
enum Lado {
    Esquerda,
    Centro,
    Direita,
    Topo,
    Meio,
    Base,
}

/// Um comando sobre a seleção, do teclado, do menu "Ações" ou do botão direito.
#[derive(Debug, Clone, Copy)]
enum Acao {
    Desfazer,
    Refazer,
    Tudo,
    Duplicar,
    Apagar,
    Agrupar,
    Desagrupar,
    Frente,
    Tras,
    Espelhar { horizontal: bool },
    Alinhar(Lado),
    Distribuir { horizontal: bool },
    Empurrar(f64, f64),
    EditarTexto,
    PorLink,
    TirarLink,
    GuardarNaBiblioteca,
}

/// A caixa de um elemento (ou da seleção), com a rotação em torno do centro.
#[derive(Debug, Clone, Copy)]
struct Quadro {
    centro: Ponto,
    largura: f64,
    altura: f64,
    angulo: f64,
}

impl Quadro {
    fn de_caixa(c: Caixa) -> Quadro {
        Quadro {
            centro: [(c.x0 + c.x1) / 2.0, (c.y0 + c.y1) / 2.0],
            largura: c.largura(),
            altura: c.altura(),
            angulo: 0.0,
        }
    }

    /// O ponto `(fx, fy)` da caixa (de -1 a 1 em cada eixo), já girado.
    fn ponto(&self, fx: f64, fy: f64) -> Ponto {
        desenho::girar(
            [
                self.centro[0] + fx * self.largura / 2.0,
                self.centro[1] + fy * self.altura / 2.0,
            ],
            self.centro,
            self.angulo,
        )
    }
}

#[derive(Debug, Clone)]
enum Gesto {
    Mover {
        de: Ponto,
        tela: Pos2,
        ids: Vec<String>,
        /// O elemento apertado, para o clique sem arrasto ficar só com ele.
        alvo: Option<String>,
        arrastou: bool,
    },
    Escalar {
        alca: (i8, i8),
        quadro: Quadro,
        ids: Vec<String>,
        tela: Pos2,
        /// Da posição apertada até o centro da alça: pegar fora do centro não muda o tamanho.
        pega: Ponto,
        arrastou: bool,
    },
    Girar {
        centro: Ponto,
        de: f64,
        ids: Vec<String>,
        tela: Pos2,
        pega: Ponto,
        arrastou: bool,
    },
    Laco {
        de: Ponto,
        ate: Ponto,
        antes: Vec<String>,
    },
    Criar {
        de: Ponto,
        ate: Ponto,
        tela: Pos2,
        arrastou: bool,
    },
    Riscar {
        pontos: Vec<Ponto>,
    },
    LacoLivre {
        pontos: Vec<Ponto>,
        antes: Vec<String>,
    },
    /// Um ponto de uma linha ou seta sendo puxado.
    Ponto {
        id: String,
        indice: usize,
        tela: Pos2,
        pega: Ponto,
        arrastou: bool,
    },
    /// Um trecho de seta de cotovelo sendo levado para o lado.
    Trecho {
        id: String,
        /// O ponto em que o trecho acaba.
        indice: usize,
        deitado: bool,
        tela: Pos2,
        pega: f64,
        arrastou: bool,
    },
    Texto {
        em: Ponto,
    },
}

/// O campo de texto aberto sobre o desenho.
#[derive(Debug, Clone)]
struct CampoDeTexto {
    /// `None` para um texto novo.
    id: Option<String>,
    /// A forma (ou linha) em que o texto novo fica preso.
    forma: Option<String>,
    /// O ponto do desenho que o alinhamento deixa parado (o canto, o meio ou a direita do texto).
    em: Ponto,
    texto: String,
    antes: String,
    tamanho: f64,
    /// A largura em que o texto quebra (o texto preso numa forma).
    largura: Option<f64>,
    letra: Letra,
    /// Os quadros em que o campo ainda pede o foco.
    focar: u8,
}

/// Como o texto do campo é pintado: igual ao do desenho.
#[derive(Debug, Clone)]
struct Letra {
    mono: bool,
    altura_linha: f64,
    horizontal: Alinhamento,
    vertical: AlinhamentoVertical,
    cor: String,
}

impl Letra {
    fn nova(horizontal: Alinhamento, vertical: AlinhamentoVertical) -> Letra {
        Letra {
            mono: false,
            altura_linha: 1.25,
            horizontal,
            vertical,
            cor: "#1e1e1e".to_owned(),
        }
    }
}

/// A lista de imagens do cofre aberta.
#[derive(Debug, Clone)]
struct Imagens {
    busca: String,
    focar: bool,
}

/// O que a edição guarda de uma aba de desenho.
#[derive(Default)]
pub(super) struct Edicao {
    /// Criada na primeira mudança: abrir um desenho não custa nada a mais.
    pub(super) cena: Option<CenaEditavel>,
    pub(super) ferramenta: Ferramenta,
    pub(super) selecao: Vec<String>,
    gesto: Option<Gesto>,
    campo: Option<CampoDeTexto>,
    imagens: Option<Imagens>,
    link: Option<CampoDeLink>,
    biblioteca: Option<Biblioteca>,
    /// O que se digita nos campos de cor do painel (traço e fundo).
    cores: [Option<estilo::CorDigitada>; 2],
    /// O grupo em que se entrou com o duplo clique: dentro dele o clique pega um elemento só.
    pub(super) dentro: Option<String>,
    pub(super) aviso: Option<String>,
    acao: Option<Acao>,
    /// Devolver o foco ao desenho (depois da barra, do menu, do campo de texto).
    focar: bool,
    /// A tela em que se está mexendo: a mesma aba pode aparecer nos dois painéis.
    painel: Option<Id>,
    /// Há um passo concluído para gravar.
    pub(super) pendente: bool,
    pub(super) erro: Option<String>,
    /// Só os testes ligam: a gravação do campo é recusada, como num arquivo que não se escreve.
    pub(super) recusar_nos_testes: bool,
}

/// O que a edição precisa saber do desenho aberto.
pub(super) struct Base<'a> {
    pub lido: &'a Cena,
    /// O texto do documento de onde a cena saiu.
    pub fonte: &'a str,
    pub vault: Option<&'a Vault>,
    pub aba: u64,
}

impl Edicao {
    /// O que passa para a leitura nova quando o arquivo muda por fora.
    pub(super) fn herdar(&mut self, antiga: &Edicao) {
        self.recusar_nos_testes = antiga.recusar_nos_testes;
        self.ferramenta = antiga.ferramenta;
        self.selecao.clone_from(&antiga.selecao);
        // O que está sendo digitado continua no campo.
        self.campo.clone_from(&antiga.campo);
        self.cores.clone_from(&antiga.cores);
        self.painel = antiga.painel;
    }

    /// Há um gesto ou um campo de texto aberto.
    pub(super) fn aberto(&self) -> bool {
        self.gesto.is_some() || self.campo.is_some()
    }

    pub(super) fn campo_aberto(&self) -> bool {
        self.campo.is_some()
    }

    /// O campo tem texto escrito que ainda não entrou no desenho.
    pub(super) fn texto_pendente(&self) -> bool {
        self.campo.as_ref().is_some_and(|c| c.texto != c.antes)
    }

    /// O que está escrito no campo aberto.
    pub(super) fn texto_do_campo(&self) -> Option<&str> {
        self.campo.as_ref().map(|c| c.texto.as_str())
    }

    /// O campo volta a pedir o foco (mudou de lugar na tela).
    pub(super) fn focar_campo(&mut self) {
        if let Some(campo) = self.campo.as_mut() {
            campo.focar = 2;
        }
    }

    /// Fecha o campo sem gravar: quem usa escolheu descartar.
    pub(super) fn largar_campo(&mut self) {
        self.campo = None;
    }

    /// O elemento cujo texto está no campo: a tela não o pinta por baixo.
    pub(super) fn editando(&self) -> Option<&str> {
        self.campo.as_ref()?.id.as_deref()
    }

    /// Confirma o campo de texto. `fora_da_tela`: a tela não vai mais fechar o gesto, que é
    /// cancelado.
    pub(super) fn encerrar(&mut self, ctx: &egui::Context, fonte: &str, fora_da_tela: bool) {
        if fora_da_tela {
            self.gesto = None;
            if let Some(cena) = self.cena.as_mut() {
                cena.cancelar_passo();
            }
            self.imagens = None;
            self.painel = None;
        }
        if self.campo.is_some() {
            self.confirmar_texto(ctx, fonte);
        }
    }

    /// A cena a pintar: a editada, se já há uma.
    pub(super) fn cena<'a>(&'a self, lido: &'a Cena) -> &'a Cena {
        self.cena.as_ref().map_or(lido, CenaEditavel::cena)
    }

    /// O gesto, o campo de texto e a lista de imagens são de uma tela só.
    pub(super) fn dono(&self, tela: Id) -> bool {
        self.painel == Some(tela)
    }

    pub(super) fn revisao(&self) -> u64 {
        self.cena.as_ref().map_or(0, |c| c.cena().revisao)
    }

    fn garantir(&mut self, fonte: &str) -> Option<&mut CenaEditavel> {
        if self.cena.is_none() {
            match CenaEditavel::ler(fonte) {
                Ok(cena) => self.cena = Some(cena),
                Err(erro) => self.erro = Some(erro.to_string()),
            }
        }
        self.cena.as_mut()
    }

    fn concluir(&mut self) {
        if let Some(cena) = self.cena.as_mut()
            && cena.concluir_passo()
        {
            self.pendente = true;
        }
    }

    /// Roda uma mudança; se ela falhar, o passo aberto é abandonado.
    fn aplicar(
        &mut self,
        fonte: &str,
        mudanca: impl FnOnce(&mut CenaEditavel) -> Result<(), ErroEscrita>,
    ) -> bool {
        let Some(cena) = self.garantir(fonte) else {
            return false;
        };
        match mudanca(cena) {
            Ok(()) => true,
            Err(erro) => {
                cena.cancelar_passo();
                self.erro = Some(erro.to_string());
                false
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Barra
    // -----------------------------------------------------------------------------------------

    /// Os botões de editar, dentro da linha da barra.
    pub(super) fn barra(
        &mut self,
        ui: &mut egui::Ui,
        puro: bool,
        marcas: &mut Vec<(&'static str, Rect)>,
    ) {
        for (ferramenta, nome, tecla, marca, icone) in FERRAMENTAS {
            let marcada = self.ferramenta == ferramenta;
            let botao =
                icones::botao(ui, icone, t(nome), marcada, true).on_hover_text(tecla.name());
            marcas.push((marca, botao.rect));
            if botao.clicked() {
                self.ferramenta = ferramenta;
                self.focar = true;
            }
        }
        // Um `.excalidraw` puro não tem a seção das imagens.
        let imagem = icones::botao(ui, Icone::Imagem, t("Image"), false, !puro);
        marcas.push(("desenho-imagem", imagem.rect));
        if imagem.clicked() && !puro {
            self.imagens = Some(Imagens {
                busca: String::new(),
                focar: true,
            });
        }
        let biblioteca = icones::botao(ui, Icone::Biblioteca, t("Library"), false, true);
        marcas.push(("desenho-biblioteca", biblioteca.rect));
        if biblioteca.clicked() {
            self.biblioteca = Some(Biblioteca::abrir());
        }
        let escolhidos = self.selecao.len();
        // A barra não tem a cena lida: sem edição ainda, o menu oferece tirar o link e não faz
        // nada se não há.
        let com_link = self
            .cena
            .as_ref()
            .is_none_or(|c| tem_link(c.cena(), &self.selecao));
        let acoes = ui.menu_button(t("Actions"), |ui| menu(ui, escolhidos, com_link));
        marcas.push(("desenho-acoes", acoes.response.rect));
        if let Some(Some(acao)) = acoes.inner {
            self.acao = Some(acao);
            self.focar = true;
        }
    }

    // -----------------------------------------------------------------------------------------
    // Um quadro: teclado, ponteiro e menu
    // -----------------------------------------------------------------------------------------

    pub(super) fn interagir(
        &mut self,
        ui: &mut egui::Ui,
        resposta: &egui::Response,
        camera: Camera,
        base: &Base,
        espaco: bool,
    ) {
        {
            let cena = self.cena.as_ref().map_or(base.lido, CenaEditavel::cena);
            self.selecao
                .retain(|id| cena.elemento(id).is_some_and(|e| !e.geo.apagado));
        }
        if std::mem::take(&mut self.focar) {
            resposta.request_focus();
        }
        let focado = ui.memory(|m| m.has_focus(resposta.id));
        if focado {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    resposta.id,
                    EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                        ..Default::default()
                    },
                );
            });
            if self.campo.is_none()
                && self.imagens.is_none()
                && self.link.is_none()
                && self.biblioteca.is_none()
            {
                self.teclado(ui, base);
            }
        }
        // Antes de o clique mudar a seleção, a cor digitada vale.
        if resposta.is_pointer_button_down_on() && ui.input(|i| i.pointer.any_pressed()) {
            self.confirmar_cores(ui.ctx(), base.fonte);
        }
        self.ponteiro(ui, resposta, camera, base, espaco);

        if resposta.secondary_clicked()
            && let Some(pos) = resposta.interact_pointer_pos()
        {
            resposta.request_focus();
            let cena = self.cena(base.lido);
            if let Some(alvo) = acertar(cena, camera.desenho(pos), tolerancia(camera))
                && !self.selecao.contains(&alvo)
            {
                self.selecao = do_grupo(cena, &alvo, self.dentro.as_deref());
            }
        }
        let escolhidos = self.selecao.len();
        let com_link = tem_link(self.cena(base.lido), &self.selecao);
        let mut escolha = None;
        resposta.context_menu(|ui| escolha = menu(ui, escolhidos, com_link));
        if escolha.is_some() {
            self.acao = escolha;
            resposta.request_focus();
        }
        if let Some(acao) = self.acao.take() {
            self.executar(acao, base);
        }
        self.cursor(ui, resposta, camera, base.lido, espaco);
    }

    fn teclado(&mut self, ui: &mut egui::Ui, base: &Base) {
        let mut acoes = Vec::new();
        let mut ferramenta = None;
        let ha_o_que_cancelar = self.gesto.is_some()
            || !self.selecao.is_empty()
            || self.ferramenta != Ferramenta::Selecao;
        let arrastando = self.gesto.is_some();
        let mut cancelar = false;
        ui.input_mut(|input| {
            if ha_o_que_cancelar && input.consume_key(Modifiers::NONE, Key::Escape) {
                cancelar = true;
            }
            if arrastando {
                return;
            }
            // O mais específico primeiro: `consume_key` ignora um Shift a mais.
            if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) {
                acoes.push(Acao::Refazer);
            }
            if input.consume_key(Modifiers::COMMAND, Key::Z) {
                acoes.push(Acao::Desfazer);
            }
            if input.consume_key(Modifiers::COMMAND, Key::Y) {
                acoes.push(Acao::Refazer);
            }
            if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::G) {
                acoes.push(Acao::Desagrupar);
            }
            if input.consume_key(Modifiers::COMMAND, Key::G) {
                acoes.push(Acao::Agrupar);
            }
            if input.consume_key(Modifiers::COMMAND, Key::D) {
                acoes.push(Acao::Duplicar);
            }
            if input.consume_key(Modifiers::COMMAND, Key::A) {
                acoes.push(Acao::Tudo);
            }
            if input.consume_key(Modifiers::NONE, Key::Delete)
                || input.consume_key(Modifiers::NONE, Key::Backspace)
            {
                acoes.push(Acao::Apagar);
            }
            for (tecla, x, y) in [
                (Key::ArrowLeft, -1.0, 0.0),
                (Key::ArrowRight, 1.0, 0.0),
                (Key::ArrowUp, 0.0, -1.0),
                (Key::ArrowDown, 0.0, 1.0),
            ] {
                if input.consume_key(Modifiers::SHIFT, tecla) {
                    acoes.push(Acao::Empurrar(x * 10.0, y * 10.0));
                }
                if input.consume_key(Modifiers::NONE, tecla) {
                    acoes.push(Acao::Empurrar(x, y));
                }
            }
            if input.consume_key(Modifiers::NONE, Key::Enter) {
                acoes.push(Acao::EditarTexto);
            }
            if !input.modifiers.alt {
                for (qual, _, tecla, _, _) in FERRAMENTAS {
                    if input.consume_key(Modifiers::NONE, tecla) {
                        ferramenta = Some(qual);
                    }
                }
            }
        });
        if cancelar {
            if self.gesto.take().is_some() {
                if let Some(cena) = self.cena.as_mut() {
                    cena.cancelar_passo();
                }
            } else if self.ferramenta != Ferramenta::Selecao {
                self.ferramenta = Ferramenta::Selecao;
            } else {
                self.selecao.clear();
                self.dentro = None;
            }
        }
        if let Some(ferramenta) = ferramenta {
            self.ferramenta = ferramenta;
        }
        for acao in acoes {
            self.executar(acao, base);
        }
    }

    fn ponteiro(
        &mut self,
        ui: &mut egui::Ui,
        resposta: &egui::Response,
        camera: Camera,
        base: &Base,
        espaco: bool,
    ) {
        let (apertou, segura, soltou, posicao, shift) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
                i.modifiers.shift,
            )
        });
        if self.painel.is_none() || (apertou && resposta.is_pointer_button_down_on()) {
            self.painel = Some(resposta.id);
        }
        // Com o campo de texto aberto, o primeiro clique fora só o confirma.
        if apertou && !espaco && resposta.is_pointer_button_down_on() && self.campo.is_none() {
            resposta.request_focus();
            if let Some(pos) = posicao {
                self.apertar(pos, camera, base, shift);
            }
        }
        if self.gesto.is_some() && self.dono(resposta.id) {
            if let Some(pos) = posicao {
                self.arrastar(ui.ctx(), pos, camera, base, shift);
            }
            if soltou || !segura {
                self.soltar(base, shift);
            }
        }
        if resposta.double_clicked()
            && !espaco
            && self.ferramenta == Ferramenta::Selecao
            && self.campo.is_none()
            && let Some(pos) = resposta.interact_pointer_pos()
        {
            let ponto = camera.desenho(pos);
            let cena = self.cena(base.lido);
            // Em cima de um ponto da linha selecionada (fora do rótulo), o duplo clique o tira.
            let no_ponto = ponto_em(cena, &self.selecao, camera, pos).filter(|(id, _)| {
                !texto_de(cena, id)
                    .and_then(|texto| cena.elemento(&texto))
                    .is_some_and(|texto| envoltoria(&texto.geo).contem(ponto))
            });
            if let Some((id, indice)) = no_ponto {
                self.tirar_ponto(&id, indice, base);
                return;
            }
            match acertar(cena, ponto, tolerancia(camera)) {
                Some(alvo) => self.duplo_clique(&alvo, ponto, camera, base),
                None => self.texto_novo_em(ponto),
            }
        }
    }

    /// Tira um ponto de uma linha ou seta (ficam pelo menos dois). A ponta que sai se solta.
    fn tirar_ponto(&mut self, id: &str, indice: usize, base: &Base) {
        let cena = self.cena(base.lido);
        let Some(e) = cena.elemento(id) else {
            return;
        };
        let mut pontos = desenho::pontos_absolutos(&e.geo);
        let n = pontos.len();
        if n <= 2 || indice >= n {
            return;
        }
        let seta = e.geo.tipo == Tipo::Seta;
        let fechado = !seta
            && (pontos[0][0] - pontos[n - 1][0]).abs() < 0.011
            && (pontos[0][1] - pontos[n - 1][1]).abs() < 0.011;
        if fechado && (indice == 0 || indice == n - 1) {
            // O ponto da emenda vale pelos dois: sai, e o seguinte passa a abrir e a fechar. Um
            // triângulo não tem o que ceder.
            if n <= 4 {
                return;
            }
            pontos.remove(n - 1);
            pontos.remove(0);
            pontos.push(pontos[0]);
        } else if fechado && n <= 4 {
            return;
        } else {
            pontos.remove(indice);
        }
        let id = id.to_owned();
        if self.aplicar(base.fonte, |cena| {
            if seta && (indice == 0 || indice == n - 1) {
                cena.ligar_ponta(&id, indice == 0, None)?;
            }
            cena.definir_pontos(&id, &pontos)?;
            cena.acompanhar(&[&id])
        }) {
            self.concluir();
        }
    }

    /// Num grupo, o duplo clique entra nele; numa linha ou seta, acrescenta um ponto (no rótulo,
    /// edita o texto); no resto, edita o texto.
    fn duplo_clique(&mut self, alvo: &str, ponto: Ponto, camera: Camera, base: &Base) {
        let cena = self.cena(base.lido);
        let dentro = self.dentro.as_deref();
        if self.selecao.len() > 1
            && let Some(grupo) = grupo_da_vez(cena, alvo, dentro)
        {
            self.selecao = do_grupo(cena, alvo, Some(&grupo));
            self.dentro = Some(grupo);
            return;
        }
        let no_rotulo = texto_de(cena, alvo)
            .and_then(|id| cena.elemento(&id))
            .is_some_and(|texto| envoltoria(&texto.geo).contem(ponto));
        let editavel = cena.elemento(alvo).filter(|e| pontos_editaveis(e));
        let Some(e) = editavel.filter(|_| !no_rotulo) else {
            self.editar_texto_de(alvo, base);
            return;
        };
        let pontos = desenho::pontos_absolutos(&e.geo);
        let perto = f64::from(FOLGA_DA_ALCA / camera.zoom);
        // Em cima de um ponto que já existe não nasce outro.
        if pontos
            .iter()
            .any(|p| (p[0] - ponto[0]).hypot(p[1] - ponto[1]) <= perto)
        {
            return;
        }
        let trecho = pontos
            .windows(2)
            .map(|par| ate_o_segmento(ponto, par[0], par[1]))
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let Some((n, _)) = trecho else {
            return;
        };
        let mut pontos = pontos;
        pontos.insert(n + 1, ponto);
        let id = alvo.to_owned();
        if self.aplicar(base.fonte, |cena| {
            cena.definir_pontos(&id, &pontos)?;
            cena.acompanhar(&[&id])
        }) {
            self.selecao = vec![id];
            self.concluir();
        }
    }

    fn apertar(&mut self, pos: Pos2, camera: Camera, base: &Base, shift: bool) {
        let ponto = camera.desenho(pos);
        match self.ferramenta {
            Ferramenta::Selecao => {}
            Ferramenta::Laco => {
                let antes = if shift {
                    self.selecao.clone()
                } else {
                    Vec::new()
                };
                self.selecao.clone_from(&antes);
                self.dentro = None;
                self.gesto = Some(Gesto::LacoLivre {
                    pontos: vec![ponto],
                    antes,
                });
                return;
            }
            Ferramenta::Lapis => {
                self.gesto = Some(Gesto::Riscar {
                    pontos: vec![ponto],
                });
                return;
            }
            Ferramenta::Texto => {
                self.gesto = Some(Gesto::Texto { em: ponto });
                return;
            }
            _ => {
                self.gesto = Some(Gesto::Criar {
                    de: ponto,
                    ate: ponto,
                    tela: pos,
                    arrastou: false,
                });
                return;
            }
        }
        let cena = self.cena.as_ref().map_or(base.lido, CenaEditavel::cena);
        if let Some((id, indice)) = ponto_em(cena, &self.selecao, camera, pos) {
            let pega = cena
                .elemento(&id)
                .and_then(|e| desenho::pontos_absolutos(&e.geo).get(indice).copied())
                .map_or([0.0; 2], |p| [p[0] - ponto[0], p[1] - ponto[1]]);
            self.gesto = Some(Gesto::Ponto {
                id,
                indice,
                pega,
                tela: pos,
                arrastou: false,
            });
            return;
        }
        if let Some((id, trecho)) = trecho_em(cena, &self.selecao, camera, pos) {
            let eixo = usize::from(trecho.deitado);
            self.gesto = Some(Gesto::Trecho {
                id,
                indice: trecho.indice,
                deitado: trecho.deitado,
                tela: pos,
                pega: trecho.meio[eixo] - ponto[eixo],
                arrastou: false,
            });
            return;
        }
        if let Some(quadro) = quadro_da_selecao(cena, &self.selecao)
            && let Some(alca) = alca_em(cena, &self.selecao, quadro, camera, pos)
        {
            let ids = self.selecao.clone();
            let pega = alcas(cena, &ids, quadro, camera)
                .into_iter()
                .find(|(qual, _)| *qual == alca)
                .map_or([0.0; 2], |(_, centro)| {
                    let centro = camera.desenho(centro);
                    [centro[0] - ponto[0], centro[1] - ponto[1]]
                });
            self.gesto = Some(match alca {
                Some(alca) => Gesto::Escalar {
                    alca,
                    quadro,
                    ids,
                    pega,
                    tela: pos,
                    arrastou: false,
                },
                None => Gesto::Girar {
                    centro: quadro.centro,
                    de: (ponto[1] - quadro.centro[1]).atan2(ponto[0] - quadro.centro[0]),
                    ids,
                    pega,
                    tela: pos,
                    arrastou: false,
                },
            });
            return;
        }
        let mover = |ids: Vec<String>, alvo: Option<String>| Gesto::Mover {
            de: ponto,
            tela: pos,
            ids,
            alvo,
            arrastou: false,
        };
        let apertado = acertar(cena, ponto, tolerancia(camera));
        // Fora do grupo em que se entrou, ele se fecha.
        if let Some(grupo) = &self.dentro
            && !apertado
                .as_deref()
                .and_then(|a| cena.elemento(a))
                .is_some_and(|e| e.geo.grupos.contains(grupo))
        {
            self.dentro = None;
        }
        match apertado {
            Some(alvo) => {
                let grupo = do_grupo(cena, &alvo, self.dentro.as_deref());
                if shift {
                    if self.selecao.contains(&alvo) {
                        self.selecao.retain(|id| !grupo.contains(id));
                        return;
                    }
                    self.selecao.extend(grupo);
                    self.gesto = Some(mover(self.selecao.clone(), None));
                } else {
                    if !self.selecao.contains(&alvo) {
                        self.selecao = grupo;
                    }
                    self.gesto = Some(mover(self.selecao.clone(), Some(alvo)));
                }
            }
            None => {
                let dentro = self.selecao.len() > 1
                    && uniao(cena, &self.selecao).is_some_and(|c| c.contem(ponto));
                if dentro && !shift {
                    self.gesto = Some(mover(self.selecao.clone(), None));
                } else {
                    let antes = if shift {
                        self.selecao.clone()
                    } else {
                        Vec::new()
                    };
                    self.selecao.clone_from(&antes);
                    self.gesto = Some(Gesto::Laco {
                        de: ponto,
                        ate: ponto,
                        antes,
                    });
                }
            }
        }
    }

    fn arrastar(
        &mut self,
        ctx: &egui::Context,
        pos: Pos2,
        camera: Camera,
        base: &Base,
        shift: bool,
    ) {
        let ponto = camera.desenho(pos);
        let Some(mut gesto) = self.gesto.take() else {
            return;
        };
        let mut certo = true;
        match &mut gesto {
            Gesto::Mover {
                de,
                tela,
                ids,
                arrastou,
                ..
            } => {
                *arrastou |= pos.distance(*tela) > LIMIAR;
                if *arrastou {
                    let (dx, dy) = (ponto[0] - de[0], ponto[1] - de[1]);
                    certo = self.aplicar(base.fonte, |cena| {
                        cena.cancelar_passo();
                        cena.mover(&refs(ids), dx, dy)?;
                        religar(cena, ids)
                    });
                }
            }
            Gesto::Escalar {
                alca,
                quadro,
                ids,
                tela,
                pega,
                arrastou,
            } => {
                *arrastou |= pos.distance(*tela) > LIMIAR;
                if *arrastou {
                    let ponto = [ponto[0] + pega[0], ponto[1] + pega[1]];
                    certo = self.aplicar(base.fonte, |cena| {
                        cena.cancelar_passo();
                        // De volta aonde se pegou: nada muda, nem um byte.
                        if pos == *tela {
                            return Ok(());
                        }
                        escalar(cena, ctx, ids, *quadro, *alca, ponto, shift)?;
                        religar(cena, ids)
                    });
                }
            }
            Gesto::Girar {
                centro,
                de,
                ids,
                tela,
                pega,
                arrastou,
            } => {
                *arrastou |= pos.distance(*tela) > LIMIAR;
                if *arrastou {
                    // Um só: o que vale é onde a alça está; vários: quanto o ponteiro andou.
                    let ponto = if ids.len() == 1 {
                        [ponto[0] + pega[0], ponto[1] + pega[1]]
                    } else {
                        ponto
                    };
                    certo = self.aplicar(base.fonte, |cena| {
                        cena.cancelar_passo();
                        if pos == *tela {
                            return Ok(());
                        }
                        girar(cena, ids, *centro, *de, ponto, shift)?;
                        religar(cena, ids)
                    });
                }
            }
            Gesto::Laco { de, ate, antes } => {
                *ate = ponto;
                let area = caixa_entre(*de, *ate);
                let cena = self.cena(base.lido);
                let ja: HashSet<&str> = antes.iter().map(String::as_str).collect();
                let mut escolhidos = antes.clone();
                for e in cena.elementos.iter().filter(|e| selecionavel(cena, e)) {
                    let c = envoltoria(&e.geo);
                    if area.contem([c.x0, c.y0])
                        && area.contem([c.x1, c.y1])
                        && !ja.contains(e.id.as_str())
                    {
                        escolhidos.push(e.id.clone());
                    }
                }
                self.selecao = escolhidos;
            }
            Gesto::Criar {
                de,
                ate,
                tela,
                arrastou,
            } => {
                *arrastou |= pos.distance(*tela) > LIMIAR;
                *ate = ponto;
                // Shift: lados iguais.
                let linha = matches!(self.ferramenta, Ferramenta::Linha | Ferramenta::Seta);
                if shift && !linha {
                    let (dx, dy) = (ponto[0] - de[0], ponto[1] - de[1]);
                    let lado = dx.abs().max(dy.abs());
                    *ate = [de[0] + lado.copysign(dx), de[1] + lado.copysign(dy)];
                }
            }
            Gesto::Riscar { pontos } => {
                let longe = pontos.last().is_none_or(|u| {
                    (u[0] - ponto[0]).hypot(u[1] - ponto[1]) * f64::from(camera.zoom) >= 1.0
                });
                if longe {
                    pontos.push(ponto);
                }
            }
            Gesto::Texto { .. } => {}
            Gesto::LacoLivre { pontos, antes } => {
                let longe = pontos.last().is_none_or(|u| {
                    (u[0] - ponto[0]).hypot(u[1] - ponto[1]) * f64::from(camera.zoom) >= 2.0
                });
                if longe {
                    pontos.push(ponto);
                }
                let cena = self.cena(base.lido);
                let ja: HashSet<&str> = antes.iter().map(String::as_str).collect();
                let mut escolhidos = antes.clone();
                for e in cena.elementos.iter().filter(|e| selecionavel(cena, e)) {
                    if cercado(pontos, &e.geo) && !ja.contains(e.id.as_str()) {
                        escolhidos.push(e.id.clone());
                    }
                }
                self.selecao = escolhidos;
            }
            Gesto::Ponto {
                id,
                indice,
                tela,
                pega,
                arrastou,
            } => {
                *arrastou |= pos.distance(*tela) > LIMIAR;
                if *arrastou {
                    let ponto = [ponto[0] + pega[0], ponto[1] + pega[1]];
                    certo = self.aplicar(base.fonte, |cena| {
                        cena.cancelar_passo();
                        if pos == *tela {
                            return Ok(());
                        }
                        puxar_ponto(cena, id, *indice, ponto)
                    });
                }
            }
            Gesto::Trecho {
                id,
                indice,
                deitado,
                tela,
                pega,
                arrastou,
            } => {
                *arrastou |= pos.distance(*tela) > LIMIAR;
                if *arrastou {
                    let valor = ponto[usize::from(*deitado)] + *pega;
                    certo = self.aplicar(base.fonte, |cena| {
                        cena.cancelar_passo();
                        if pos == *tela {
                            return Ok(());
                        }
                        cena.mover_trecho(id, *indice, valor)
                    });
                }
            }
        }
        if certo {
            self.gesto = Some(gesto);
        }
    }

    fn soltar(&mut self, base: &Base, shift: bool) {
        let Some(gesto) = self.gesto.take() else {
            return;
        };
        match gesto {
            Gesto::Mover { arrastou, alvo, .. } => {
                if arrastou {
                    self.concluir();
                } else if let Some(alvo) = alvo
                    && !shift
                {
                    let cena = self.cena(base.lido);
                    self.selecao = do_grupo(cena, &alvo, self.dentro.as_deref());
                }
            }
            Gesto::Escalar { arrastou, .. }
            | Gesto::Girar { arrastou, .. }
            | Gesto::Ponto { arrastou, .. }
            | Gesto::Trecho { arrastou, .. } => {
                if arrastou {
                    self.concluir();
                }
            }
            Gesto::Criar {
                de, ate, arrastou, ..
            } => {
                if arrastou && let Some(dados) = elemento_novo(self.ferramenta, de, ate) {
                    if self.ferramenta == Ferramenta::Seta {
                        self.inserir_seta(base, dados, de, ate);
                    } else {
                        self.inserir(base.fonte, dados);
                    }
                    self.ferramenta = Ferramenta::Selecao;
                }
            }
            // O lápis continua na mão depois do traço.
            Gesto::Riscar { pontos } => {
                if pontos.len() >= 2 {
                    self.inserir(base.fonte, traco_novo(&pontos));
                    self.selecao.clear();
                }
            }
            Gesto::Texto { em } => {
                self.ferramenta = Ferramenta::Selecao;
                self.texto_novo_em(em);
            }
            Gesto::Laco { .. } => self.completar_grupos(base.lido),
            // Depois do laço, a seleção: o que foi cercado já pode ser arrastado.
            Gesto::LacoLivre { .. } => {
                self.completar_grupos(base.lido);
                self.ferramenta = Ferramenta::Selecao;
            }
        }
    }

    /// Quem veio pela metade de um grupo traz o grupo inteiro.
    fn completar_grupos(&mut self, lido: &Cena) {
        let cena = self.cena(lido);
        let mut todos = Vec::new();
        let mut vistos = HashSet::new();
        for id in &self.selecao {
            // Quem já veio com um grupo não o procura de novo.
            if vistos.contains(id) {
                continue;
            }
            for outro in do_grupo(cena, id, self.dentro.as_deref()) {
                if vistos.insert(outro.clone()) {
                    todos.push(outro);
                }
            }
        }
        self.selecao = todos;
    }

    fn inserir(&mut self, fonte: &str, dados: Map<String, Value>) {
        let mut novo = None;
        if self.aplicar(fonte, |cena| {
            novo = Some(cena.inserir(dados)?);
            Ok(())
        }) {
            self.selecao = novo.into_iter().collect();
            self.concluir();
        }
    }

    /// Uma seta nova se prende nas formas em que as pontas caem.
    fn inserir_seta(&mut self, base: &Base, dados: Map<String, Value>, de: Ponto, ate: Ponto) {
        let cena = self.cena(base.lido);
        let (mut inicio, mut fim) = (forma_em(cena, de), forma_em(cena, ate));
        // As duas pontas na mesma forma: é um risco dentro dela.
        if inicio == fim {
            (inicio, fim) = (None, None);
        }
        let mut novo = None;
        if self.aplicar(base.fonte, |cena| {
            let id = cena.inserir(dados)?;
            if let Some(forma) = &inicio {
                cena.ligar_seta(&id, true, forma)?;
            }
            if let Some(forma) = &fim {
                cena.ligar_seta(&id, false, forma)?;
            }
            cena.acompanhar(&[&id])?;
            novo = Some(id);
            Ok(())
        }) {
            self.selecao = novo.into_iter().collect();
            self.concluir();
        }
    }

    fn executar(&mut self, acao: Acao, base: &Base) {
        let fonte = base.fonte;
        let ids = self.selecao.clone();
        match acao {
            Acao::Desfazer | Acao::Refazer => {
                // Sem cena editada ainda não há o que desfazer.
                if let Some(cena) = self.cena.as_mut() {
                    let andou = if matches!(acao, Acao::Desfazer) {
                        cena.desfazer()
                    } else {
                        cena.refazer()
                    };
                    self.pendente |= andou;
                }
                return;
            }
            Acao::Tudo => {
                let cena = self.cena(base.lido);
                self.selecao = cena
                    .elementos
                    .iter()
                    .filter(|e| selecionavel(cena, e))
                    .map(|e| e.id.clone())
                    .collect();
                return;
            }
            Acao::EditarTexto => {
                if let [id] = ids.as_slice() {
                    self.editar_texto_de(id, base);
                }
                return;
            }
            Acao::PorLink => {
                if let [id] = ids.as_slice() {
                    self.link = CampoDeLink::novo(self.cena(base.lido), id);
                }
                return;
            }
            Acao::GuardarNaBiblioteca => {
                if !ids.is_empty() {
                    self.biblioteca = Some(Biblioteca::guardar());
                }
                return;
            }
            _ => {}
        }
        if ids.is_empty() {
            return;
        }
        let feito = match acao {
            Acao::Apagar => {
                let feito = self.aplicar(fonte, |cena| cena.apagar(&refs(&ids)));
                if feito {
                    self.selecao.clear();
                }
                feito
            }
            Acao::Duplicar => {
                let mut novos = Vec::new();
                let feito = self.aplicar(fonte, |cena| {
                    novos = cena.duplicar(&refs(&ids), 10.0, 10.0)?;
                    Ok(())
                });
                if feito {
                    self.selecao = novos;
                }
                feito
            }
            Acao::Frente | Acao::Tras => {
                let frente = matches!(acao, Acao::Frente);
                self.aplicar(fonte, |cena| cena.reordenar(&refs(&ids), frente))
            }
            Acao::Espelhar { horizontal } => self.aplicar(fonte, |cena| {
                let Some(caixa) = uniao(cena.cena(), &ids) else {
                    return Ok(());
                };
                let centro = Quadro::de_caixa(caixa).centro;
                cena.espelhar(&refs(&ids), horizontal, centro[usize::from(!horizontal)])?;
                religar(cena, &ids)
            }),
            Acao::Alinhar(lado) => self.aplicar(fonte, |cena| {
                alinhar(cena, &ids, lado)?;
                religar(cena, &ids)
            }),
            Acao::Distribuir { horizontal } => self.aplicar(fonte, |cena| {
                distribuir(cena, &ids, horizontal)?;
                religar(cena, &ids)
            }),
            Acao::Empurrar(dx, dy) => self.aplicar(fonte, |cena| {
                cena.mover(&refs(&ids), dx, dy)?;
                religar(cena, &ids)
            }),
            Acao::Agrupar => self.aplicar(fonte, |cena| cena.agrupar(&refs(&ids))),
            Acao::Desagrupar => self.aplicar(fonte, |cena| cena.desagrupar(&refs(&ids))),
            Acao::TirarLink => self.aplicar(fonte, |cena| {
                for id in &ids {
                    if cena.elemento(id).is_some_and(|e| e.geo.link.is_some()) {
                        cena.definir_link(id, None)?;
                    }
                }
                Ok(())
            }),
            Acao::Desfazer
            | Acao::Refazer
            | Acao::Tudo
            | Acao::EditarTexto
            | Acao::PorLink
            | Acao::GuardarNaBiblioteca => false,
        };
        if feito {
            self.concluir();
        }
    }

    // -----------------------------------------------------------------------------------------
    // Texto
    // -----------------------------------------------------------------------------------------

    fn texto_novo_em(&mut self, em: Ponto) {
        self.selecao.clear();
        self.campo = Some(CampoDeTexto {
            id: None,
            forma: None,
            // O clique fica no meio da primeira linha.
            em: [em[0], em[1] - 12.5],
            texto: String::new(),
            antes: String::new(),
            tamanho: 20.0,
            largura: None,
            letra: Letra::nova(Alinhamento::Esquerda, AlinhamentoVertical::Topo),
            focar: 2,
        });
    }

    /// Edita o texto do elemento; numa forma ou linha sem texto, começa um preso nela.
    fn editar_texto_de(&mut self, id: &str, base: &Base) {
        let cena = self.cena(base.lido);
        if let Some(texto) = texto_de(cena, id) {
            self.abrir_texto(&texto, base);
            return;
        }
        let Some(e) = cena
            .elemento(id)
            .filter(|e| !e.id_temporario && aceita_texto(&e.geo.tipo))
        else {
            return;
        };
        let g = &e.geo;
        let centro = quadro_de(g).centro;
        let (em, largura) = if linear(g) {
            let meio = ligacoes::meio(&desenho::pontos_absolutos(g)).unwrap_or(centro);
            (meio, None)
        } else {
            (centro, Some((g.largura - 2.0 * FOLGA_DO_TEXTO).max(20.0)))
        };
        self.selecao = vec![id.to_owned()];
        self.campo = Some(CampoDeTexto {
            id: None,
            forma: Some(id.to_owned()),
            em,
            texto: String::new(),
            antes: String::new(),
            tamanho: 20.0,
            largura,
            letra: Letra::nova(Alinhamento::Centro, AlinhamentoVertical::Meio),
            focar: 2,
        });
    }

    fn abrir_texto(&mut self, id: &str, base: &Base) {
        let cena = self.cena(base.lido);
        let Some(e) = cena.elemento(id) else {
            return;
        };
        let cru = cru_de(cena, e);
        let g = &e.geo;
        let largura = g
            .container
            .as_deref()
            .and_then(|c| cena.elemento(c))
            .filter(|c| !linear(&c.geo))
            .map(|c| (c.geo.largura - 2.0 * FOLGA_DO_TEXTO).max(20.0));
        // Girado, o campo (que não gira) fica no meio do texto.
        let (horizontal, vertical) = if g.angulo == 0.0 {
            (g.alinhamento, g.alinhamento_vertical)
        } else {
            (Alinhamento::Centro, AlinhamentoVertical::Meio)
        };
        let (_, altura_linha, mono) = fonte_do_texto(g);
        let em = [
            g.x + g.largura * fracao_horizontal(horizontal),
            g.y + g.altura * fracao_vertical(vertical),
        ];
        self.campo = Some(CampoDeTexto {
            id: Some(id.to_owned()),
            forma: None,
            em,
            antes: cru.clone(),
            texto: cru,
            tamanho: fonte_do_texto(g).0,
            largura,
            letra: Letra {
                mono,
                altura_linha,
                horizontal,
                vertical,
                cor: g.traco.clone(),
            },
            focar: 2,
        });
    }

    /// O campo de texto sobre o texto, na mesma fonte, tamanho e lugar: Enter confirma,
    /// Shift+Enter quebra, Esc cancela, e sair dele confirma.
    pub(super) fn campo_de_texto(
        &mut self,
        ui: &mut egui::Ui,
        camera: Camera,
        area: Rect,
        base: &Base,
    ) {
        let Some(campo) = self.campo.as_mut() else {
            return;
        };
        let escuro = ui.visuals().dark_mode;
        let mut cor = desenho::ler_cor(&campo.letra.cor).unwrap_or(desenho::Cor::rgb(30, 30, 30));
        if escuro {
            cor = desenho::escurecer(cor);
        }
        let cor = Color32::from_rgba_unmultiplied(cor.r, cor.g, cor.b, cor.a);
        let corpo = (campo.tamanho as f32 * camera.zoom).clamp(2.0, 300.0);
        let linha = corpo * campo.letra.altura_linha as f32;
        let fonte = if campo.letra.mono {
            FontId::monospace(corpo)
        } else {
            FontId::proportional(corpo)
        };
        let quebra = campo.largura.map(|l| (l as f32 * camera.zoom).max(8.0));
        let medida = ui.fonts_mut(|f| {
            f.layout(
                campo.texto.clone(),
                fonte.clone(),
                cor,
                quebra.unwrap_or(f32::INFINITY),
            )
        });
        let linhas = medida.rows.len().max(1) as f32;
        let largura = quebra.unwrap_or(medida.size().x + corpo).max(24.0);
        let tamanho = Vec2::new(largura, linhas * linha);
        let ancora = camera.tela(campo.em);
        let canto = ancora
            - Vec2::new(
                tamanho.x * fracao_horizontal(campo.letra.horizontal) as f32,
                tamanho.y * fracao_vertical(campo.letra.vertical) as f32,
            );
        let quadro = Rect::from_min_size(canto, tamanho);
        let alinhamento = match campo.letra.horizontal {
            Alinhamento::Esquerda => egui::Align::LEFT,
            Alinhamento::Centro => egui::Align::Center,
            Alinhamento::Direita => egui::Align::RIGHT,
        };
        let id = ui.scope_id().with(("excalidraw-texto", base.aba));
        let mut filho = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("excalidraw-texto", base.aba))
                .max_rect(quadro)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        filho.set_clip_rect(area.intersect(ui.clip_rect()));
        let borda = quadro.expand(3.0);
        filho.painter().add(Shape::closed_line(
            vec![
                borda.left_top(),
                borda.right_top(),
                borda.right_bottom(),
                borda.left_bottom(),
            ],
            Stroke::new(1.0, filho.visuals().hyperlink_color),
        ));
        let letra = fonte.clone();
        let mut diagramar = move |ui: &egui::Ui, texto: &dyn egui::TextBuffer, _: f32| {
            let mut pedido = egui::text::LayoutJob::default();
            pedido.append(
                texto.as_str(),
                0.0,
                egui::TextFormat {
                    font_id: letra.clone(),
                    color: cor,
                    line_height: Some(linha),
                    ..Default::default()
                },
            );
            pedido.wrap.max_width = quebra.unwrap_or(f32::INFINITY);
            pedido.halign = alinhamento;
            pedido.keep_trailing_whitespace = true;
            ui.fonts_mut(|f| f.layout_job(pedido))
        };
        let resposta = filho.add(
            egui::TextEdit::multiline(&mut campo.texto)
                .id(id)
                .font(fonte)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .desired_rows(1)
                .desired_width(largura)
                .align(egui::Align2([alinhamento, egui::Align::Min]))
                .layouter(&mut diagramar)
                .return_key(egui::KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter)),
        );
        let pedindo = campo.focar > 0;
        if pedindo {
            campo.focar -= 1;
            resposta.request_focus();
        }
        let (cancelar, confirmar) = ui.input_mut(|input| {
            let cancelar = input.consume_key(Modifiers::NONE, Key::Escape);
            let antes = input.events.len();
            input.events.retain(|evento| {
                !matches!(
                    evento,
                    egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. }
                        if !modifiers.shift
                )
            });
            (cancelar, input.events.len() != antes)
        });
        let saiu = resposta.lost_focus() || (!pedindo && !resposta.has_focus());
        if cancelar {
            self.campo = None;
            self.focar = true;
            ui.ctx().request_repaint();
        } else if confirmar || saiu {
            // Só o Enter devolve o foco: clicar fora já o pôs onde a pessoa quis.
            self.focar = self.confirmar_texto(ui.ctx(), base.fonte) && confirmar;
            ui.ctx().request_repaint();
        }
    }

    /// Confirma o campo aberto. Se não der para gravar, ele fica aberto com o que foi digitado,
    /// com o aviso. `true` se o campo fechou.
    fn confirmar_texto(&mut self, ctx: &egui::Context, fonte: &str) -> bool {
        let Some(mut campo) = self.campo.take() else {
            return true;
        };
        let cru = campo.texto.trim_end_matches('\n').to_owned();
        // Sem mudança, nada se grava.
        if match campo.id {
            Some(_) => campo.texto == campo.antes,
            None => cru.trim().is_empty(),
        } {
            return true;
        }
        if let Some(cena) = self.garantir(fonte) {
            // O elemento sumiu por fora: o que foi digitado vira um texto novo.
            let sumiu = |id: &String| cena.elemento(id).is_none_or(|e| e.geo.apagado);
            if campo.id.as_ref().is_some_and(sumiu) {
                campo.id = None;
            }
            if campo.forma.as_ref().is_some_and(sumiu) {
                campo.forma = None;
            }
        }
        if let Some(selecao) = self.aplicar_texto(ctx, fonte, &campo, &cru) {
            // Confere já: o que não se grava não pode sumir do campo.
            let problema = self
                .cena
                .as_ref()
                .and_then(|cena| texto_novo(fonte, cena).err())
                .or(self
                    .recusar_nos_testes
                    .then_some(ErroEscrita::Conferencia("recusa de teste")));
            match problema {
                None => {
                    self.selecao = selecao;
                    self.concluir();
                    return true;
                }
                Some(erro) => {
                    if let Some(cena) = self.cena.as_mut() {
                        cena.cancelar_passo();
                    }
                    self.erro = Some(erro.to_string());
                }
            }
        }
        campo.focar = 2;
        self.campo = Some(campo);
        false
    }

    /// Põe o texto do campo na cena, sem concluir o passo. Devolve a seleção nova.
    fn aplicar_texto(
        &mut self,
        ctx: &egui::Context,
        fonte: &str,
        campo: &CampoDeTexto,
        cru: &str,
    ) -> Option<Vec<String>> {
        let tamanho = campo.tamanho;
        let mut selecao = Vec::new();
        let feito = match (&campo.id, &campo.forma) {
            (None, Some(forma)) => self.aplicar(fonte, |cena| {
                let mostrado = mostrado(cena.modo(), cru);
                let medido = medir(ctx, &mostrado, tamanho, 1.25, false, campo.largura);
                cena.inserir_texto_em(forma, cru, &medido)?;
                selecao = vec![forma.clone()];
                cena.acompanhar(&[forma])
            }),
            (None, None) => self.aplicar(fonte, |cena| {
                let mostrado = mostrado(cena.modo(), cru);
                let medido = medir(ctx, &mostrado, tamanho, 1.25, false, None);
                // A âncora é a do alinhamento com que o campo foi mostrado.
                let x = campo.em[0] - medido.largura * fracao_horizontal(campo.letra.horizontal);
                let y = campo.em[1] - medido.altura * fracao_vertical(campo.letra.vertical);
                let dados = objeto(json!({
                    "type": "text",
                    "x": numero(x),
                    "y": numero(y),
                    "width": numero(medido.largura),
                    "height": numero(medido.altura),
                    "text": cru,
                    "fontSize": numero(tamanho),
                }));
                selecao = vec![cena.inserir(dados)?];
                Ok(())
            }),
            (Some(id), _) => self.aplicar(fonte, |cena| {
                let Some(e) = cena.elemento(id) else {
                    return Ok(());
                };
                let (tamanho, altura_linha, mono) = fonte_do_texto(&e.geo);
                let container = e.geo.container.clone();
                let mostrado = mostrado(cena.modo(), cru);
                let medido = medir(ctx, &mostrado, tamanho, altura_linha, mono, campo.largura);
                cena.alterar_texto(id, cru, Some(&medido))?;
                selecao = vec![id.clone()];
                if let Some(container) = container
                    && cena.elemento(&container).is_some()
                {
                    ajustar_textos_presos(cena, ctx, &container)?;
                    cena.acompanhar(&[&container])?;
                    selecao = vec![container];
                }
                Ok(())
            }),
        };
        feito.then_some(selecao)
    }

    // -----------------------------------------------------------------------------------------
    // Imagem
    // -----------------------------------------------------------------------------------------

    /// A lista das imagens do cofre, com busca. A escolhida entra no meio da vista.
    pub(super) fn escolher_imagem(&mut self, ctx: &egui::Context, centro: Ponto, base: &Base) {
        let Some(lista) = self.imagens.as_mut() else {
            return;
        };
        let Some(vault) = base.vault else {
            self.imagens = None;
            return;
        };
        let procura = lista.busca.to_lowercase();
        let achadas: Vec<&PathBuf> = vault
            .attachments
            .iter()
            .filter(|p| crate::assets::is_image(p))
            .filter(|p| {
                let nome = p.to_string_lossy();
                // Estes caracteres quebrariam o `[[...]]` da seção.
                !nome.contains(['[', ']', '|', '#']) && nome.to_lowercase().contains(&procura)
            })
            .take(IMAGENS_NA_LISTA)
            .collect();
        let mut escolhida: Option<PathBuf> = None;
        let mut fechar = false;
        let modal = egui::Modal::new(Id::unique(("excalidraw-imagem", base.aba))).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.strong(t("Image from the vault"));
            let campo = ui.add(
                egui::TextEdit::singleline(&mut lista.busca)
                    .hint_text(t("Search images…"))
                    .desired_width(f32::INFINITY),
            );
            if std::mem::take(&mut lista.focar) {
                campo.request_focus();
            }
            if campo.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                escolhida = achadas.first().map(|p| (*p).clone());
            }
            egui::ScrollArea::vertical()
                .max_height(300.0)
                .show(ui, |ui| {
                    if achadas.is_empty() {
                        ui.weak(t("No images in the vault"));
                    }
                    for caminho in &achadas {
                        if ui.button(barras(caminho)).clicked() {
                            escolhida = Some((*caminho).clone());
                        }
                    }
                });
            fechar = ui.button(t("Cancel")).clicked();
        });
        if let Some(caminho) = escolhida {
            self.imagens = None;
            self.por_imagem(vault, &caminho, centro, base.fonte);
            self.ferramenta = Ferramenta::Selecao;
            self.focar = true;
            ctx.request_repaint();
        } else if fechar || modal.should_close() {
            self.imagens = None;
            self.focar = true;
            ctx.request_repaint();
        }
    }

    fn por_imagem(&mut self, vault: &Vault, relativo: &Path, centro: Ponto, fonte: &str) {
        let absoluto = vault.root.join(relativo);
        let bytes = match std::fs::read(&absoluto) {
            Ok(bytes) => bytes,
            Err(erro) => {
                self.erro = Some(format!("{}: {erro}", t("Image not found")));
                return;
            }
        };
        // 40 letras, como o `fileId` do plugin.
        let file_id: String = Sha256::digest(&bytes)
            .iter()
            .take(20)
            .map(|b| format!("{b:02x}"))
            .collect();
        let (largura, altura) = image::image_dimensions(&absoluto)
            .map_or((320.0, 240.0), |(l, a)| (f64::from(l), f64::from(a)));
        let escala = (MAIOR_IMAGEM / largura.max(altura).max(1.0)).min(1.0);
        let (largura, altura) = (largura * escala, altura * escala);
        let dados = objeto(json!({
            "type": "image",
            "fileId": file_id,
            "x": numero(centro[0] - largura / 2.0),
            "y": numero(centro[1] - altura / 2.0),
            "width": numero(largura),
            "height": numero(altura),
            "strokeColor": "transparent",
        }));
        let caminho = barras(relativo);
        let mut novo = None;
        if self.aplicar(fonte, |cena| {
            if !cena.cena().arquivos_md.contains_key(&file_id) {
                cena.embutir_arquivo(
                    &file_id,
                    ArquivoEmbutido::Cofre {
                        caminho,
                        mapa_cores: None,
                    },
                )?;
            }
            novo = Some(cena.inserir(dados)?);
            Ok(())
        }) {
            self.selecao = novo.into_iter().collect();
            self.concluir();
        }
    }

    // -----------------------------------------------------------------------------------------
    // Pintura por cima
    // -----------------------------------------------------------------------------------------

    fn cursor(
        &self,
        ui: &egui::Ui,
        resposta: &egui::Response,
        camera: Camera,
        lido: &Cena,
        espaco: bool,
    ) {
        if espaco || !resposta.hovered() {
            return;
        }
        match self.ferramenta {
            Ferramenta::Selecao => {}
            Ferramenta::Texto => return ui.ctx().set_cursor_icon(CursorIcon::Text),
            _ => return ui.ctx().set_cursor_icon(CursorIcon::Crosshair),
        }
        let Some(pos) = ui.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        let cena = self.cena(lido);
        let Some(quadro) = quadro_da_selecao(cena, &self.selecao) else {
            return;
        };
        if ponto_em(cena, &self.selecao, camera, pos).is_some() {
            return ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        if let Some((_, trecho)) = trecho_em(cena, &self.selecao, camera, pos) {
            return ui.ctx().set_cursor_icon(if trecho.deitado {
                CursorIcon::ResizeVertical
            } else {
                CursorIcon::ResizeHorizontal
            });
        }
        let icone = match alca_em(cena, &self.selecao, quadro, camera, pos) {
            Some(None) => CursorIcon::Grab,
            Some(Some((0, _))) => CursorIcon::ResizeVertical,
            Some(Some((_, 0))) => CursorIcon::ResizeHorizontal,
            Some(Some((x, y))) if x == y => CursorIcon::ResizeNwSe,
            Some(Some(_)) => CursorIcon::ResizeNeSw,
            None if uniao(cena, &self.selecao).is_some_and(|c| c.contem(camera.desenho(pos))) => {
                CursorIcon::Move
            }
            None => return,
        };
        ui.ctx().set_cursor_icon(icone);
    }

    /// A seleção, as alças, o laço e o esboço do que está sendo criado.
    pub(super) fn pintar_sobre(
        &self,
        pintor: &egui::Painter,
        camera: Camera,
        lido: &Cena,
        cor: Color32,
        fundo: Color32,
    ) {
        let cena = self.cena(lido);
        // Com o campo de texto aberto, as alças ficariam por cima dele.
        if self.campo.is_some() {
            return;
        }
        let traco = Stroke::new(1.0, cor);
        let contorno = |q: &Quadro| {
            let cantos = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .map(|(x, y)| camera.tela(q.ponto(x, y)));
            pintor.add(Shape::closed_line(cantos.to_vec(), traco));
        };
        if self.selecao.len() > 1 {
            for id in &self.selecao {
                if let Some(e) = cena.elemento(id) {
                    contorno(&quadro_de(&e.geo));
                }
            }
        }
        if let Some(quadro) = quadro_da_selecao(cena, &self.selecao) {
            contorno(&quadro);
            let quadrado = |centro: Pos2| {
                let r = Rect::from_center_size(centro, Vec2::splat(2.0 * ALCA));
                pintor.add(Shape::convex_polygon(
                    vec![
                        r.left_top(),
                        r.right_top(),
                        r.right_bottom(),
                        r.left_bottom(),
                    ],
                    fundo,
                    traco,
                ));
            };
            for (alca, centro) in alcas(cena, &self.selecao, quadro, camera) {
                match alca {
                    Some(_) => quadrado(centro),
                    None => {
                        pintor.line_segment([camera.tela(quadro.ponto(0.0, -1.0)), centro], traco);
                        pintor.circle(centro, ALCA + 1.0, fundo, traco);
                    }
                }
            }
        }
        // Os pontos de uma linha ou seta, para puxar.
        if let [id] = self.selecao.as_slice()
            && let Some(e) = cena.elemento(id).filter(|e| pontos_editaveis(e))
        {
            for p in desenho::pontos_absolutos(&e.geo) {
                pintor.circle(camera.tela(p), ALCA + 1.0, fundo, traco);
            }
        }
        // Os meios dos trechos de uma seta de cotovelo, para levar de lado.
        if let [id] = self.selecao.as_slice()
            && let Some(e) = cena.elemento(id)
        {
            for trecho in trechos(&e.geo, camera) {
                pintor.circle(camera.tela(trecho.meio), ALCA, fundo, traco);
            }
        }
        match &self.gesto {
            Some(Gesto::Laco { de, ate, .. }) => {
                let r = Rect::from_two_pos(camera.tela(*de), camera.tela(*ate));
                pintor.rect_filled(r, 0.0, cor.gamma_multiply(0.12));
                pintor.add(Shape::closed_line(
                    vec![
                        r.left_top(),
                        r.right_top(),
                        r.right_bottom(),
                        r.left_bottom(),
                    ],
                    traco,
                ));
            }
            Some(Gesto::Criar {
                de,
                ate,
                arrastou: true,
                ..
            }) => {
                let (a, b) = (camera.tela(*de), camera.tela(*ate));
                let r = Rect::from_two_pos(a, b);
                match self.ferramenta {
                    Ferramenta::Linha | Ferramenta::Seta => {
                        pintor.line_segment([a, b], Stroke::new(2.0, cor));
                    }
                    Ferramenta::Losango => {
                        pintor.add(Shape::closed_line(
                            vec![
                                r.center_top(),
                                r.right_center(),
                                r.center_bottom(),
                                r.left_center(),
                            ],
                            traco,
                        ));
                    }
                    Ferramenta::Elipse => {
                        let pontos = (0..64)
                            .map(|i| {
                                let t = i as f32 / 64.0 * std::f32::consts::TAU;
                                r.center()
                                    + Vec2::new(
                                        t.cos() * r.width() / 2.0,
                                        t.sin() * r.height() / 2.0,
                                    )
                            })
                            .collect();
                        pintor.add(Shape::closed_line(pontos, traco));
                    }
                    _ => {
                        pintor.add(Shape::closed_line(
                            vec![
                                r.left_top(),
                                r.right_top(),
                                r.right_bottom(),
                                r.left_bottom(),
                            ],
                            traco,
                        ));
                    }
                }
            }
            Some(Gesto::Riscar { pontos }) => {
                let tela = pontos.iter().map(|&p| camera.tela(p)).collect();
                pintor.add(Shape::line(tela, Stroke::new(2.0, cor)));
            }
            Some(Gesto::LacoLivre { pontos, .. }) => {
                let tela: Vec<Pos2> = pontos.iter().map(|&p| camera.tela(p)).collect();
                pintor.add(Shape::closed_line(tela, traco));
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Menu
// ---------------------------------------------------------------------------------------------

fn item(ui: &mut egui::Ui, ligado: bool, nome: &str, acao: Acao, escolha: &mut Option<Acao>) {
    if ui.add_enabled(ligado, egui::Button::new(t(nome))).clicked() {
        *escolha = Some(acao);
        ui.close();
    }
}

/// O menu "Ações" da barra e o do botão direito.
fn menu(ui: &mut egui::Ui, escolhidos: usize, com_link: bool) -> Option<Acao> {
    let mut escolha = None;
    let um = escolhidos >= 1;
    item(
        ui,
        true,
        "Undo drawing change",
        Acao::Desfazer,
        &mut escolha,
    );
    item(ui, true, "Redo drawing change", Acao::Refazer, &mut escolha);
    ui.separator();
    item(ui, um, "Duplicate", Acao::Duplicar, &mut escolha);
    item(ui, um, "Delete elements", Acao::Apagar, &mut escolha);
    ui.separator();
    let dois = escolhidos >= 2;
    item(ui, dois, "Group", Acao::Agrupar, &mut escolha);
    item(ui, um, "Ungroup", Acao::Desagrupar, &mut escolha);
    ui.separator();
    item(ui, um, "Bring to front", Acao::Frente, &mut escolha);
    item(ui, um, "Send to back", Acao::Tras, &mut escolha);
    let h = Acao::Espelhar { horizontal: true };
    let v = Acao::Espelhar { horizontal: false };
    item(ui, um, "Flip horizontally", h, &mut escolha);
    item(ui, um, "Flip vertically", v, &mut escolha);
    ui.add_enabled_ui(escolhidos >= 2, |ui| {
        ui.menu_button(t("Align elements"), |ui| {
            for (nome, lado) in [
                ("Align left edges", Lado::Esquerda),
                ("Align centers", Lado::Centro),
                ("Align right edges", Lado::Direita),
                ("Align top edges", Lado::Topo),
                ("Align middles", Lado::Meio),
                ("Align bottom edges", Lado::Base),
            ] {
                item(ui, true, nome, Acao::Alinhar(lado), &mut escolha);
            }
        });
        ui.menu_button(t("Distribute elements"), |ui| {
            let h = Acao::Distribuir { horizontal: true };
            let v = Acao::Distribuir { horizontal: false };
            item(ui, true, "Distribute horizontally", h, &mut escolha);
            item(ui, true, "Distribute vertically", v, &mut escolha);
        });
    });
    ui.separator();
    let so_um = escolhidos == 1;
    item(ui, so_um, "Add link…", Acao::PorLink, &mut escolha);
    item(
        ui,
        um && com_link,
        "Remove link",
        Acao::TirarLink,
        &mut escolha,
    );
    item(
        ui,
        um,
        "Save to library…",
        Acao::GuardarNaBiblioteca,
        &mut escolha,
    );
    escolha
}

// ---------------------------------------------------------------------------------------------
// Geometria
// ---------------------------------------------------------------------------------------------

/// O que muda com a forma muda junto, e a seta que andou sozinha solta a ponta.
fn religar(cena: &mut CenaEditavel, ids: &[String]) -> Result<(), ErroEscrita> {
    cena.soltar_pontas(&refs(ids))?;
    cena.acompanhar(&refs(ids))
}

/// Pode ter um texto preso: dentro da forma, ou como rótulo da linha.
fn aceita_texto(tipo: &Tipo) -> bool {
    matches!(
        tipo,
        Tipo::Retangulo | Tipo::Elipse | Tipo::Losango | Tipo::Linha | Tipo::Seta
    )
}

/// A forma de cima em que uma ponta de seta solta em `p` se prende.
fn forma_em(cena: &Cena, p: Ponto) -> Option<String> {
    cena.elementos
        .iter()
        .rev()
        .find(|e| alcanca(e, p, FOLGA_DA_LIGACAO))
        .map(|e| e.id.clone())
}

/// Uma ponta de seta em `p`, a até `folga` da caixa de `e`, pode se prender nele.
fn alcanca(e: &Elemento, p: Ponto, folga: f64) -> bool {
    let c = envoltoria(&e.geo);
    let perto = Caixa {
        x0: c.x0 - folga,
        y0: c.y0 - folga,
        x1: c.x1 + folga,
        y1: c.y1 + folga,
    };
    alcancavel(e) && e.geo.container.is_none() && ligacoes::ligavel(&e.geo.tipo) && perto.contem(p)
}

fn refs(ids: &[String]) -> Vec<&str> {
    ids.iter().map(String::as_str).collect()
}

fn barras(caminho: &Path) -> String {
    caminho.to_string_lossy().replace('\\', "/")
}

fn linear(g: &Geometria) -> bool {
    matches!(g.tipo, Tipo::Linha | Tipo::Seta | Tipo::TracoLivre)
}

fn tolerancia(camera: Camera) -> f64 {
    FOLGA_DO_TRACO / f64::from(camera.zoom)
}

fn caixa_de(pontos: &[Ponto]) -> Option<Caixa> {
    let &[x, y] = pontos.first()?;
    let mut c = Caixa {
        x0: x,
        y0: y,
        x1: x,
        y1: y,
    };
    for &[x, y] in pontos {
        c.x0 = c.x0.min(x);
        c.y0 = c.y0.min(y);
        c.x1 = c.x1.max(x);
        c.y1 = c.y1.max(y);
    }
    Some(c)
}

fn caixa_entre(a: Ponto, b: Ponto) -> Caixa {
    Caixa {
        x0: a[0].min(b[0]),
        y0: a[1].min(b[1]),
        x1: a[0].max(b[0]),
        y1: a[1].max(b[1]),
    }
}

/// A caixa sem rotação de um elemento, com o ângulo à parte (a mesma que `redimensionar` usa).
fn quadro_de(g: &Geometria) -> Quadro {
    let reta = if linear(g) {
        let pontos: Vec<Ponto> = g.pontos.iter().map(|&(x, y)| [g.x + x, g.y + y]).collect();
        caixa_de(&pontos)
    } else {
        None
    };
    let reta = reta.unwrap_or(Caixa {
        x0: g.x,
        y0: g.y,
        x1: g.x + g.largura,
        y1: g.y + g.altura,
    });
    Quadro {
        angulo: g.angulo,
        ..Quadro::de_caixa(reta)
    }
}

/// A caixa alinhada aos eixos do elemento já girado.
fn envoltoria(g: &Geometria) -> Caixa {
    let q = quadro_de(g);
    let cantos = if linear(g) && !g.pontos.is_empty() {
        desenho::pontos_absolutos(g)
    } else {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(x, y)| q.ponto(x, y))
            .to_vec()
    };
    caixa_de(&cantos).unwrap_or(Caixa {
        x0: g.x,
        y0: g.y,
        x1: g.x,
        y1: g.y,
    })
}

fn uniao(cena: &Cena, ids: &[String]) -> Option<Caixa> {
    let mut total: Option<Caixa> = None;
    for e in ids.iter().filter_map(|id| cena.elemento(id)) {
        let c = envoltoria(&e.geo);
        match &mut total {
            Some(total) => total.unir(c),
            None => total = Some(c),
        }
    }
    total
}

/// Um só: a caixa dele, girada. Vários: a caixa que envolve todos.
fn quadro_da_selecao(cena: &Cena, ids: &[String]) -> Option<Quadro> {
    match ids {
        [] => None,
        [id] => cena.elemento(id).map(|e| quadro_de(&e.geo)),
        _ => uniao(cena, ids).map(Quadro::de_caixa),
    }
}

/// As alças na tela: `Some((x, y))` redimensiona, `None` gira.
fn alcas(cena: &Cena, ids: &[String], q: Quadro, camera: Camera) -> Vec<(Option<(i8, i8)>, Pos2)> {
    // A seta de cotovelo se muda pelos trechos: esticar ou girar a caixa tiraria as retas do lugar.
    if matches!(ids, [id] if cena.elemento(id).is_some_and(|e| e.geo.cotovelo)) {
        return Vec::new();
    }
    // Um texto solto só muda de tamanho pelos cantos (a fonte acompanha).
    let so_cantos =
        matches!(ids, [id] if cena.elemento(id).is_some_and(|e| e.geo.tipo == Tipo::Texto));
    let largo = q.largura * f64::from(camera.zoom) > 24.0;
    let alto = q.altura * f64::from(camera.zoom) > 24.0;
    let topo = camera.tela(q.ponto(0.0, -1.0));
    let (s, c) = (q.angulo as f32).sin_cos();
    let mut saida = vec![(None, topo + Vec2::new(s, -c) * DISTANCIA_DO_GIRO)];
    // Uma linha de dois pontos se muda pelos pontos: as alças da caixa ficariam em cima deles.
    let so_pontos = matches!(ids, [id] if cena
        .elemento(id)
        .is_some_and(|e| pontos_editaveis(e) && e.geo.pontos.len() == 2));
    if so_pontos {
        return saida;
    }
    for x in [-1i8, 0, 1] {
        for y in [-1i8, 0, 1] {
            let meio = x == 0 || y == 0;
            if (x == 0 && y == 0) || (meio && so_cantos) || (x == 0 && !largo) || (y == 0 && !alto)
            {
                continue;
            }
            let pos = camera.tela(q.ponto(f64::from(x), f64::from(y)));
            saida.push((Some((x, y)), pos));
        }
    }
    saida
}

/// `Some(None)`: a alça de rotação; `Some(Some(..))`: uma de tamanho.
fn alca_em(
    cena: &Cena,
    ids: &[String],
    q: Quadro,
    camera: Camera,
    pos: Pos2,
) -> Option<Option<(i8, i8)>> {
    alcas(cena, ids, q, camera)
        .into_iter()
        .map(|(alca, centro)| (alca, centro.distance(pos)))
        .filter(|(_, distancia)| *distancia <= FOLGA_DA_ALCA)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(alca, _)| alca)
}

/// Dá para selecionar (o texto preso é escolhido pela forma dele).
fn selecionavel(cena: &Cena, e: &Elemento) -> bool {
    alcancavel(e) && forma_do_texto(cena, e).is_none()
}

fn alcancavel(e: &Elemento) -> bool {
    !e.geo.apagado
        && !e.id_temporario
        && !e.geo.travado
        && !matches!(e.geo.tipo, Tipo::Desconhecido(_))
}

/// A forma em que um texto está preso, se ela ainda existe.
fn forma_do_texto<'a>(cena: &'a Cena, e: &Elemento) -> Option<&'a Elemento> {
    if e.geo.tipo != Tipo::Texto {
        return None;
    }
    cena.elemento(e.geo.container.as_deref()?)
        .filter(|c| alcancavel(c))
}

/// O texto que se edita a partir de um elemento: ele mesmo, ou o que está preso nele.
fn texto_de(cena: &Cena, id: &str) -> Option<String> {
    let e = cena.elemento(id)?;
    if e.geo.tipo == Tipo::Texto {
        return Some(e.id.clone());
    }
    cena.vivos()
        .find(|t| {
            !t.id_temporario && t.geo.tipo == Tipo::Texto && t.geo.container.as_deref() == Some(id)
        })
        .map(|t| t.id.clone())
}

/// O grupo que o clique em `id` pega: o de fora, ou o logo abaixo daquele em que se entrou
/// (`dentro`). `None`: só o elemento. O arquivo lista os grupos do de dentro para o de fora.
fn grupo_da_vez(cena: &Cena, id: &str, dentro: Option<&str>) -> Option<String> {
    let grupos = &cena.elemento(id)?.geo.grupos;
    match dentro.and_then(|d| grupos.iter().position(|g| g == d)) {
        Some(n) => n.checked_sub(1).and_then(|n| grupos.get(n)).cloned(),
        None => grupos.last().cloned(),
    }
}

/// O elemento e os do mesmo grupo (ver `grupo_da_vez`).
fn do_grupo(cena: &Cena, id: &str, dentro: Option<&str>) -> Vec<String> {
    let Some(grupo) = grupo_da_vez(cena, id, dentro) else {
        return vec![id.to_owned()];
    };
    cena.elementos
        .iter()
        .filter(|e| selecionavel(cena, e) && e.geo.grupos.contains(&grupo))
        .map(|e| e.id.clone())
        .collect()
}

fn tem_link(cena: &Cena, ids: &[String]) -> bool {
    ids.iter()
        .any(|id| cena.elemento(id).is_some_and(|e| e.geo.link.is_some()))
}

/// Linha ou seta cujos pontos se editam (a de cotovelo não).
fn pontos_editaveis(e: &Elemento) -> bool {
    matches!(e.geo.tipo, Tipo::Linha | Tipo::Seta) && !e.geo.cotovelo && e.geo.pontos.len() >= 2
}

/// O ponto da linha selecionada que está sob o ponteiro.
fn ponto_em(cena: &Cena, ids: &[String], camera: Camera, pos: Pos2) -> Option<(String, usize)> {
    let [id] = ids else {
        return None;
    };
    let e = cena.elemento(id).filter(|e| pontos_editaveis(e))?;
    desenho::pontos_absolutos(&e.geo)
        .into_iter()
        .enumerate()
        .map(|(n, p)| (n, camera.tela(p).distance(pos)))
        .filter(|(_, distancia)| *distancia <= FOLGA_DA_ALCA)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(n, _)| (id.clone(), n))
}

/// O meio de um trecho de seta de cotovelo.
struct Trecho {
    indice: usize,
    meio: Ponto,
    deitado: bool,
}

/// Os trechos com tamanho na tela para se pegar.
fn trechos(g: &Geometria, camera: Camera) -> Vec<Trecho> {
    if !g.cotovelo || !matches!(g.tipo, Tipo::Linha | Tipo::Seta) {
        return Vec::new();
    }
    desenho::pontos_absolutos(g)
        .windows(2)
        .enumerate()
        .filter(|(_, par)| camera.tela(par[0]).distance(camera.tela(par[1])) >= 3.0 * FOLGA_DA_ALCA)
        .map(|(n, par)| Trecho {
            indice: n + 1,
            meio: [(par[0][0] + par[1][0]) / 2.0, (par[0][1] + par[1][1]) / 2.0],
            deitado: (par[1][1] - par[0][1]).abs() < (par[1][0] - par[0][0]).abs(),
        })
        .collect()
}

/// O trecho da seta de cotovelo selecionada que está sob o ponteiro.
fn trecho_em(cena: &Cena, ids: &[String], camera: Camera, pos: Pos2) -> Option<(String, Trecho)> {
    let [id] = ids else {
        return None;
    };
    let e = cena.elemento(id)?;
    trechos(&e.geo, camera)
        .into_iter()
        .find(|t| camera.tela(t.meio).distance(pos) <= FOLGA_DA_ALCA)
        .map(|t| (id.clone(), t))
}

/// Leva o ponto `indice` até `p`. A ponta de uma seta se prende na forma em que cai e se solta
/// fora dela.
fn puxar_ponto(
    cena: &mut CenaEditavel,
    id: &str,
    indice: usize,
    p: Ponto,
) -> Result<(), ErroEscrita> {
    let Some(e) = cena.elemento(id) else {
        return Ok(());
    };
    let mut pontos = desenho::pontos_absolutos(&e.geo);
    let n = pontos.len();
    if indice >= n {
        return Ok(());
    }
    pontos[indice] = p;
    let seta = e.geo.tipo == Tipo::Seta;
    let outra = if indice == 0 {
        &e.geo.ligacao_fim
    } else {
        &e.geo.ligacao_inicio
    };
    let outra = outra.as_ref().map(|l| l.elemento_id.clone());
    let desta = if indice == 0 {
        e.geo.ligacao_inicio.clone()
    } else {
        e.geo.ligacao_fim.clone()
    };
    cena.definir_pontos(id, &pontos)?;
    if seta && (indice == 0 || indice == n - 1) {
        // Fora de toda forma, a ligação que já havia vale até a distância dela.
        let forma = forma_em(cena.cena(), p)
            .or_else(|| {
                desta
                    .filter(|l| {
                        // Com teto: um `gap` enorme não pode prender a seta para sempre.
                        let folga = l.gap.map_or(0.0, |gap| gap.min(TETO_DA_LIGACAO) + 0.5);
                        cena.cena()
                            .elemento(&l.elemento_id)
                            .is_some_and(|e| alcanca(e, p, folga))
                    })
                    .map(|l| l.elemento_id)
            })
            // As duas pontas na mesma forma não se prendem: não haveria caminho.
            .filter(|f| outra.as_ref() != Some(f));
        cena.ligar_ponta(id, indice == 0, forma.as_deref())?;
    }
    cena.acompanhar(&[id])
}

/// Todos os cantos (ou pontos) do elemento estão dentro do laço.
fn cercado(laco: &[Ponto], g: &Geometria) -> bool {
    if laco.len() < 3 {
        return false;
    }
    let q = quadro_de(g);
    let contorno: Vec<Ponto> = if linear(g) {
        desenho::pontos_absolutos(g)
    } else {
        match g.tipo {
            Tipo::Losango => [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)]
                .map(|(x, y)| q.ponto(x, y))
                .to_vec(),
            Tipo::Elipse => (0..8)
                .map(|i| {
                    let a = f64::from(i) * PI / 4.0;
                    q.ponto(a.cos(), a.sin())
                })
                .collect(),
            _ => [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .map(|(x, y)| q.ponto(x, y))
                .to_vec(),
        }
    };
    !contorno.is_empty() && contorno.iter().all(|&p| no_poligono(laco, p))
}

/// Par ou ímpar: quantas arestas a semirreta para a direita cruza.
fn no_poligono(poligono: &[Ponto], p: Ponto) -> bool {
    let mut dentro = false;
    for (i, &a) in poligono.iter().enumerate() {
        let b = poligono[(i + 1) % poligono.len()];
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            dentro = !dentro;
        }
    }
    dentro
}

enum Toque {
    Nao,
    /// Dentro de uma forma sem fundo: vale se nada mais preciso for acertado.
    Dentro,
    Certo,
}

fn ate_o_segmento(p: Ponto, a: Ponto, b: Ponto) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let tamanho = dx * dx + dy * dy;
    let t = if tamanho > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / tamanho).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

fn toca(g: &Geometria, p: Ponto, folga: f64) -> Toque {
    if linear(g) {
        let pontos = desenho::pontos_absolutos(g);
        let perto = folga + g.espessura;
        let no_traco = match pontos.as_slice() {
            [unico] => (p[0] - unico[0]).hypot(p[1] - unico[1]) <= perto,
            _ => pontos
                .windows(2)
                .any(|par| ate_o_segmento(p, par[0], par[1]) <= perto),
        };
        return if no_traco {
            Toque::Certo
        } else if g.fundo.is_some() && envoltoria(g).contem(p) {
            Toque::Dentro
        } else {
            Toque::Nao
        };
    }
    let q = quadro_de(g);
    let local = desenho::girar(p, q.centro, -g.angulo);
    let (dx, dy) = (local[0] - q.centro[0], local[1] - q.centro[1]);
    let (a, b) = ((q.largura / 2.0).max(0.5), (q.altura / 2.0).max(0.5));
    let moldura = matches!(g.tipo, Tipo::Moldura | Tipo::MolduraMagica);
    // O nome da moldura fica acima dela.
    if moldura && dx.abs() <= a && (-b - 24.0..=-b).contains(&dy) {
        return Toque::Certo;
    }
    if dx.abs() > a + folga || dy.abs() > b + folga {
        return Toque::Nao;
    }
    let borda = dx.abs() >= a - folga || dy.abs() >= b - folga;
    // Quão longe do centro, em que 1 é o contorno.
    let raio = match g.tipo {
        Tipo::Elipse => (dx / a).hypot(dy / b),
        Tipo::Losango => dx.abs() / a + dy.abs() / b,
        Tipo::Retangulo => {
            return if g.fundo.is_some() || borda {
                Toque::Certo
            } else {
                Toque::Dentro
            };
        }
        Tipo::Moldura | Tipo::MolduraMagica => {
            return if borda { Toque::Certo } else { Toque::Nao };
        }
        Tipo::Desconhecido(_) => return Toque::Nao,
        _ => return Toque::Certo,
    };
    let folga = folga / a.min(b);
    if raio > 1.0 + folga {
        Toque::Nao
    } else if g.fundo.is_some() || raio >= 1.0 - folga {
        Toque::Certo
    } else {
        Toque::Dentro
    }
}

/// O elemento sob o ponto: o de cima que o traço ou o preenchimento toca; senão, a menor forma
/// sem fundo que o contém. Um texto preso responde pela forma.
fn acertar(cena: &Cena, ponto: Ponto, folga: f64) -> Option<String> {
    let dono =
        |e: &Elemento| forma_do_texto(cena, e).map_or_else(|| e.id.clone(), |c| c.id.clone());
    let mut frouxo: Option<(f64, String)> = None;
    for e in cena.elementos.iter().rev().filter(|e| alcancavel(e)) {
        match toca(&e.geo, ponto, folga) {
            Toque::Certo => return Some(dono(e)),
            Toque::Dentro => {
                let area = e.geo.largura * e.geo.altura;
                if frouxo.as_ref().is_none_or(|(menor, _)| area < *menor) {
                    frouxo = Some((area, dono(e)));
                }
            }
            Toque::Nao => {}
        }
    }
    frouxo.map(|(_, id)| id)
}

// ---------------------------------------------------------------------------------------------
// Redimensionar, girar, alinhar
// ---------------------------------------------------------------------------------------------

/// A caixa depois de puxar a alça `alca` até `p`: centro (no desenho), largura e altura. O lado
/// oposto fica parado, mesmo com a caixa girada.
fn caixa_puxada(q: Quadro, alca: (i8, i8), p: Ponto, proporcional: bool) -> (Ponto, f64, f64) {
    let local = desenho::girar(p, q.centro, -q.angulo);
    let (lx, ly) = (local[0] - q.centro[0], local[1] - q.centro[1]);
    let (mut x0, mut x1) = (-q.largura / 2.0, q.largura / 2.0);
    let (mut y0, mut y1) = (-q.altura / 2.0, q.altura / 2.0);
    match alca.0 {
        1 => x1 = lx,
        -1 => x0 = lx,
        _ => {}
    }
    match alca.1 {
        1 => y1 = ly,
        -1 => y0 = ly,
        _ => {}
    }
    if proporcional && alca.0 != 0 && alca.1 != 0 && q.largura > 1e-6 && q.altura > 1e-6 {
        let fator = ((x1 - x0).abs() / q.largura).max((y1 - y0).abs() / q.altura);
        let largura = (fator * q.largura).copysign(x1 - x0);
        let altura = (fator * q.altura).copysign(y1 - y0);
        if alca.0 == 1 {
            x1 = x0 + largura;
        } else {
            x0 = x1 - largura;
        }
        if alca.1 == 1 {
            y1 = y0 + altura;
        } else {
            y0 = y1 - altura;
        }
    }
    // Uma linha deitada continua sem altura; o resto não passa de 1.
    let lado = |novo: f64, antigo: f64| if antigo > 1.0 { novo.max(1.0) } else { novo };
    let largura = lado((x1 - x0).abs(), q.largura);
    let altura = lado((y1 - y0).abs(), q.altura);
    let centro = desenho::girar(
        [q.centro[0] + (x0 + x1) / 2.0, q.centro[1] + (y0 + y1) / 2.0],
        q.centro,
        q.angulo,
    );
    (centro, largura, altura)
}

fn caixa_nova(centro: Ponto, largura: f64, altura: f64) -> CaixaNova {
    CaixaNova {
        x: centro[0] - largura / 2.0,
        y: centro[1] - altura / 2.0,
        largura,
        altura,
    }
}

fn escalar(
    cena: &mut CenaEditavel,
    ctx: &egui::Context,
    ids: &[String],
    quadro: Quadro,
    alca: (i8, i8),
    p: Ponto,
    proporcional: bool,
) -> Result<(), ErroEscrita> {
    // A alça de volta ao lugar: nada muda, nem a quebra dos textos.
    let (centro, largura, altura) = caixa_puxada(quadro, alca, p, proporcional);
    if (largura - quadro.largura).abs() < 0.01
        && (altura - quadro.altura).abs() < 0.01
        && (centro[0] - quadro.centro[0]).abs() < 0.01
        && (centro[1] - quadro.centro[1]).abs() < 0.01
    {
        return Ok(());
    }
    if let [id] = ids {
        let Some(e) = cena.elemento(id) else {
            return Ok(());
        };
        let texto = e.geo.tipo == Tipo::Texto;
        let tamanho = fonte_do_texto(&e.geo).0;
        let (centro, largura, altura) = caixa_puxada(quadro, alca, p, proporcional || texto);
        cena.redimensionar(id, caixa_nova(centro, largura, altura))?;
        if texto && quadro.altura > 0.0 {
            cena.definir_tamanho_fonte(id, tamanho * altura / quadro.altura)?;
        }
        return ajustar_textos_presos(cena, ctx, id);
    }
    let fator = |novo: f64, velho: f64| if velho > 1e-6 { novo / velho } else { 1.0 };
    let (fx, fy) = (fator(largura, quadro.largura), fator(altura, quadro.altura));
    for id in ids {
        let Some(e) = cena.elemento(id) else {
            continue;
        };
        let q = quadro_de(&e.geo);
        let texto = e.geo.tipo == Tipo::Texto;
        let tamanho = fonte_do_texto(&e.geo).0;
        let novo_centro = [
            centro[0] + (q.centro[0] - quadro.centro[0]) * fx,
            centro[1] + (q.centro[1] - quadro.centro[1]) * fy,
        ];
        cena.redimensionar(id, caixa_nova(novo_centro, q.largura * fx, q.altura * fy))?;
        if texto {
            cena.definir_tamanho_fonte(id, tamanho * fx.min(fy))?;
        }
        ajustar_textos_presos(cena, ctx, id)?;
    }
    Ok(())
}

fn volta(angulo: f64) -> f64 {
    let resto = angulo.rem_euclid(TAU);
    if TAU - resto < 1e-9 { 0.0 } else { resto }
}

fn girar(
    cena: &mut CenaEditavel,
    ids: &[String],
    centro: Ponto,
    de: f64,
    p: Ponto,
    em_passos: bool,
) -> Result<(), ErroEscrita> {
    let ponteiro = (p[1] - centro[1]).atan2(p[0] - centro[0]);
    let passo = |a: f64| {
        if em_passos {
            (a / (PI / 12.0)).round() * (PI / 12.0)
        } else {
            a
        }
    };
    // Um só: a alça segue o ponteiro. Vários: o quanto o ponteiro andou.
    let delta = match ids {
        [id] => {
            let atual = cena.elemento(id).map_or(0.0, |e| e.geo.angulo);
            passo(volta(ponteiro + FRAC_PI_2)) - atual
        }
        _ => passo(ponteiro - de),
    };
    // A alça de volta ao lugar: nada muda.
    if volta(delta).min(TAU - volta(delta)) < 1e-9 {
        return Ok(());
    }
    let mut presos: HashMap<String, Vec<(String, Ponto)>> = HashMap::new();
    for t in cena.cena().vivos() {
        if !t.id_temporario
            && t.geo.tipo == Tipo::Texto
            && let Some(forma) = &t.geo.container
        {
            presos
                .entry(forma.clone())
                .or_default()
                .push((t.id.clone(), quadro_de(&t.geo).centro));
        }
    }
    for id in ids {
        let Some(e) = cena.elemento(id) else {
            continue;
        };
        let q = quadro_de(&e.geo);
        let presos = presos.remove(id).unwrap_or_default();
        let novo = desenho::girar(q.centro, centro, delta);
        // Cada um gira por si: o conteúdo de uma moldura não anda duas vezes.
        cena.mover_sem_filhos(&[id], novo[0] - q.centro[0], novo[1] - q.centro[1])?;
        cena.girar(id, volta(q.angulo + delta))?;
        for (texto, meio) in presos {
            let fora = [meio[0] - q.centro[0], meio[1] - q.centro[1]];
            let girado = desenho::girar(fora, [0.0, 0.0], delta);
            cena.mover_sem_filhos(&[&texto], girado[0] - fora[0], girado[1] - fora[1])?;
            cena.girar(&texto, volta(q.angulo + delta))?;
        }
    }
    Ok(())
}

/// Cada grupo anda junto; o resto, um a um.
fn unidades(cena: &Cena, ids: &[String]) -> Vec<(Vec<String>, Caixa)> {
    let mut chaves: HashMap<String, usize> = HashMap::new();
    let mut saida: Vec<(Vec<String>, Caixa)> = Vec::new();
    let pedidos: HashSet<&str> = ids.iter().map(String::as_str).collect();
    // O que está numa moldura da seleção anda com ela.
    for e in ids.iter().filter_map(|id| cena.elemento(id)).filter(|e| {
        !e.geo
            .moldura
            .as_deref()
            .is_some_and(|m| pedidos.contains(m))
    }) {
        let chave = e.geo.grupos.last().unwrap_or(&e.id);
        let caixa = envoltoria(&e.geo);
        match chaves.get(chave) {
            Some(&i) => {
                saida[i].0.push(e.id.clone());
                saida[i].1.unir(caixa);
            }
            None => {
                chaves.insert(chave.clone(), saida.len());
                saida.push((vec![e.id.clone()], caixa));
            }
        }
    }
    saida
}

fn alinhar(cena: &mut CenaEditavel, ids: &[String], lado: Lado) -> Result<(), ErroEscrita> {
    let Some(total) = uniao(cena.cena(), ids) else {
        return Ok(());
    };
    for (quem, c) in unidades(cena.cena(), ids) {
        let (dx, dy) = match lado {
            Lado::Esquerda => (total.x0 - c.x0, 0.0),
            Lado::Centro => ((total.x0 + total.x1 - c.x0 - c.x1) / 2.0, 0.0),
            Lado::Direita => (total.x1 - c.x1, 0.0),
            Lado::Topo => (0.0, total.y0 - c.y0),
            Lado::Meio => (0.0, (total.y0 + total.y1 - c.y0 - c.y1) / 2.0),
            Lado::Base => (0.0, total.y1 - c.y1),
        };
        cena.mover(&refs(&quem), dx, dy)?;
    }
    Ok(())
}

/// Vãos iguais entre o primeiro e o último.
fn distribuir(
    cena: &mut CenaEditavel,
    ids: &[String],
    horizontal: bool,
) -> Result<(), ErroEscrita> {
    let Some(total) = uniao(cena.cena(), ids) else {
        return Ok(());
    };
    let mut lista = unidades(cena.cena(), ids);
    if lista.len() < 3 {
        return Ok(());
    }
    let faixa = |c: &Caixa| {
        if horizontal {
            (c.x0, c.x1)
        } else {
            (c.y0, c.y1)
        }
    };
    lista.sort_by(|a, b| {
        let (a, b) = (faixa(&a.1), faixa(&b.1));
        (a.0 + a.1).total_cmp(&(b.0 + b.1))
    });
    let ocupado: f64 = lista.iter().map(|(_, c)| faixa(c).1 - faixa(c).0).sum();
    let (inicio, fim) = faixa(&total);
    let vao = (fim - inicio - ocupado) / (lista.len() - 1) as f64;
    let mut posicao = inicio;
    for (quem, c) in lista {
        let (de, ate) = faixa(&c);
        let delta = posicao - de;
        let (dx, dy) = if horizontal {
            (delta, 0.0)
        } else {
            (0.0, delta)
        };
        cena.mover(&refs(&quem), dx, dy)?;
        posicao += ate - de + vao;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Texto e elementos novos
// ---------------------------------------------------------------------------------------------

/// Onde a âncora fica na largura do texto.
fn fracao_horizontal(alinhamento: Alinhamento) -> f64 {
    match alinhamento {
        Alinhamento::Esquerda => 0.0,
        Alinhamento::Centro => 0.5,
        Alinhamento::Direita => 1.0,
    }
}

fn fracao_vertical(alinhamento: AlinhamentoVertical) -> f64 {
    match alinhamento {
        AlinhamentoVertical::Topo => 0.0,
        AlinhamentoVertical::Meio => 0.5,
        AlinhamentoVertical::Base => 1.0,
    }
}

/// O texto com a marcação, com a seção `## Text Elements` na frente.
fn cru_de(cena: &Cena, e: &Elemento) -> String {
    cena.textos_md
        .get(&e.id)
        .or(e.geo.texto_cru.as_ref())
        .or(e.geo.texto_original.as_ref())
        .unwrap_or(&e.geo.texto)
        .replace("\r\n", "\n")
}

fn mostrado(modo: ModoTexto, cru: &str) -> String {
    match modo {
        ModoTexto::Interpretado => desenho::sem_marcacao_de_link(cru),
        ModoTexto::Cru => cru.to_owned(),
    }
}

/// Tamanho, altura de linha e se é de largura fixa.
fn fonte_do_texto(g: &Geometria) -> (f64, f64, bool) {
    (
        if g.tamanho_fonte > 0.0 {
            g.tamanho_fonte
        } else {
            20.0
        },
        if g.altura_linha > 0.0 {
            g.altura_linha
        } else {
            1.25
        },
        g.familia == 3 || g.familia == 8,
    )
}

/// Mede (e quebra) o texto na fonte em que a vista o pinta.
fn medir(
    ctx: &egui::Context,
    texto: &str,
    tamanho: f64,
    altura_linha: f64,
    mono: bool,
    largura: Option<f64>,
) -> TextoMedido {
    // Fontes enormes são medidas menores e ampliadas.
    let corpo = (tamanho as f32).clamp(1.0, 96.0);
    let escala = tamanho / f64::from(corpo);
    let fonte = if mono {
        FontId::monospace(corpo)
    } else {
        FontId::proportional(corpo)
    };
    let quebra = largura.map_or(f32::INFINITY, |l| (l / escala) as f32);
    let galley = ctx.fonts_mut(|f| f.layout(texto.to_owned(), fonte, Color32::BLACK, quebra));
    let linhas: Vec<String> = galley
        .rows
        .iter()
        .map(|linha| linha.text().trim_end().to_owned())
        .collect();
    TextoMedido {
        largura: f64::from(galley.size().x) * escala,
        altura: linhas.len().max(1) as f64 * tamanho * altura_linha,
        quebrado: linhas.join("\n"),
    }
}

/// Requebra e recentra os textos presos numa forma que mudou.
fn ajustar_textos_presos(
    cena: &mut CenaEditavel,
    ctx: &egui::Context,
    id: &str,
) -> Result<(), ErroEscrita> {
    let Some(forma) = cena.elemento(id).map(|e| e.geo.clone()) else {
        return Ok(());
    };
    // O rótulo de uma seta não se quebra pela caixa dela.
    if linear(&forma) {
        return Ok(());
    }
    // Sem texto na lista da forma não há o que procurar (num gesto com muitas formas, procurar
    // em cada uma custaria o quadrado).
    let tem_texto = cena.elemento(id).is_some_and(|e| {
        e.bruto
            .get("boundElements")
            .and_then(Value::as_array)
            .is_some_and(|lista| lista.iter().any(|item| item["type"] == "text"))
    });
    if !tem_texto {
        return Ok(());
    }
    let presos: Vec<(String, Geometria, String)> = cena
        .cena()
        .vivos()
        .filter(|t| {
            !t.id_temporario && t.geo.tipo == Tipo::Texto && t.geo.container.as_deref() == Some(id)
        })
        .map(|t| (t.id.clone(), t.geo.clone(), cru_de(cena.cena(), t)))
        .collect();
    let meio = quadro_de(&forma).centro;
    for (texto, g, cru) in presos {
        let (tamanho, altura_linha, mono) = fonte_do_texto(&g);
        let cabe = (forma.largura - 2.0 * FOLGA_DO_TEXTO).max(20.0);
        let medido = medir(
            ctx,
            &mostrado(cena.modo(), &cru),
            tamanho,
            altura_linha,
            mono,
            Some(cabe),
        );
        let x = match g.alinhamento {
            Alinhamento::Esquerda => forma.x + FOLGA_DO_TEXTO,
            Alinhamento::Centro => meio[0] - medido.largura / 2.0,
            Alinhamento::Direita => forma.x + forma.largura - medido.largura - FOLGA_DO_TEXTO,
        };
        let y = match g.alinhamento_vertical {
            AlinhamentoVertical::Topo => forma.y + FOLGA_DO_TEXTO,
            AlinhamentoVertical::Meio => meio[1] - medido.altura / 2.0,
            AlinhamentoVertical::Base => forma.y + forma.altura - medido.altura - FOLGA_DO_TEXTO,
        };
        let centro = desenho::girar(
            [x + medido.largura / 2.0, y + medido.altura / 2.0],
            meio,
            forma.angulo,
        );
        cena.posicionar_texto(
            &texto,
            &medido.quebrado,
            caixa_nova(centro, medido.largura, medido.altura),
        )?;
    }
    Ok(())
}

/// Um número com duas casas, inteiro quando dá, como o Excalidraw grava.
fn numero(valor: f64) -> Value {
    let valor = (valor * 100.0).round() / 100.0;
    if valor.fract() == 0.0 {
        json!(valor as i64)
    } else {
        json!(valor)
    }
}

fn objeto(valor: Value) -> Map<String, Value> {
    match valor {
        Value::Object(mapa) => mapa,
        _ => Map::new(),
    }
}

/// A forma, linha ou seta arrastada de `de` até `ate`.
fn elemento_novo(ferramenta: Ferramenta, de: Ponto, ate: Ponto) -> Option<Map<String, Value>> {
    let (tipo, redondo) = match ferramenta {
        Ferramenta::Retangulo => ("rectangle", Some(3)),
        Ferramenta::Elipse => ("ellipse", None),
        Ferramenta::Losango => ("diamond", Some(2)),
        Ferramenta::Linha => ("line", Some(2)),
        Ferramenta::Seta => ("arrow", Some(2)),
        Ferramenta::Selecao | Ferramenta::Laco | Ferramenta::Texto | Ferramenta::Lapis => {
            return None;
        }
    };
    let linha = matches!(ferramenta, Ferramenta::Linha | Ferramenta::Seta);
    let (dx, dy) = (ate[0] - de[0], ate[1] - de[1]);
    let canto = if linha {
        de
    } else {
        [de[0].min(ate[0]), de[1].min(ate[1])]
    };
    let mut dados = objeto(json!({
        "type": tipo,
        "x": numero(canto[0]),
        "y": numero(canto[1]),
        "width": numero(dx.abs()),
        "height": numero(dy.abs()),
    }));
    if let Some(tipo) = redondo {
        dados.insert("roundness".to_owned(), json!({ "type": tipo }));
    }
    if linha {
        dados.insert(
            "points".to_owned(),
            json!([[0, 0], [numero(dx), numero(dy)]]),
        );
        dados.insert("lastCommittedPoint".to_owned(), Value::Null);
    }
    Some(dados)
}

/// O traço do lápis: os pontos relativos ao primeiro.
fn traco_novo(pontos: &[Ponto]) -> Map<String, Value> {
    let origem = pontos.first().copied().unwrap_or_default();
    let relativos: Vec<Ponto> = pontos
        .iter()
        .map(|p| [p[0] - origem[0], p[1] - origem[1]])
        .collect();
    let caixa = caixa_de(&relativos);
    let lista: Vec<Value> = relativos
        .iter()
        .map(|p| json!([numero(p[0]), numero(p[1])]))
        .collect();
    let ultimo = lista.last().cloned().unwrap_or(Value::Null);
    objeto(json!({
        "type": "freedraw",
        "x": numero(origem[0]),
        "y": numero(origem[1]),
        "width": numero(caixa.map_or(0.0, |c| c.largura())),
        "height": numero(caixa.map_or(0.0, |c| c.altura())),
        "points": lista,
        "pressures": [],
        "simulatePressure": true,
        "lastCommittedPoint": ultimo,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_alca_puxada_deixa_o_lado_oposto_parado_mesmo_girada() {
        let q = Quadro {
            centro: [50.0, 25.0],
            largura: 100.0,
            altura: 50.0,
            angulo: 0.6,
        };
        let parado = q.ponto(-1.0, -1.0);
        let (centro, largura, altura) = caixa_puxada(q, (1, 1), [200.0, 150.0], false);
        let novo = Quadro {
            centro,
            largura,
            altura,
            angulo: q.angulo,
        };
        let depois = novo.ponto(-1.0, -1.0);
        assert!(
            (depois[0] - parado[0]).abs() < 1e-9,
            "{depois:?} {parado:?}"
        );
        assert!(
            (depois[1] - parado[1]).abs() < 1e-9,
            "{depois:?} {parado:?}"
        );
        let (_, largura, altura) = caixa_puxada(q, (1, 1), [300.0, 90.0], true);
        assert!((largura / altura - 2.0).abs() < 1e-9);
    }
}
