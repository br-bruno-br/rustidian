//! Exportar o desenho em SVG para um arquivo escolhido pelo dono. O diálogo de salvar e a escrita
//! rodam em threads, como na exportação de notas, e a janela nunca espera por eles.
//!
//! O destino termina sempre em `.svg`: nem um engano no diálogo grava por cima de uma nota ou de
//! um desenho.

use super::desenho::{Cor, Fonte, Pintura};
use super::svg;
use crate::{export, i18n::t};
use base64::Engine as _;
use eframe::egui;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

/// O que a thread precisa para escrever o SVG, sem tocar no cofre nem na tela.
pub struct Trabalho {
    pub pintura: Pintura,
    pub fundo: Cor,
    /// O caminho escrito no `[[...]]` → o arquivo do cofre.
    pub imagens: HashMap<String, PathBuf>,
    /// O nome que o diálogo propõe.
    pub nome: String,
}

/// Como a exportação terminou.
pub enum Aviso {
    Exportado(PathBuf),
    Falhou(String),
    /// O dono fechou o diálogo sem escolher.
    Cancelado,
}

#[derive(Default)]
pub struct Exportacao {
    escolhendo: Option<(Receiver<Option<PathBuf>>, Trabalho)>,
    gravando: Option<Receiver<Result<PathBuf, String>>>,
    /// Para os testes de tela: grava aqui, sem abrir o diálogo do sistema.
    pub saida_forcada: Option<PathBuf>,
}

impl Exportacao {
    pub fn ocupada(&self) -> bool {
        self.escolhendo.is_some() || self.gravando.is_some()
    }

    pub fn iniciar(&mut self, ctx: &egui::Context, trabalho: Trabalho) -> Result<(), String> {
        if self.ocupada() {
            return Err(t("An export is already running").to_owned());
        }
        if let Some(caminho) = self.saida_forcada.clone() {
            self.gravar(ctx, trabalho, caminho);
            return Ok(());
        }
        let (envio, recebo) = mpsc::channel();
        let nome = trabalho.nome.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("excalidraw-dialog".into())
            .spawn(move || {
                let _ = envio.send(dialogo(&nome));
                ctx.request_repaint();
            })
            .map_err(|erro| format!("Não foi possível abrir o diálogo de salvar: {erro}"))?;
        self.escolhendo = Some((recebo, trabalho));
        Ok(())
    }

    fn gravar(&mut self, ctx: &egui::Context, trabalho: Trabalho, escolhido: PathBuf) {
        let caminho = destino(escolhido);
        let (envio, recebo) = mpsc::channel();
        let ctx = ctx.clone();
        let criada = std::thread::Builder::new()
            .name("excalidraw-svg".into())
            .spawn({
                let envio = envio.clone();
                let ctx = ctx.clone();
                move || {
                    let _ = envio.send(escrever(&trabalho, &caminho).map(|()| caminho));
                    ctx.request_repaint();
                }
            });
        if let Err(erro) = criada {
            let _ = envio.send(Err(format!("Não foi possível exportar: {erro}")));
            ctx.request_repaint();
        }
        self.gravando = Some(recebo);
    }

    /// Uma vez por quadro: o que terminou desde a última vez, ou `None`.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<Aviso> {
        if let Some((recebo, _)) = &self.escolhendo {
            match recebo.try_recv() {
                Err(TryRecvError::Empty) => return None,
                Ok(Some(caminho)) => {
                    let (_, trabalho) = self.escolhendo.take()?;
                    self.gravar(ctx, trabalho, caminho);
                }
                Ok(None) => {
                    self.escolhendo = None;
                    return Some(Aviso::Cancelado);
                }
                Err(TryRecvError::Disconnected) => {
                    self.escolhendo = None;
                    return Some(Aviso::Falhou("O diálogo de salvar falhou.".to_owned()));
                }
            }
        }
        let resultado = match self.gravando.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Ok(resultado) => resultado,
            Err(TryRecvError::Disconnected) => Err("A exportação foi interrompida.".to_owned()),
        };
        self.gravando = None;
        Some(match resultado {
            Ok(caminho) => Aviso::Exportado(caminho),
            Err(erro) => Aviso::Falhou(erro),
        })
    }
}

/// O caminho escolhido, com `.svg` no fim (acrescentado, nunca trocando outra extensão).
fn destino(caminho: PathBuf) -> PathBuf {
    if caminho
        .extension()
        .is_some_and(|extensao| extensao.eq_ignore_ascii_case("svg"))
    {
        return caminho;
    }
    let mut nome = caminho.into_os_string();
    nome.push(".svg");
    PathBuf::from(nome)
}

/// `Plano.excalidraw.md` → `Plano.svg`, sem o que o Windows não aceita num nome de arquivo.
pub fn nome_do_arquivo(desenho: &Path) -> String {
    let nome = desenho
        .file_name()
        .map(|nome| nome.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut base = nome.as_str();
    for sufixo in [".md", ".excalidraw"] {
        if let Some(corte) = base.len().checked_sub(sufixo.len())
            && base
                .get(corte..)
                .is_some_and(|fim| fim.eq_ignore_ascii_case(sufixo))
        {
            base = &base[..corte];
        }
    }
    let limpo: String = base
        .chars()
        .map(|c| {
            if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let limpo = limpo.trim().trim_end_matches('.');
    let limpo = if limpo.is_empty() { "desenho" } else { limpo };
    format!("{limpo}.svg")
}

fn escrever(trabalho: &Trabalho, caminho: &Path) -> Result<(), String> {
    let texto = svg::para_svg(&trabalho.pintura, trabalho.fundo, &|fonte| match fonte {
        Fonte::Cofre(escrito) => {
            let imagem = export::read_image_file(trabalho.imagens.get(escrito)?)?;
            Some(format!(
                "data:{};base64,{}",
                imagem.mime,
                base64::engine::general_purpose::STANDARD.encode(&imagem.bytes)
            ))
        }
        Fonte::DataUrl(url) => Some(url.clone()),
        Fonte::Web(_) | Fonte::Equacao(_) | Fonte::Nenhuma => None,
    });
    std::fs::write(caminho, texto)
        .map_err(|erro| format!("Não foi possível gravar {}: {erro}", caminho.display()))
}

/// O diálogo de salvar do sistema; `None` é o dono cancelando.
#[cfg(windows)]
fn dialogo(nome: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(t("Export drawing as SVG"))
        .set_file_name(nome)
        .add_filter(t("SVG image"), &["svg"])
        .save_file()
}

#[cfg(not(windows))]
fn dialogo(nome: &str) -> Option<PathBuf> {
    let saida = std::process::Command::new("zenity")
        .args([
            "--file-selection",
            "--save",
            "--confirm-overwrite",
            "--title",
        ])
        .arg(t("Export drawing as SVG"))
        .arg("--filename")
        .arg(nome)
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let texto = String::from_utf8(saida.stdout).ok()?;
    let linha = texto.trim_end_matches(['\r', '\n']);
    (saida.status.success() && !linha.is_empty()).then(|| PathBuf::from(linha))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_destino_termina_sempre_em_svg() {
        assert_eq!(destino("a/b.svg".into()), PathBuf::from("a/b.svg"));
        assert_eq!(destino("a/b.SVG".into()), PathBuf::from("a/b.SVG"));
        assert_eq!(destino("a/b".into()), PathBuf::from("a/b.svg"));
        assert_eq!(destino("a/nota.md".into()), PathBuf::from("a/nota.md.svg"));
    }

    #[test]
    fn o_nome_proposto_perde_as_extensoes_do_desenho() {
        assert_eq!(
            nome_do_arquivo(Path::new("x/Plano.excalidraw.md")),
            "Plano.svg"
        );
        assert_eq!(nome_do_arquivo(Path::new("Nota.md")), "Nota.svg");
        assert_eq!(nome_do_arquivo(Path::new(".excalidraw.md")), "desenho.svg");
    }
}
