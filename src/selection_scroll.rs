//! Conceitos dez, item 4: rolagem automática ao arrastar a seleção. Segurar o botão do mouse e
//! arrastar a seleção de texto para além da borda de cima ou de baixo do documento faz a nota
//! rolar sozinha enquanto o ponteiro estiver lá fora, mais rápido quanto mais longe. Sem isso o
//! egui só rola quando o mouse se mexe, e a seleção com o mouse parado na borda não anda.
//!
//! A conta do deslocamento é uma função pura (`deslocamento`); o estado só guarda o deslocamento
//! pedido no quadro N, que vale no quadro N+1 (antes de desenhar a área de rolagem, junto do
//! resto do que mexe no deslocamento, como a sessão restaurada e o arrasto pelo botão do meio).
//! Nada vai para a memória do egui: o sinal "arrastando uma seleção do editor" é lido do próprio
//! egui a cada quadro.

use eframe::egui::{self, Id, Rect, ScrollArea};

/// Quanto por dentro de cada borda a rolagem já começa (pontos da tela, não linhas: vale igual
/// com zoom ou fonte grande).
const BAND: f32 = 30.0;
/// Quanto além da borda a velocidade chega ao máximo.
const RAMP: f32 = 100.0;
/// A velocidade máxima, em pontos por segundo.
const MAX_SPEED: f32 = 600.0;
/// O maior tempo de quadro contado: depois de uma travada o texto não pula.
const MAX_DT: f32 = 0.05;

/// Quanto rolar neste quadro (positivo rola para baixo). Zero na faixa segura; cresce linear
/// de `BAND` por dentro da borda até `RAMP` além dela, e tampa em `MAX_SPEED`. Área visível
/// curta demais para as duas faixas não rola.
pub fn deslocamento(topo: f32, base: f32, ponteiro_y: f32, dt: f32) -> f32 {
    if base - topo <= 2.0 * BAND || dt.is_nan() || dt <= 0.0 || !ponteiro_y.is_finite() {
        return 0.0;
    }
    let cheio = BAND + RAMP;
    let (sinal, distancia) = if ponteiro_y < topo + BAND {
        (-1.0, topo + BAND - ponteiro_y)
    } else if ponteiro_y > base - BAND {
        (1.0, ponteiro_y - (base - BAND))
    } else {
        return 0.0;
    };
    sinal * MAX_SPEED * (distancia / cheio).min(1.0) * dt
}

#[derive(Default)]
pub struct SelectionScroll {
    /// O deslocamento pedido no quadro anterior, para a área de rolagem de `.0`.
    desired: Option<(Id, f32)>,
}

impl SelectionScroll {
    /// Antes de desenhar a área de rolagem: aplica o pedido do quadro anterior, se ainda se
    /// arrasta a seleção (soltar o botão para no mesmo quadro).
    pub fn apply(&mut self, ctx: &egui::Context, id: Id, area: ScrollArea) -> ScrollArea {
        let Some((owner, offset)) = self.desired.take() else {
            return area;
        };
        if owner != id || !ctx.input(|input| input.pointer.primary_down()) {
            return area;
        }
        area.vertical_scroll_offset(offset)
    }

    /// Depois de desenhar: se a seleção do editor `editor` está sendo arrastada com o ponteiro
    /// fora da faixa segura, guarda o deslocamento do próximo quadro e pede a repintura. Só
    /// repinta enquanto o deslocamento muda de verdade (no fim do documento, parado na borda,
    /// não repinta).
    pub fn after_show<R>(
        &mut self,
        ctx: &egui::Context,
        editor: Id,
        output: &egui::scroll_area::ScrollAreaOutput<R>,
    ) {
        self.desired = None;
        if ctx.dragged_id() != Some(editor) {
            return;
        }
        let (pointer, dt) = ctx.input(|input| (input.pointer.latest_pos(), input.stable_dt));
        let Some(pointer) = pointer else {
            return;
        };
        let rect: Rect = output.inner_rect;
        let step = deslocamento(rect.top(), rect.bottom(), pointer.y, dt.min(MAX_DT));
        if step == 0.0 {
            return;
        }
        let offset = output.state.clamped_offset().y;
        let maximum = (output.content_size.y - rect.height()).max(0.0);
        let wanted = (offset + step).clamp(0.0, maximum);
        if (wanted - offset).abs() > 0.01 {
            self.desired = Some((output.id, wanted));
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOPO: f32 = 100.0;
    const BASE: f32 = 700.0;
    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn no_meio_nao_rola() {
        for y in [TOPO + BAND, 400.0, BASE - BAND] {
            assert_eq!(deslocamento(TOPO, BASE, y, DT), 0.0, "y = {y}");
        }
    }

    #[test]
    fn sobe_nas_duas_bordas_e_e_simetrica() {
        let mut anterior = 0.0;
        for fora in [1.0, 10.0, 30.0, 60.0, 100.0] {
            let baixo = deslocamento(TOPO, BASE, BASE - BAND + fora, DT);
            let cima = deslocamento(TOPO, BASE, TOPO + BAND - fora, DT);
            assert!(baixo > anterior, "cresce com a distância ({fora})");
            assert!(cima < 0.0, "cima rola para cima");
            assert!((baixo + cima).abs() < 1e-4, "simétrica ({fora})");
            anterior = baixo;
        }
    }

    #[test]
    fn dt_zero_ou_invalido_nao_rola() {
        assert_eq!(deslocamento(TOPO, BASE, 900.0, 0.0), 0.0);
        assert_eq!(deslocamento(TOPO, BASE, 900.0, -1.0), 0.0);
        assert_eq!(deslocamento(TOPO, BASE, 900.0, f32::NAN), 0.0);
        assert_eq!(deslocamento(TOPO, BASE, f32::NAN, DT), 0.0);
    }

    #[test]
    fn area_curta_demais_nao_rola() {
        assert_eq!(deslocamento(0.0, 2.0 * BAND, 500.0, DT), 0.0);
        assert_eq!(deslocamento(0.0, 20.0, -50.0, DT), 0.0);
    }

    #[test]
    fn tampa_na_velocidade_maxima() {
        let cheia = deslocamento(TOPO, BASE, BASE + RAMP, 1.0);
        assert!((cheia - MAX_SPEED).abs() < 1e-3);
        assert_eq!(deslocamento(TOPO, BASE, BASE + 5000.0, 1.0), cheia);
        assert_eq!(deslocamento(TOPO, BASE, TOPO - 5000.0, 1.0), -cheia);
    }
}
