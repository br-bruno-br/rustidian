// A barra de formatação (ver ui/barra.rs). Roda enquanto a tela da nota está aberta.
//
// Regras que valem para tudo aqui:
// - tocar na barra não tira o foco nem a seleção do texto (`preventDefault` no ponteiro);
// - o texto só muda no trecho pedido, por `execCommand`, para o desfazer do campo continuar;
// - se o texto mudou enquanto a resposta vinha, nada é aplicado.
if (window.__barraOff) window.__barraOff();

const LIMITE = 3 * 1024 * 1024; // logica::leitura::LIMITE_IMAGEM
const LIMITE_ENTRADA = 30 * 1024 * 1024;
const TIPOS = ['image/png', 'image/jpeg', 'image/gif', 'image/webp'];
// Linha de lista, tarefa ou citação: só nelas o Enter passa pelo Rust.
const ITEM = /^[ \t]*(?:(?:> ?)*(?:[-+*]|\d+[.)])[ \t]|>)/;

let n = 0;
let pendente = null;
let relogio = 0;
let aplicando = false;
let painel = null;
let vivo = true;
const tocados = new WeakSet();

const campo = () => document.querySelector('textarea.editor');
const todos = (seletor) => Array.from(document.querySelectorAll(seletor));
const avisar = (msg) => dioxus.send({ t: 'aviso', msg });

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

function fecharPainel() {
  painel = null;
  todos('.painel').forEach((p) => { p.hidden = true; });
  todos('.barra [aria-expanded]').forEach((b) => b.setAttribute('aria-expanded', 'false'));
}

// O painel entra no lugar do teclado; a seleção fica guardada no campo.
function alternarPainel(nome, botao, ta) {
  if (painel === nome) {
    fecharPainel();
    focar(ta);
    return;
  }
  fecharPainel();
  preparar(ta);
  ta.blur();
  painel = nome;
  const alvo = document.querySelector('.painel[data-painel="' + nome + '"]');
  if (alvo) {
    alvo.hidden = false;
    alvo.scrollTop = 0;
  }
  botao.setAttribute('aria-expanded', 'true');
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
  pendente = pedido;
  relogio = setTimeout(() => desistir(pedido), espera || 2000);
  dioxus.send(pedido);
}

// Sem resposta: um Enter nunca se perde.
function desistir(pedido) {
  if (pendente !== pedido) return;
  pendente = null;
  if (pedido.t === 'enter') quebrar();
}

function quebrar() {
  const ta = campo();
  if (!ta) return;
  focar(ta);
  trocar(ta, ta.value, { ini: ta.selectionStart, fim: ta.selectionEnd, novo: '\n' });
}

// Troca só o trecho `ini..fim` de `antes` por `novo`.
function trocar(ta, antes, m) {
  const esperado = antes.slice(0, m.ini) + m.novo + antes.slice(m.fim);
  if (esperado === antes) return;
  aplicando = true;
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
  aplicando = false;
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
  if (!ta) return;
  const mesmo = ta.value === pedido.texto;
  if (pedido.t === 'enter') {
    const parado = ta.selectionStart === pedido.ini && ta.selectionEnd === pedido.fim;
    if (mesmo && parado && resposta.m) aplicar(ta, pedido.texto, resposta.m);
    else quebrar();
    return;
  }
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
  const ta = campo();
  if (!ta) return;
  focar(ta);
  if (ta.value === onde.texto) ta.setSelectionRange(onde.ini, onde.fim);
  clearTimeout(relogio);
  pendente = null;
  pedir({ t: 'imagem', dados, reduzida }, ta, 20000);
}

// O campo de arquivo fica fora da árvore do Dioxus: no Android ele engole o clique nos campos
// dele e devolve nada. Fora dela, quem abre a galeria é a própria WebView.
function escolherImagem(ta) {
  preparar(ta);
  const onde = { texto: ta.value, ini: ta.selectionStart, fim: ta.selectionEnd };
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

const aoClicar = (e) => {
  if (!daBarra(e)) return;
  const botao = e.target.closest('button');
  const ta = campo();
  if (!botao || !ta) return;
  if (botao.dataset.acao) {
    fecharPainel();
    focar(ta);
    pedir({ t: 'acao', a: botao.dataset.acao }, ta);
    return;
  }
  switch (botao.dataset.cmd) {
    case 'mais':
    case 'virar':
      alternarPainel(botao.dataset.cmd, botao, ta);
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
      escolherImagem(ta);
      break;
    case 'desfazer':
      fecharPainel();
      focar(ta);
      document.execCommand('undo');
      break;
    case 'refazer':
      fecharPainel();
      focar(ta);
      document.execCommand('redo');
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

// Enter em lista, tarefa ou citação. Durante a composição do teclado, não se mexe.
const antesDeDigitar = (e) => {
  if (aplicando || pendente || e.isComposing || !e.cancelable) return;
  const quebra = e.inputType === 'insertLineBreak' || e.inputType === 'insertParagraph'
    || (e.inputType === 'insertText' && e.data === '\n');
  const ta = campo();
  if (!quebra || !ta || e.target !== ta) return;
  const antes = ta.value.slice(0, ta.selectionStart);
  if (!ITEM.test(antes.slice(antes.lastIndexOf('\n') + 1))) return;
  e.preventDefault();
  tocados.add(ta);
  pedir({ t: 'enter' }, ta, 1000);
};

const ouvintes = [
  ['pointerdown', segurar],
  ['mousedown', segurar],
  ['contextmenu', segurar],
  ['click', aoClicar],
  ['focusin', aoFocar],
  ['beforeinput', antesDeDigitar],
];
ouvintes.forEach(([nome, f]) => document.addEventListener(nome, f, true));
window.__barraOff = () => {
  vivo = false;
  clearTimeout(relogio);
  ouvintes.forEach(([nome, f]) => document.removeEventListener(nome, f, true));
  todos('.barra-arquivo').forEach((e) => e.remove());
};

while (vivo) {
  const resposta = await dioxus.recv();
  if (vivo) receber(resposta);
}
