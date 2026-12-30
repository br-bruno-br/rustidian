//! A ponte com a WebView (JavaScript): o que o Rust não enxerga sozinho.
//!
//! - `popstate`: o botão Voltar do Android (ou `history.back()`) andou no histórico;
//! - visibilidade: o app foi para segundo plano (hora de gravar a nota e parar o ciclo
//!   periódico) ou voltou à tela (hora de sincronizar);
//! - tique: de 0,6 em 0,6 s, enquanto o app está na tela, para o salvamento automático
//!   conferir se o dono parou de digitar (o Rust não tem temporizador próprio aqui).

use dioxus::prelude::*;

/// Roda uma vez na vida do app; fica escutando e manda texto para o Rust.
pub const SCRIPT: &str = r#"
// Com um painel da barra aberto (ui/barra.js) o Voltar é dele, não do app.
window.addEventListener('popstate', () => {
  if (!window.__painel?.consumir()) dioxus.send('voltar');
});
document.addEventListener('visibilitychange', () => {
  dioxus.send(document.hidden ? 'oculto' : 'visivel');
});
window.addEventListener('pagehide', () => dioxus.send('oculto'));
setInterval(() => {
  if (!document.hidden) dioxus.send('tique');
}, 600);
"#;

/// Só enquanto a tela de Leitura está aberta: toques em link (`data-a`), em caixa de tarefa
/// (`data-t`), em trecho comentado (`data-c`, abre o cartão aqui mesmo) e em "Resolver"
/// (`data-r`) do HTML gerado por `logica::markdown`. O toque NUNCA segue o comportamento
/// padrão do navegador (`preventDefault` na captura) e qualquer `<a href>` que escapasse
/// também é barrado: a WebView não navega para fora. Ao sair da tela, `DESLIGAR_LEITURA`.
pub const SCRIPT_LEITURA: &str = r#"
if (window.__leituraOff) window.__leituraOff();
// Marcar uma tarefa redesenha o texto: o callout que o dono abriu ou fechou continua assim.
const abertos = new Map();
// (nome que não muda quando o texto é redesenhado, elemento)
const comNome = (seletor, nomeDe) => {
  const vistos = new Map();
  return Array.from(document.querySelectorAll(seletor), (e) => {
    const nome = nomeDe(e);
    const n = (vistos.get(nome) || 0) + 1;
    vistos.set(nome, n);
    return [n + ' ' + nome, e];
  });
};
const callouts = () => comNome('.leitura details.callout, .leitura details.colunas',
  (d) => (d.firstElementChild ? d.firstElementChild.textContent : ''));
// Os cartões de comentário que o dono abriu (o nome é o que está escrito neles).
const comentarios = new Set();
const cartoes = () => comNome('.leitura .cartao-comentario', (c) => c.textContent);
const alternarComentario = (numero) => {
  const achado = cartoes().find(([, c]) => c.dataset.k === numero);
  if (!achado) return;
  const [nome, cartao] = achado;
  cartao.hidden = !cartao.hidden;
  if (cartao.hidden) {
    comentarios.delete(nome);
    return;
  }
  comentarios.add(nome);
  // Dentro de um bloco recolhido o cartão não apareceria.
  for (let d = cartao.closest('details'); d; d = d.parentElement.closest('details')) d.open = true;
  cartao.scrollIntoView({ block: 'nearest' });
};
const aoAbrir = (e) => {
  const achado = callouts().find(([, d]) => d === e.target);
  if (achado) abertos.set(achado[0], e.target.open);
};
const olho = new MutationObserver(() => {
  callouts().forEach(([chave, d]) => {
    if (abertos.has(chave) && d.open !== abertos.get(chave)) d.open = abertos.get(chave);
  });
  cartoes().forEach(([chave, c]) => {
    if (comentarios.has(chave)) c.hidden = false;
  });
});
document.addEventListener('toggle', aoAbrir, true);
olho.observe(document.body, { childList: true, subtree: true });
const aoTocar = (e) => {
  const alvo = e.target && e.target.closest ? e.target : null;
  if (!alvo) return;
  // O mais de dentro: um link dentro de um trecho comentado continua sendo link.
  const achado = alvo.closest('[data-t], [data-r], [data-a], [data-c]');
  const ancora = alvo.closest('a');
  if (achado || ancora) e.preventDefault();
  if (!achado) return;
  const { t, r, a, c, v } = achado.dataset;
  if (t !== undefined) dioxus.send('t' + t);
  // Com a versão da página: um toque de página já trocada não vale.
  else if (r !== undefined) dioxus.send('r' + r + '.' + v);
  else if (a !== undefined) dioxus.send('a' + a);
  else alternarComentario(c);
};
document.addEventListener('click', aoTocar, true);
window.__leituraOff = () => {
  document.removeEventListener('click', aoTocar, true);
  document.removeEventListener('toggle', aoAbrir, true);
  olho.disconnect();
};
"#;

pub const DESLIGAR_LEITURA: &str = "if (window.__leituraOff) window.__leituraOff();";

/// O que um toque na Leitura pediu (o número indexa `Pagina::alvos`, `tarefas` ou `comentarios`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toque {
    Alvo(usize),
    Tarefa(usize),
    /// "Resolver" no cartão de um comentário: o número dele e a versão da página tocada.
    Resolver(usize, u64),
}

/// Lê a mensagem do `SCRIPT_LEITURA` (`a3`, `t0`, `r1.9`). Qualquer outra coisa é ignorada.
pub fn interpretar_toque(mensagem: &str) -> Option<Toque> {
    let numero = |resto: &str| {
        (!resto.is_empty() && resto.bytes().all(|b| b.is_ascii_digit()))
            .then(|| resto.parse().ok())
            .flatten()
    };
    match mensagem.split_at_checked(1)? {
        ("a", n) => numero(n).map(Toque::Alvo),
        ("t", n) => numero(n).map(Toque::Tarefa),
        ("r", resto) => {
            let (n, versao) = resto.split_once('.')?;
            let versao = versao
                .bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| versao.parse::<u64>().ok());
            Some(Toque::Resolver(numero(n)?, versao.flatten()?))
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Evento {
    /// O histórico voltou uma entrada.
    Voltou,
    /// O app saiu da tela (segundo plano, tela bloqueada, outro app).
    Oculto,
    /// O app voltou à tela.
    Visivel,
    /// Passou um intervalo; confira o salvamento automático.
    Tique,
}

pub fn interpretar(mensagem: &str) -> Option<Evento> {
    match mensagem {
        "voltar" => Some(Evento::Voltou),
        "oculto" => Some(Evento::Oculto),
        "visivel" => Some(Evento::Visivel),
        "tique" => Some(Evento::Tique),
        _ => None,
    }
}

/// Acrescenta uma entrada ao histórico (mesma URL): é ela que o Voltar do Android consome.
pub fn empurrar_historico() {
    let _ = document::eval("history.pushState({}, '');");
}

/// Volta uma entrada do histórico (dispara `popstate`).
pub fn voltar_historico() {
    let _ = document::eval("history.back();");
}

/// Seleciona o texto do campo do diálogo aberto (para trocar o nome de uma vez).
pub fn selecionar_campo_do_dialogo() {
    let _ = document::eval(
        "const c = document.querySelector('.dialogo input'); if (c) { c.focus(); c.select(); }",
    );
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mensagens_conhecidas() {
        assert_eq!(interpretar("voltar"), Some(Evento::Voltou));
        assert_eq!(interpretar("oculto"), Some(Evento::Oculto));
        assert_eq!(interpretar("visivel"), Some(Evento::Visivel));
        assert_eq!(interpretar("tique"), Some(Evento::Tique));
        assert_eq!(interpretar("outra"), None);
    }

    #[test]
    fn toques_da_leitura() {
        assert_eq!(interpretar_toque("a0"), Some(Toque::Alvo(0)));
        assert_eq!(interpretar_toque("a12"), Some(Toque::Alvo(12)));
        assert_eq!(interpretar_toque("t3"), Some(Toque::Tarefa(3)));
        assert_eq!(
            interpretar_toque("r2.18446744073709551615"),
            Some(Toque::Resolver(2, u64::MAX))
        );
        for sem_versao in ["r2", "r2.", "r.5", "r2.x", "r2.-1", "r2.+1"] {
            assert_eq!(interpretar_toque(sem_versao), None, "{sem_versao:?}");
        }
        for ruim in [
            "",
            "a",
            "t",
            "x1",
            "a-1",
            "a1x",
            "a 1",
            "voltar",
            "ç1",
            "a99999999999999999999",
        ] {
            assert_eq!(interpretar_toque(ruim), None, "{ruim:?}");
        }
    }
}
