//! Calendário das notas diárias no painel direito: um mês por vez, semana começando no domingo.
//!
//! O desenho só mostra e devolve o que o dono pediu (`Action`): quem abre a diária que existe ou
//! cria a que falta é o app, pelos mesmos caminhos do link da diária. Os dias com diária saem da
//! lista de arquivos do cofre em memória, e só se refazem quando o cofre ou o mês mudam.

use crate::theme;
use chrono::{Datelike, NaiveDate};
use eframe::egui::{
    self, Align2, CornerRadius, FontId, Layout, RichText, Sense, Shape, Stroke, Ui, Vec2, pos2,
    vec2,
};
use rustidian::{i18n::t, note_aids::Config, vault::Vault};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

const MESES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DIAS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
/// Largura mínima e máxima de uma casa do dia, dentro da largura do painel.
const CELULA_MIN: f32 = 24.0;
const CELULA_MAX: f32 = 36.0;
const TEXTO: f32 = 12.0;

/// Os dias de um mês em semanas de domingo a sábado; `None` nas casas vazias.
pub fn semanas(year: i32, month: u32) -> Vec<[Option<u32>; 7]> {
    let Some(first) = NaiveDate::from_ymd_opt(year, month, 1) else {
        return Vec::new();
    };
    let offset = first.weekday().num_days_from_sunday();
    let mut weeks = Vec::new();
    let mut week = [None; 7];
    for day in 1..=dias_do_mes(year, month) {
        let column = ((offset + day - 1) % 7) as usize;
        week[column] = Some(day);
        if column == 6 {
            weeks.push(week);
            week = [None; 7];
        }
    }
    if week.iter().any(Option::is_some) {
        weeks.push(week);
    }
    weeks
}

/// Quantos dias tem o mês.
pub fn dias_do_mes(year: i32, month: u32) -> u32 {
    let (next_year, next_month) = mes_vizinho(year, month, 1);
    NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .and_then(|first| first.pred_opt())
        .map_or(0, |last| last.day())
}

/// O mês `delta` meses depois (ou antes, com `delta` negativo).
pub fn mes_vizinho(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let index = year * 12 + month as i32 - 1 + delta;
    (index.div_euclid(12), index.rem_euclid(12) as u32 + 1)
}

/// O nome do mês em português, com maiúscula inicial.
pub fn nome_do_mes(month: u32) -> &'static str {
    t(MESES[(month as usize).clamp(1, 12) - 1])
}

/// Os dias do mês com nota diária, a partir dos caminhos do cofre (relativos à raiz). Só entra o
/// arquivo `.md` dentro da pasta das diárias cujo nome, no formato da diária, é uma data.
pub fn dias_com_diaria<'a>(
    config: &Config,
    notas: impl IntoIterator<Item = &'a Path>,
    year: i32,
    month: u32,
) -> BTreeMap<NaiveDate, PathBuf> {
    let pasta = Path::new(config.daily.folder.trim());
    let mut dias = BTreeMap::new();
    for nota in notas {
        let Ok(dentro) = nota.strip_prefix(pasta) else {
            continue;
        };
        let arquivo = dentro
            .components()
            .map(|parte| parte.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let Some(nome) = arquivo.strip_suffix(".md") else {
            continue;
        };
        // Links com alias ou âncora não são nomes de arquivo: `daily_date` os descartaria, mas o
        // nome `2026-11-10#x` daria a data mesmo assim.
        if nome.contains(['|', '#']) {
            continue;
        }
        let Some(dia) = config.daily_date(nome) else {
            continue;
        };
        if dia.year() == year && dia.month() == month {
            dias.entry(dia).or_insert_with(|| nota.to_path_buf());
        }
    }
    dias
}

/// O que o calendário pediu ao app: abrir a diária que existe, ou criar a que falta e abri-la.
/// `new_tab` vem do Ctrl+clique.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Open { path: PathBuf, new_tab: bool },
    Create { date: NaiveDate, new_tab: bool },
}

/// O mês mostrado e o cache dos dias com diária.
#[derive(Default)]
pub struct Calendar {
    month: Option<(i32, u32)>,
    cache: Option<Cache>,
    /// Quantas vezes o cache foi refeito (só os testes conferem).
    #[cfg(test)]
    reconstrucoes: u32,
}

/// Os dias com diária do mês mostrado, com o que os fez. Refeito só quando o cofre, a
/// configuração ou o mês mudam; nada varre o disco a cada quadro.
struct Cache {
    cofre: u64,
    config: Config,
    mes: (i32, u32),
    configurado: bool,
    dias: BTreeMap<NaiveDate, PathBuf>,
}

impl Calendar {
    fn refresh(&mut self, vault: Option<&Vault>, config: &Config, mes: (i32, u32)) {
        // A revisão muda com cada mudança em notas, pastas ou anexos, inclusive renomear sem mudar
        // a contagem. Zero quando não há cofre (as revisões do cofre começam em 1).
        let cofre = vault.map_or(0, Vault::revision);
        let fresco = self.cache.as_ref().is_some_and(|cache| {
            cache.cofre == cofre && cache.mes == mes && cache.config == *config
        });
        if fresco {
            return;
        }
        let (dias, configurado) = match vault {
            Some(vault) => (
                dias_com_diaria(
                    config,
                    vault.notes.iter().map(|nota| nota.path.as_path()),
                    mes.0,
                    mes.1,
                ),
                rustidian::note_aids::daily_settings_saved(&vault.root),
            ),
            None => (BTreeMap::new(), false),
        };
        #[cfg(test)]
        {
            self.reconstrucoes += 1;
        }
        self.cache = Some(Cache {
            cofre,
            config: config.clone(),
            mes,
            configurado,
            dias,
        });
    }

    /// Põe o calendário no mês pedido (os testes de tela não dependem da data de hoje).
    #[cfg(test)]
    pub fn ir_para(&mut self, year: i32, month: u32) {
        self.month = Some((year, month));
    }

    /// O mês mostrado; `None` antes do primeiro desenho.
    #[cfg(test)]
    pub fn mes(&self) -> Option<(i32, u32)> {
        self.month
    }

    /// Quantas vezes o cache foi refeito desde o início (os testes conferem que não refaz a cada quadro).
    #[cfg(test)]
    pub fn reconstrucoes(&self) -> u32 {
        self.reconstrucoes
    }
}

/// Cria a pasta das diárias e as pastas acima dela, quando não existem (o Obsidian faz o mesmo).
/// Usa `Vault::create_folder`, a criação de pasta do explorador, que também registra a pasta na lista
/// de pastas do cofre; sem isso a pasta criada pelo clique só aparece depois de reabrir o cofre.
pub fn criar_pasta_das_diarias(config: &Config, vault: &mut Vault) -> rustidian::vault::Result<()> {
    let mut acumulada = PathBuf::new();
    for parte in Path::new(config.daily.folder.trim()).components() {
        acumulada.push(parte);
        if !vault.root.join(&acumulada).is_dir() {
            vault.create_folder(&acumulada)?;
        }
    }
    Ok(())
}

/// O que o calendário precisa saber do app neste quadro. `today` vem de fora para os testes.
pub struct Input<'a> {
    pub vault: Option<&'a Vault>,
    pub config: &'a Config,
    pub today: NaiveDate,
    /// O caminho da aba ativa, relativo ao cofre, para marcar a diária aberta.
    pub active: Option<&'a Path>,
}

/// Desenha o calendário no painel e devolve o que o dono pediu (abrir ou criar uma diária).
pub fn show(ui: &mut Ui, calendar: &mut Calendar, input: &Input<'_>) -> Option<Action> {
    let hoje = input.today;
    let mut mes = calendar.month.unwrap_or((hoje.year(), hoje.month()));
    let mut passo = 0;
    ui.horizontal(|ui| {
        if seta(ui, true, t("Previous month")) {
            passo = -1;
        }
        let largura =
            (ui.available_width() - theme::space::CONTROL - ui.spacing().item_spacing.x).max(0.0);
        ui.allocate_ui_with_layout(
            vec2(largura, theme::space::CONTROL),
            Layout::centered_and_justified(egui::Direction::LeftToRight),
            |ui| {
                ui.label(RichText::new(format!("{} de {}", nome_do_mes(mes.1), mes.0)).strong());
            },
        );
        if seta(ui, false, t("Next month")) {
            passo = 1;
        }
    });
    if passo != 0 {
        mes = mes_vizinho(mes.0, mes.1, passo);
    }
    calendar.month = Some(mes);
    calendar.refresh(input.vault, input.config, mes);
    let cache = calendar.cache.as_ref()?;

    let celula = (ui.available_width() / 7.0)
        .floor()
        .clamp(CELULA_MIN, CELULA_MAX);
    let mut acao = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        for dia in DIAS {
            let (casa, _) = ui.allocate_exact_size(vec2(celula, theme::space::ROW), Sense::hover());
            ui.painter().text(
                casa.center(),
                Align2::CENTER_CENTER,
                t(dia),
                FontId::proportional(TEXTO),
                ui.visuals().weak_text_color(),
            );
        }
    });
    for semana in semanas(mes.0, mes.1) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for casa in semana {
                match casa.and_then(|dia| NaiveDate::from_ymd_opt(mes.0, mes.1, dia)) {
                    Some(data) => {
                        if let Some(nova) = dia_cell(ui, celula, input, cache, data) {
                            acao = Some(nova);
                        }
                    }
                    None => {
                        let _ =
                            ui.allocate_exact_size(vec2(celula, theme::space::ROW), Sense::hover());
                    }
                }
            }
        });
    }

    let mut pediu_hoje = false;
    ui.horizontal(|ui| {
        pediu_hoje = ui.button(t("Today")).clicked();
    });
    if pediu_hoje {
        calendar.month = Some((hoje.year(), hoje.month()));
    }
    if !cache.configurado {
        ui.label(
            RichText::new(t("Configure daily notes to create from the calendar"))
                .size(TEXTO)
                .weak(),
        );
    }
    acao
}

/// Uma casa do dia: abre a diária que existe; a que falta só é criada quando as diárias estão
/// configuradas. Os dias sem nota e sem configuração não respondem ao clique.
fn dia_cell(
    ui: &mut Ui,
    celula: f32,
    input: &Input<'_>,
    cache: &Cache,
    data: NaiveDate,
) -> Option<Action> {
    let nota = cache.dias.get(&data);
    let aberta = nota.is_some() && nota.map(PathBuf::as_path) == input.active;
    let clicavel = nota.is_some() || cache.configurado;
    let sense = if clicavel {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (casa, resposta) = ui.allocate_exact_size(vec2(celula, theme::space::ROW), sense);
    let rotulo = rotulo_do_dia(data, nota.is_some());
    resposta
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, clicavel, aberta, &rotulo));

    let area = casa.shrink(1.0);
    let raio = CornerRadius::same(4);
    let cor_destaque = theme::accent(ui);
    let pintor = ui.painter();
    if aberta {
        pintor.rect_filled(area, raio, ui.visuals().selection.bg_fill);
    } else if clicavel && resposta.hovered() {
        pintor.rect_filled(area, raio, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    if data == input.today {
        pintor.rect_stroke(
            area,
            raio,
            Stroke::new(1.5, cor_destaque),
            egui::StrokeKind::Inside,
        );
    }
    let cor = if aberta {
        ui.visuals().strong_text_color()
    } else if clicavel || nota.is_some() {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    // O número fica no centro da casa em todos os dias: o ponto não o empurra.
    let numero = pintor.text(
        casa.center(),
        Align2::CENTER_CENTER,
        data.day().to_string(),
        FontId::proportional(TEXTO),
        cor,
    );
    #[cfg(test)]
    ui.ctx().data_mut(|dados| {
        dados.insert_temp(egui::Id::unique(("calendario-numero", data)), numero);
    });
    let _ = numero;
    if nota.is_some() {
        pintor.circle_filled(
            pos2(casa.center().x, casa.bottom() - 3.0),
            1.8,
            cor_destaque,
        );
    }

    let clicado = resposta.clicked();
    let dica = if nota.is_some() {
        t("Open the daily note")
    } else if cache.configurado {
        t("Create the daily note")
    } else {
        ""
    };
    if !dica.is_empty() {
        resposta.on_hover_text(dica);
    }
    if !clicado {
        return None;
    }
    let nova_aba = ui.input(|entrada| entrada.modifiers.command);
    match nota {
        Some(path) => Some(Action::Open {
            path: path.clone(),
            new_tab: nova_aba,
        }),
        None if cache.configurado => Some(Action::Create {
            date: data,
            new_tab: nova_aba,
        }),
        None => None,
    }
}

/// A seta ‹ ou › desenhada, para não depender de a fonte ter o caractere.
fn seta(ui: &mut Ui, anterior: bool, dica: &str) -> bool {
    let (casa, resposta) = ui.allocate_exact_size(
        vec2(theme::space::CONTROL, theme::space::CONTROL),
        Sense::click(),
    );
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, dica));
    let ativo = resposta.hovered();
    if ativo {
        ui.painter().rect_filled(
            casa,
            CornerRadius::same(4),
            ui.visuals().widgets.hovered.weak_bg_fill,
        );
    }
    let cor = if ativo {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let c = casa.center();
    let pontos = if anterior {
        vec![c + vec2(2.5, -4.0), c + vec2(-2.5, 0.0), c + vec2(2.5, 4.0)]
    } else {
        vec![
            c + vec2(-2.5, -4.0),
            c + vec2(2.5, 0.0),
            c + vec2(-2.5, 4.0),
        ]
    };
    ui.painter().add(Shape::line(pontos, Stroke::new(1.5, cor)));
    let clicado = resposta.clicked();
    resposta.on_hover_text(dica);
    clicado
}

/// O nome acessível de um dia, como "3 de novembro de 2026", com ", com nota diária" quando tem.
fn rotulo_do_dia(data: NaiveDate, com_nota: bool) -> String {
    let base = format!(
        "{} de {} de {}",
        data.day(),
        nome_do_mes(data.month()).to_lowercase(),
        data.year()
    );
    if com_nota {
        format!("{base}, {}", t("Daily note exists"))
    } else {
        base
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustidian::note_aids::Daily;

    fn com_diaria(folder: &str, format: &str) -> Config {
        Config {
            daily: Daily {
                folder: folder.into(),
                format: format.into(),
                ..Daily::default()
            },
            ..Config::default()
        }
    }

    #[test]
    fn novembro_de_2026_comeca_no_domingo() {
        let semanas = semanas(2026, 11);
        assert_eq!(semanas.len(), 5);
        assert_eq!(
            semanas[0],
            [
                Some(1),
                Some(2),
                Some(3),
                Some(4),
                Some(5),
                Some(6),
                Some(7)
            ]
        );
        assert_eq!(
            semanas[4],
            [Some(29), Some(30), None, None, None, None, None]
        );
    }

    #[test]
    fn agosto_de_2026_comeca_no_sabado() {
        let semanas = semanas(2026, 8);
        assert_eq!(semanas.len(), 6);
        assert_eq!(semanas[0], [None, None, None, None, None, None, Some(1)]);
        assert_eq!(
            semanas[5],
            [Some(30), Some(31), None, None, None, None, None]
        );
    }

    #[test]
    fn fevereiro_de_2028_e_bissexto_e_comeca_na_terca() {
        assert_eq!(dias_do_mes(2028, 2), 29);
        let semanas = semanas(2028, 2);
        assert_eq!(semanas.len(), 5);
        assert_eq!(
            semanas[0],
            [None, None, Some(1), Some(2), Some(3), Some(4), Some(5)]
        );
        assert_eq!(
            semanas[4],
            [Some(27), Some(28), Some(29), None, None, None, None]
        );
    }

    #[test]
    fn fevereiro_de_2027_nao_e_bissexto_e_dezembro_tem_31() {
        assert_eq!(dias_do_mes(2027, 2), 28);
        assert_eq!(dias_do_mes(2026, 12), 31);
    }

    #[test]
    fn mes_vizinho_atravessa_o_ano() {
        assert_eq!(mes_vizinho(2026, 12, 1), (2027, 1));
        assert_eq!(mes_vizinho(2026, 1, -1), (2025, 12));
        assert_eq!(mes_vizinho(2026, 11, -1), (2026, 10));
        assert_eq!(mes_vizinho(2026, 11, 0), (2026, 11));
    }

    #[test]
    fn nomes_dos_meses_em_portugues() {
        assert_eq!(nome_do_mes(11), "Novembro");
        assert_eq!(nome_do_mes(3), "Março");
    }

    #[test]
    fn dias_com_diaria_saem_dos_caminhos_do_mes_pedido() {
        let config = com_diaria("Diario", "YYYY-MM-DD");
        let notas = [
            "Diario/2026-11-03.md",
            "Diario/2026-11-05.md",
            "Diario/2026-12-01.md",
            "Diario/Ontem.md",
            "Diario/2026-13-45.md",
            "Diario/2026-11-07.txt",
            "Diario/sub/2026-11-08.md",
            "Arquivo/2026-11-09.md",
            "Diario/2026-11-10#Tarefas.md",
            "2026-11-11.md",
        ];
        let dias = dias_com_diaria(&config, notas.map(Path::new), 2026, 11);
        assert_eq!(
            dias.keys().map(|day| day.day()).collect::<Vec<_>>(),
            vec![3, 5]
        );
        assert_eq!(
            dias[&NaiveDate::from_ymd_opt(2026, 11, 3).unwrap()],
            Path::new("Diario/2026-11-03.md")
        );
    }

    #[test]
    fn sem_pasta_as_diarias_ficam_na_raiz_do_cofre() {
        let config = com_diaria("", "YYYY-MM-DD");
        let notas = ["2026-11-03.md", "Diario/2026-11-04.md"];
        let dias = dias_com_diaria(&config, notas.map(Path::new), 2026, 11);
        assert_eq!(
            dias.keys().map(|day| day.day()).collect::<Vec<_>>(),
            vec![3]
        );
    }

    #[test]
    fn formato_com_barras_procura_nas_subpastas_da_diaria() {
        let config = com_diaria("Diario", "YYYY/MM/DD");
        let notas = ["Diario/2026/11/03.md", "Diario/2026-11-05.md"];
        let dias = dias_com_diaria(&config, notas.map(Path::new), 2026, 11);
        assert_eq!(
            dias.keys().map(|day| day.day()).collect::<Vec<_>>(),
            vec![3]
        );
    }
}
