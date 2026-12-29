// A barra de formatação (ver ui/barra.rs). Roda enquanto a tela da nota está aberta; `enter.js`
// vem antes, no mesmo script.
//
// Regras que valem para tudo aqui:
// - tocar na barra não tira o foco nem a seleção do texto (`preventDefault` no ponteiro);
// - o texto só muda no trecho pedido, por `execCommand`, para o desfazer do campo continuar;
// - se o texto mudou enquanto a resposta vinha, nada é aplicado;
// - o Enter é aplicado na hora, onde foi dado, sem esperar o Rust.
if (window.__barraOff) window.__barraOff();

const LIMITE = 3 * 1024 * 1024; // logica::leitura::LIMITE_IMAGEM
const LIMITE_ENTRADA = 30 * 1024 * 1024;
const TIPOS = ['image/png', 'image/jpeg', 'image/gif', 'image/webp'];
// Linha de lista, tarefa ou citação: só nelas vale a pena olhar o Enter.
const ITEM = /^[ \t]*(?:(?:> ?)*(?:[-+*]|\d+[.)])[ \t]|>)/;
// Acima disto o `execCommand` leva segundos no celular (~1 ms por linha no computador).
const LINHAS_DE_UMA_VEZ = 300;

let n = 0;
let pendente = null;
let relogio = 0;
let aplicando = false;
let compondo = false;
let painel = null;
let vivo = true;
// A última troca grande, que o desfazer do campo não alcança.
let grande = null;
const avisados = new WeakSet(); // o aviso da troca grande sai uma vez por nota
const tocados = new WeakSet();

const campo = () => document.querySelector('textarea.editor');
const todos = (seletor) => Array.from(document.querySelectorAll(seletor));
const avisar = (msg) => (window.__avisoSolto ? window.__avisoSolto(msg) : dioxus.send({ t: 'aviso', msg }));

// O Voltar do Android com um painel aberto fecha só o painel. Quem ouve o `popstate` é a ponte
// (ui/ponte.rs), que pergunta aqui antes de avisar o Rust. Fica instalado uma vez: a entrada do
// histórico pode ser desfeita depois que a tela já saiu.
const voltar = window.__painel || (window.__painel = {
  aberto: false,
  engolir: 0,
  fechar: null,
  // `true` se este `popstate` era do painel.
  consumir() {
    if (this.engolir) {
      this.engolir--;
      return true;
    }
    if (!this.aberto) return false;
    this.aberto = false;
    if (this.fechar) this.fechar();
    return true;
  },
});

// Num campo em que o dono nunca tocou, a ação vale no fim do texto, não no começo.
function preparar(ta) {
  if (!tocados.has(ta) && document.activeElement !== ta && !ta.selectionStart && !ta.selectionEnd) {
    ta.setSelectionRange(ta.value.length, ta.value.length);
  }
  tocados.add(ta);
}

// O campo guarda a própria seleção: devolver o foco devolve o lugar.
function focar(ta) {
  preparar(ta);
  if (document.activeElement !== ta) ta.focus();
}

// Palavra sublinhada pelo teclado (composição): sair e voltar no mesmo gesto a confirma sem
// fechar o teclado. Sem isto a tecla seguinte a substituiria.
function encerrarComposicao(ta) {
  if (!compondo || document.activeElement !== ta) return;
  ta.blur();
  ta.focus();
  compondo = false;
}

function esconderPaineis() {
  painel = null;
  todos('.painel').forEach((p) => { p.hidden = true; });
  todos('.barra [aria-expanded]').forEach((b) => b.setAttribute('aria-expanded', 'false'));
}

function fecharPainel() {
  esconderPaineis();
  if (voltar.aberto) {
    voltar.aberto = false;
    voltar.engolir++;
    history.back();
  }
}
voltar.fechar = esconderPaineis;

// O painel entra no lugar do teclado; a seleção fica guardada no campo.
function alternarPainel(nome, botao, ta) {
  if (painel === nome) {
    fecharPainel();
    focar(ta);
    return;
  }
  esconderPaineis();
  preparar(ta);
  ta.blur();
  painel = nome;
  const alvo = document.querySelector('.painel[data-painel="' + nome + '"]');
  if (alvo) {
    alvo.hidden = false;
    alvo.scrollTop = 0;
  }
  botao.setAttribute('aria-expanded', 'true');
  if (!voltar.aberto) {
    history.pushState({ painel: true }, '');
    voltar.aberto = true;
  }
}

function mostrarFaixa(nome) {
  todos('.barra .faixa').forEach((f) => {
    f.hidden = f.dataset.faixa !== nome;
    f.scrollLeft = 0;
  });
}

function pedir(pedido, ta, espera) {
  if (pendente) return;
  pedido.id = ++n;
  pedido.texto = ta.value;
  pedido.ini = ta.selectionStart;
  pedido.fim = ta.selectionEnd;
  dioxus.send({ ...pedido });
  pedido.ta = ta;
  pendente = pedido;
  relogio = setTimeout(() => {
    if (pendente === pedido) pendente = null;
  }, espera || 8000);
}

function trocarDireto(ta, ini, fim, novo) {
  ta.setRangeText(novo, ini, fim, 'end');
  ta.dispatchEvent(new Event('input', { bubbles: true }));
}

// Troca só o trecho `ini..fim` de `antes` por `novo`.
function trocar(ta, antes, m) {
  const esperado = antes.slice(0, m.ini) + m.novo + antes.slice(m.fim);
  if (esperado === antes) return;
  const texto = window.__texto;
  // Cada linha inserida geraria um `input`: seguramos e sai um só, com o trecho final.
  if (texto) texto.segurar();
  aplicando = true;
  if (m.novo.split('\n').length - 1 > LINHAS_DE_UMA_VEZ) {
    grande = { ta, antes, depois: esperado, ini: m.ini, velho: antes.slice(m.ini, m.fim), novo: m.novo, desfeita: false };
    trocarDireto(ta, m.ini, m.fim, m.novo);
    if (!avisados.has(ta)) {
      avisados.add(ta);
      avisar('Mudança grande: aplicada de uma vez. O Desfazer da barra volta esta mudança; o que foi digitado antes dela não volta mais.');
    }
  } else {
    ta.setSelectionRange(m.ini, m.fim);
    let feito = false;
    try {
      feito = m.novo
        ? document.execCommand('insertText', false, m.novo)
        : document.execCommand('delete');
    } catch (_) {
      feito = false;
    }
    if (!feito || ta.value !== esperado) {
      // Caminho reserva: desfaz o que tiver saído torto e troca o trecho direto.
      if (ta.value !== antes) document.execCommand('undo');
      if (ta.value === antes) ta.setRangeText(m.novo, m.ini, m.fim, 'end');
      else ta.value = esperado;
      ta.dispatchEvent(new Event('input', { bubbles: true }));
    }
  }
  aplicando = false;
  if (texto) texto.soltar(ta);
}

// Desfaz (ou refaz) a troca grande, se o texto está como ela deixou.
function voltarGrande(ta, refazer) {
  const g = grande;
  if (!g || g.ta !== ta || g.desfeita !== refazer) return false;
  if (ta.value !== (refazer ? g.antes : g.depois)) return false;
  const texto = window.__texto;
  if (texto) texto.segurar();
  if (refazer) trocarDireto(ta, g.ini, g.ini + g.velho.length, g.novo);
  else trocarDireto(ta, g.ini, g.ini + g.novo.length, g.velho);
  g.desfeita = !refazer;
  if (texto) texto.soltar(ta);
  return true;
}

function aplicar(ta, antes, m) {
  focar(ta);
  trocar(ta, antes, m);
  ta.setSelectionRange(m.sini, m.sfim);
}

function receber(resposta) {
  if (!pendente || resposta.id !== pendente.id) return;
  const pedido = pendente;
  pendente = null;
  clearTimeout(relogio);
  const ta = campo();
  if (!ta || ta !== pedido.ta) {
    if (resposta.nome) avisar('A imagem foi guardada como ' + resposta.nome + ', mas não entrou na nota.');
    return;
  }
  const mesmo = ta.value === pedido.texto;
  if (mesmo && resposta.m) {
    aplicar(ta, pedido.texto, resposta.m);
  } else if (!mesmo && resposta.nome) {
    // A imagem já está gravada e o texto mudou: pede a inserção de novo, no texto de agora.
    focar(ta);
    pedir({ t: 'anexo', nome: resposta.nome }, ta);
  }
}

function emBase64(blob) {
  return new Promise((ok, falha) => {
    const leitor = new FileReader();
    leitor.onload = () => ok(String(leitor.result).split(',')[1] || '');
    leitor.onerror = () => falha(leitor.error);
    leitor.readAsDataURL(blob);
  });
}

// Foto grande demais para a Leitura: vira um JPEG menor. A original fica na galeria.
async function reduzir(arquivo) {
  const url = URL.createObjectURL(arquivo);
  try {
    const imagem = new Image();
    imagem.src = url;
    await imagem.decode();
    for (const [lado, qualidade] of [[2560, 0.85], [2048, 0.8], [1600, 0.75]]) {
      const escala = Math.min(1, lado / Math.max(imagem.naturalWidth, imagem.naturalHeight));
      const tela = document.createElement('canvas');
      tela.width = Math.max(1, Math.round(imagem.naturalWidth * escala));
      tela.height = Math.max(1, Math.round(imagem.naturalHeight * escala));
      const pincel = tela.getContext('2d');
      pincel.fillStyle = '#fff';
      pincel.fillRect(0, 0, tela.width, tela.height);
      pincel.drawImage(imagem, 0, 0, tela.width, tela.height);
      const menor = await new Promise((ok) => tela.toBlob(ok, 'image/jpeg', qualidade));
      if (menor && menor.size <= LIMITE) return menor;
    }
    return null;
  } finally {
    URL.revokeObjectURL(url);
  }
}

const SAIU = 'A imagem não entrou: você saiu da nota antes de ela ficar pronta. Toque em imagem de novo.';
// A nota em que a imagem foi pedida ainda é a da tela?
const mesmaNota = (onde) => vivo && onde.ta.isConnected && campo() === onde.ta;

async function anexar(arquivo, onde) {
  if (arquivo.size > LIMITE_ENTRADA) {
    avisar('Imagem grande demais (mais de 30 MB). Não inseri.');
    return;
  }
  let blob = arquivo;
  let reduzida = false;
  if (arquivo.size > LIMITE || !TIPOS.includes(arquivo.type)) {
    if (arquivo.type === 'image/gif') {
      avisar('GIF com mais de 3 MB não cabe na nota. Não inseri.');
      return;
    }
    blob = await reduzir(arquivo);
    if (!blob) {
      avisar('Não consegui reduzir esta imagem para menos de 3 MB. Não inseri.');
      return;
    }
    reduzida = true;
  }
  const dados = await emBase64(blob);
  for (let i = 0; pendente && i < 100; i++) await new Promise((ok) => setTimeout(ok, 100));
  // Outra nota (ou a mesma recarregada): não se mexe em nada dela.
  if (!mesmaNota(onde)) {
    avisar(SAIU);
    return;
  }
  const ta = onde.ta;
  focar(ta);
  if (ta.value === onde.texto) ta.setSelectionRange(onde.ini, onde.fim);
  pedir({ t: 'imagem', dados, reduzida }, ta, 20000);
}

// O campo de arquivo fica fora da árvore do Dioxus: no Android ele engole o clique nos campos
// dele e devolve nada. Fora dela, quem abre a galeria é a própria WebView.
function escolherImagem(ta) {
  preparar(ta);
  const onde = { ta, texto: ta.value, ini: ta.selectionStart, fim: ta.selectionEnd };
  todos('.barra-arquivo').forEach((e) => e.remove());
  const entrada = document.createElement('input');
  entrada.type = 'file';
  entrada.accept = 'image/*';
  entrada.className = 'barra-arquivo';
  entrada.style.display = 'none';
  entrada.addEventListener('change', async () => {
    const arquivo = entrada.files && entrada.files[0];
    entrada.remove();
    if (!arquivo) return;
    try {
      await anexar(arquivo, onde);
    } catch (_) {
      avisar('Não consegui ler esta imagem. Não inseri.');
    }
  });
  document.body.appendChild(entrada);
  entrada.click();
}

const daBarra = (e) => e.target && e.target.closest && e.target.closest('.barra-area');

const segurar = (e) => {
  if (daBarra(e)) e.preventDefault();
};

const aoApertar = (e) => {
  if (daBarra(e)) e.preventDefault();
  // Tocar em outro lugar da tela (voltar, Ler, renomear) fecha o painel antes da ação.
  else if (painel && e.target !== campo()) fecharPainel();
};

const aoClicar = (e) => {
  if (!daBarra(e)) return;
  const botao = e.target.closest('button');
  const ta = campo();
  if (!botao || !ta) return;
  const { acao, cmd } = botao.dataset;
  if (acao) {
    fecharPainel();
    focar(ta);
    encerrarComposicao(ta);
    pedir({ t: 'acao', a: acao }, ta);
    return;
  }
  switch (cmd) {
    case 'mais':
    case 'virar':
      alternarPainel(cmd, botao, ta);
      break;
    case 'marcas':
      fecharPainel();
      mostrarFaixa('marcas');
      break;
    case 'principal':
      mostrarFaixa('principal');
      break;
    case 'imagem':
      fecharPainel();
      encerrarComposicao(ta);
      escolherImagem(ta);
      break;
    case 'desfazer':
      fecharPainel();
      focar(ta);
      encerrarComposicao(ta);
      if (!voltarGrande(ta, false)) document.execCommand('undo');
      break;
    case 'refazer':
      fecharPainel();
      focar(ta);
      encerrarComposicao(ta);
      if (!voltarGrande(ta, true)) document.execCommand('redo');
      break;
    case 'teclado':
      fecharPainel();
      ta.blur();
      break;
  }
};

const aoFocar = (e) => {
  if (e.target === campo()) {
    tocados.add(e.target);
    fecharPainel();
  }
};

const aoCompor = (e) => { compondo = e.type !== 'compositionend'; };

// Enter em lista, tarefa ou citação. Durante a composição do teclado, não se mexe.
const antesDeDigitar = (e) => {
  if (aplicando || e.isComposing || !e.cancelable) return;
  const quebra = e.inputType === 'insertLineBreak' || e.inputType === 'insertParagraph'
    || (e.inputType === 'insertText' && e.data === '\n');
  const ta = campo();
  if (!quebra || !ta || e.target !== ta || ta.readOnly) return;
  const antes = ta.value.slice(0, ta.selectionStart);
  if (!ITEM.test(antes.slice(antes.lastIndexOf('\n') + 1))) return;
  const m = enterMarkdown(ta.value, ta.selectionStart, ta.selectionEnd);
  if (!m) return;
  e.preventDefault();
  tocados.add(ta);
  trocar(ta, ta.value, m);
  ta.setSelectionRange(m.sini, m.sfim);
};

// Reserva para quando o teclado cobre a tela em vez de encolhê-la: a tela encolhe aqui.
const visivel = window.visualViewport;
function medirTeclado() {
  const falta = visivel.scale < 1.01 ? Math.round(window.innerHeight - visivel.height - visivel.offsetTop) : 0;
  document.documentElement.style.setProperty('--sob-teclado', (falta > 60 ? falta : 0) + 'px');
}

const ouvintes = [
  ['pointerdown', aoApertar],
  ['mousedown', segurar],
  ['contextmenu', segurar],
  ['click', aoClicar],
  ['focusin', aoFocar],
  ['compositionstart', aoCompor],
  ['compositionend', aoCompor],
  ['beforeinput', antesDeDigitar],
];
ouvintes.forEach(([nome, f]) => document.addEventListener(nome, f, true));
if (visivel) visivel.addEventListener('resize', medirTeclado);
window.__barraOff = () => {
  vivo = false;
  clearTimeout(relogio);
  // A tela da nota está saindo com a imagem a caminho.
  if (pendente && (pendente.t === 'imagem' || pendente.t === 'anexo')) avisar(SAIU);
  pendente = null;
  fecharPainel();
  ouvintes.forEach(([nome, f]) => document.removeEventListener(nome, f, true));
  if (visivel) visivel.removeEventListener('resize', medirTeclado);
  document.documentElement.style.removeProperty('--sob-teclado');
  todos('.barra-arquivo').forEach((e) => e.remove());
};

// Até o Rust avisar (`fim`) que a tela saiu: sem isso o `recv` ficaria preso para sempre.
while (true) {
  const resposta = await dioxus.recv();
  if (!resposta || resposta.fim) break;
  if (vivo) receber(resposta);
}
