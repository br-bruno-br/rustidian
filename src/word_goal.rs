//! Meta de palavras por dia (item 12): quantas palavras o app ajudou a escrever hoje, em todas as
//! notas. A lógica é pura: o dia e o texto entram por parâmetro, e só a barra de status decide
//! quando contar. O estado do dia mora nas preferências, que vão junto da sessão do cofre.

use eframe::egui::{self, Color32, RichText};
use rustidian::i18n::t;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

/// A contagem da barra de status: palavras com pelo menos uma letra ou dígito. Marcas de
/// Markdown sozinhas ("-", "#", "[ ]") não são palavras.
pub fn contar_palavras(texto: &str) -> usize {
    texto
        .split_whitespace()
        .filter(|palavra| palavra.chars().any(char::is_alphanumeric))
        .count()
}

/// Quanto a contagem de uma nota passou da base do dia. Apagar texto não conta como negativo.
fn saldo(contagem: usize, base: usize) -> usize {
    contagem.saturating_sub(base)
}

/// O dia local no formato AAAA-MM-DD. A meia-noite muda o valor.
pub fn hoje() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Uma nota no dia: a base é a contagem da primeira vez que ela foi vista hoje; a última é a da
/// contagem mais recente.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Nota {
    pub base: usize,
    pub ultima: usize,
}

/// As contagens de hoje. Quando o dia vira, tudo zera.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dia {
    /// O dia (AAAA-MM-DD, local) a que os números se referem. Vazio: ainda não houve dia.
    pub data: String,
    /// Por caminho da nota: a base e a última contagem de hoje.
    pub notas: BTreeMap<String, Nota>,
    /// A soma dos saldos de `notas`. Nunca negativa.
    pub total: usize,
}

impl Dia {
    /// Se `hoje` é outro dia, zera tudo; no mesmo dia não muda nada.
    pub fn ajustar(&mut self, hoje: &str) {
        if self.data != hoje {
            *self = Self {
                data: hoje.to_owned(),
                ..Self::default()
            };
        }
    }

    /// Registra a contagem atual de uma nota. A primeira vez no dia ela vira a base; depois, o
    /// total ganha ou perde só a diferença do saldo dela.
    pub fn observar(&mut self, nota: &str, contagem: usize) {
        let Some(registro) = self.notas.get_mut(nota) else {
            self.notas.insert(
                nota.to_owned(),
                Nota {
                    base: contagem,
                    ultima: contagem,
                },
            );
            return;
        };
        let antes = saldo(registro.ultima, registro.base);
        let depois = saldo(contagem, registro.base);
        self.total = self.total.saturating_sub(antes).saturating_add(depois);
        registro.ultima = contagem;
    }
}

/// A última contagem que a barra fez: o dia, a nota e a edição que ela já viu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visto {
    pub dia: String,
    pub nota: String,
    pub editado: Option<Instant>,
}

/// Conta a nota ativa só quando ela muda: outro dia, outra nota ou outra edição. A barra de
/// status chama isto a cada quadro; sem mudança, o texto nem é lido.
pub fn sincronizar(
    dia: &mut Dia,
    visto: &mut Option<Visto>,
    hoje: &str,
    nota: &str,
    texto: &str,
    editado: Option<Instant>,
) {
    dia.ajustar(hoje);
    let agora = Visto {
        dia: hoje.to_owned(),
        nota: nota.to_owned(),
        editado,
    };
    if visto.as_ref() == Some(&agora) {
        return;
    }
    dia.observar(nota, contar_palavras(texto));
    *visto = Some(agora);
}

/// A meta está atingida? Com a meta em 0 (desligada) nunca está.
pub fn atingida(total: usize, meta: u32) -> bool {
    meta > 0 && total >= meta as usize
}

/// A fração da meta já feita, de 0 a 1, para a barrinha de progresso.
pub fn fracao(total: usize, meta: u32) -> f32 {
    if meta == 0 {
        0.0
    } else {
        (total as f32 / meta as f32).min(1.0)
    }
}

/// A barra de status da meta: conta a nota só quando ela muda (ver `sincronizar`) e mostra o
/// total. Quem chama já garantiu que a meta está ligada.
pub fn barra(
    ui: &mut egui::Ui,
    dia: &mut Dia,
    meta: u32,
    nota: &Path,
    texto: &str,
    editado: Option<Instant>,
) {
    let id = egui::Id::unique("word-goal-visto");
    let mut visto: Option<Visto> = ui.ctx().data(|dados| dados.get_temp(id));
    sincronizar(
        dia,
        &mut visto,
        &hoje(),
        &nota.to_string_lossy(),
        texto,
        editado,
    );
    ui.ctx().data_mut(|dados| dados.insert_temp(id, visto));
    mostrar(ui, dia.total, meta);
}

/// "Hoje: 4 de 10" com uma barrinha. Atingida, "· Meta atingida" no tom de sucesso do tema.
fn mostrar(ui: &mut egui::Ui, total: usize, meta: u32) {
    let atingiu = atingida(total, meta);
    let sucesso = if ui.visuals().dark_mode {
        Color32::from_rgb(68, 207, 110)
    } else {
        Color32::from_rgb(8, 185, 78)
    };
    let mut texto = format!("{}: {total} {} {meta}", t("Today"), t("of"));
    if atingiu {
        texto.push_str(" · ");
        texto.push_str(t("Goal reached"));
    }
    ui.horizontal(|ui| {
        let cor = if atingiu {
            sucesso
        } else {
            crate::theme::accent(ui)
        };
        ui.add(
            egui::ProgressBar::new(fracao(total, meta))
                .desired_width(48.0)
                .desired_height(6.0)
                .fill(cor),
        );
        let rotulo = RichText::new(texto).size(11.0);
        let rotulo = if atingiu {
            rotulo.color(sucesso)
        } else {
            rotulo.weak()
        };
        ui.label(rotulo)
            .on_hover_text(t("Words written today in all notes"));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn conta_so_palavras_com_letra_ou_digito() {
        assert_eq!(contar_palavras("# Título\n\n- [ ] tarefa, 12 itens."), 4);
        assert_eq!(contar_palavras(" \n\t "), 0);
        assert_eq!(contar_palavras("--- ** ## ..."), 0);
    }

    #[test]
    fn o_saldo_de_cada_nota_e_o_quanto_a_contagem_passou_da_base() {
        let mut dia = Dia::default();
        dia.ajustar("2026-11-29");
        dia.observar("Alpha.md", 9); // primeira vez no dia: vira a base, sem saldo
        assert_eq!(dia.total, 0);
        dia.observar("Alpha.md", 13);
        assert_eq!(dia.total, 4);
        dia.observar("Alpha.md", 15);
        assert_eq!(dia.total, 6);
    }

    #[test]
    fn apagar_texto_nao_deixa_o_total_negativo() {
        let mut dia = Dia::default();
        dia.ajustar("2026-11-29");
        dia.observar("Alpha.md", 10);
        dia.observar("Alpha.md", 14);
        assert_eq!(dia.total, 4);
        dia.observar("Alpha.md", 3); // apagou mais do que escreveu hoje
        assert_eq!(dia.total, 0);
        dia.observar("Alpha.md", 12); // o saldo recomeça da base
        assert_eq!(dia.total, 2);
    }

    #[test]
    fn as_notas_somam_e_cada_uma_tem_a_sua_base() {
        let mut dia = Dia::default();
        dia.ajustar("2026-11-29");
        dia.observar("Alpha.md", 10);
        dia.observar("Second.md", 2); // outra nota, vista depois
        dia.observar("Alpha.md", 15); // +5
        dia.observar("Second.md", 7); // +5
        assert_eq!(dia.total, 10);
        dia.observar("Alpha.md", 0); // a Alpha ficou vazia: sai o saldo dela, não o da Second
        assert_eq!(dia.total, 5);
    }

    #[test]
    fn a_virada_do_dia_zera_e_a_base_vale_de_novo() {
        let mut dia = Dia::default();
        dia.ajustar("2026-11-29");
        dia.observar("Alpha.md", 10);
        dia.observar("Alpha.md", 14);
        dia.ajustar("2026-11-29"); // mesmo dia: nada muda
        assert_eq!(dia.total, 4);
        dia.ajustar("2026-11-30");
        assert_eq!(dia.total, 0);
        assert!(dia.notas.is_empty());
        dia.observar("Alpha.md", 14); // nova base, com o texto que já existia
        assert_eq!(dia.total, 0);
        dia.observar("Alpha.md", 15);
        assert_eq!(dia.total, 1);
    }

    #[test]
    fn a_barra_so_conta_quando_a_nota_ou_a_edicao_muda() {
        let base = Instant::now();
        let mut dia = Dia::default();
        let mut visto = None;
        sincronizar(
            &mut dia,
            &mut visto,
            "2026-11-29",
            "Alpha.md",
            "um dois três",
            Some(base),
        );
        assert_eq!(dia.notas["Alpha.md"].base, 3);
        // Mesma nota, mesma edição: o texto nem é lido de novo.
        sincronizar(
            &mut dia,
            &mut visto,
            "2026-11-29",
            "Alpha.md",
            "um dois três quatro cinco",
            Some(base),
        );
        assert_eq!(dia.total, 0);
        // Edição nova: conta de novo.
        sincronizar(
            &mut dia,
            &mut visto,
            "2026-11-29",
            "Alpha.md",
            "um dois três quatro cinco",
            Some(base + Duration::from_millis(1)),
        );
        assert_eq!(dia.total, 2);
    }

    #[test]
    fn a_barra_conta_a_nota_nova_e_a_virada_do_dia() {
        let base = Instant::now();
        let mut dia = Dia::default();
        let mut visto = None;
        sincronizar(
            &mut dia,
            &mut visto,
            "2026-11-29",
            "Alpha.md",
            "um dois",
            Some(base),
        );
        sincronizar(
            &mut dia,
            &mut visto,
            "2026-11-29",
            "Second.md",
            "a b c d",
            Some(base),
        );
        assert_eq!(
            dia.notas["Second.md"].base, 4,
            "trocou de nota: a Second entra agora"
        );
        sincronizar(
            &mut dia,
            &mut visto,
            "2026-11-30",
            "Second.md",
            "a b c d e",
            Some(base),
        );
        assert!(
            !dia.notas.contains_key("Alpha.md"),
            "virou o dia: a Alpha sai"
        );
        assert_eq!(dia.notas["Second.md"].base, 5);
        assert_eq!(dia.total, 0);
    }

    #[test]
    fn a_meta_zero_nunca_esta_atingida_e_a_fracao_nao_passa_de_um() {
        assert!(!atingida(0, 0));
        assert!(!atingida(50, 0));
        assert!(!atingida(9, 10));
        assert!(atingida(10, 10));
        assert!((fracao(5, 10) - 0.5).abs() < f32::EPSILON);
        assert!((fracao(12, 10) - 1.0).abs() < f32::EPSILON);
        assert!(fracao(3, 0).abs() < f32::EPSILON);
    }

    #[test]
    fn o_estado_do_dia_sobrevive_a_serializacao() {
        let mut dia = Dia::default();
        dia.ajustar("2026-11-29");
        dia.observar("Alpha.md", 9);
        dia.observar("Alpha.md", 13);
        let json = serde_json::to_string(&dia).expect("serializa");
        let volta: Dia = serde_json::from_str(&json).expect("le de volta");
        assert_eq!(volta, dia);
        assert_eq!(volta.total, 4);
    }
}
