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
// Quantos desfazeres do campo ainda podem ser refeitos. Depois de uma troca grande, os de antes
// apontam para um texto que não existe mais: refazê-los escreveria no lugar errado.
let refaziveis = 0;
let contado = null; // o campo dessa conta
let perdidos = false; // a troca grande deixou algo desfeito sem refazer
const SEM_REFAZER = 'Não dá para refazer o que foi desfeito antes de uma mudança grande.';
const NOTA_MUDOU = 'A nota mudou enquanto você escrevia: o comentário não entrou.';
const avisados = new WeakSet(); // o aviso da troca grande sai uma vez por nota
const tocados = new WeakSet();

const campo = () => document.querySelector('textarea.editor');
const todos = (seletor) => Array.from(document.querySelectorAll(seletor));
const avisar = (msg) => (window.__avisoSolto ? window.__avisoSolto(msg) : dioxus.send({ t: 'aviso', msg }));

// O Voltar do Android com um painel aberto fecha só o painel. Quem ouve o `popstate` é a ponte
// (ui/ponte.rs), que pergunta aqui antes de avisar o Rust. Fica instalado uma vez: a entrada do
// histórico pode ser desfeita depois que a tela já saiu.
const voltar = window.__painel || (window.__painel = {
  aberto: false, // há um painel na tela
  entrada: false, // há uma entrada nossa no histórico
  engolir: 0, // `history.back()` nossos cujo `popstate` ainda não chegou
  fechar: null,
  // Com um `back` a caminho a entrada só é criada quando ele chegar: criada antes, ele se
  // perderia e o Voltar seguinte seria engolido.
  marcar() {
    if (this.engolir || this.entrada) return;
    this.entrada = true;
    history.pushState({ painel: true }, '');
  },
  abrir() {
    this.aberto = true;
    this.marcar();
  },
  desfazer() {
    this.aberto = false;
    if (!this.entrada) return;
    this.entrada = false;
    this.engolir++;
    history.back();
  },
  // `true` se este `popstate` era do painel.
  consumir() {
    if (this.engolir) {
      this.engolir--;
      if (this.aberto) this.marcar();
      return true;
    }
    if (!this.aberto) return false;
    this.aberto = false;
    this.entrada = false;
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
  voltar.desfazer();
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
  voltar.abrir();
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
  // Troca fora do desfazer do campo: o que estava desfeito não volta mais.
  perdidos = perdidos || (contado === ta && refaziveis > 0);
  ta.setRangeText(novo, ini, fim, 'end');
  ta.dispatchEvent(new Event('input', { bubbles: true }));
}

// Troca só o trecho `ini..fim` de `antes` por `novo`.
function trocar(ta, antes, m) {
  const esperado = antes.slice(0, m.ini) + m.novo + antes.slice(m.fim);
  if (esperado === antes || ta.readOnly) return;
  const texto = window.__texto;
  // Cada linha inserida geraria um `input`: seguramos e sai um só, com o trecho final.
  if (texto) texto.segurar();
  aplicando = true;
  try {
    escrever(ta, antes, esperado, m);
  } finally {
    aplicando = false;
    if (texto) texto.soltar(ta);
  }
}

function escrever(ta, antes, esperado, m) {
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
}

// Desfaz (ou refaz) a troca grande, se o texto está como ela deixou.
function voltarGrande(ta, refazer) {
  const g = grande;
  if (!g || g.ta !== ta || g.desfeita !== refazer) return false;
  if (ta.value !== (refazer ? g.antes : g.depois)) return false;
  const texto = window.__texto;
  if (texto) texto.segurar();
  try {
    if (refazer) trocarDireto(ta, g.ini, g.ini + g.velho.length, g.novo);
    else trocarDireto(ta, g.ini, g.ini + g.novo.length, g.velho);
    g.desfeita = !refazer;
  } finally {
    if (texto) texto.soltar(ta);
  }
  return true;
}

const podeRefazer = (ta) => !grande || grande.ta !== ta || refaziveis > 0;

// Conta o que o desfazer do campo ainda pode refazer.
const aoMudar = (e) => {
  if (e.target !== campo()) return;
  if (e.target !== contado) {
    contado = e.target;
    refaziveis = 0;
    perdidos = false;
  }
  if (e.inputType === 'historyUndo') refaziveis++;
  else if (e.inputType === 'historyRedo') refaziveis = Math.max(0, refaziveis - 1);
  else {
    refaziveis = 0;
    // Depois de o dono digitar não há o que refazer: o aviso já não cabe.
    if (e.inputType) perdidos = false;
  }
};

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
    if (pedido.t === 'comentar' && resposta.m) avisar(NOTA_MUDOU);
    if (resposta.nome) avisar('A imagem foi guardada como ' + resposta.nome + ', mas não entrou na nota.');
    return;
  }
  const mesmo = ta.value === pedido.texto;
  if (!mesmo && pedido.t === 'comentar' && resposta.m) avisar(NOTA_MUDOU);
  if (mesmo && resposta.m && !ta.readOnly) {
    aplicar(ta, pedido.texto, resposta.m);
  } else if (!mesmo && resposta.nome) {
    // A imagem já está gravada e o texto mudou: pede a inserção de novo, no texto de agora.
    focar(ta);
    pedir({ t: 'anexo', nome: resposta.nome }, ta);
  }
}

function peloLeitor(blob) {
  return new Promise((ok, falha) => {
    const leitor = new FileReader();
    leitor.onload = () => ok(String(leitor.result).split(',')[1] || '');
    leitor.onerror = () => falha(leitor.error);
    leitor.readAsDataURL(blob);
  });
}

// Se o FileReader falhar, lê os mesmos bytes direto antes de desistir da imagem.
async function emBase64(blob) {
  try {
    return await peloLeitor(blob);
  } catch (_) {
    const bytes = new Uint8Array(await blob.arrayBuffer());
    let binario = '';
    for (let i = 0; i < bytes.length; i += 0x8000) binario += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
    return btoa(binario);
  }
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
  if (ta.readOnly) {
    avisar('A imagem não entrou: a nota ainda está em só leitura.');
    return;
  }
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
  // Nota grande ainda em só leitura: nada escreve nela.
  if (ta.readOnly && (acao || cmd === 'comentar' || cmd === 'imagem' || cmd === 'desfazer' || cmd === 'refazer')) {
    avisar('A nota ainda está em só leitura. Toque no texto e tente de novo.');
    return;
  }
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
    case 'comentar':
      fecharPainel();
      preparar(ta);
      encerrarComposicao(ta);
      // O Rust confere o trecho e pede o texto num diálogo: a espera é a de quem escreve.
      pedir({ t: 'comentar' }, ta, 30 * 60 * 1000);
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
      if (voltarGrande(ta, true)) break;
      if (podeRefazer(ta)) document.execCommand('redo');
      else if (perdidos) avisar(SEM_REFAZER);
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

// Com uma palavra sublinhada, o teclado da tela pode pôr a quebra sem um `beforeinput` que se
// possa cancelar. Aí o marcador entra depois: guarda-se quantas quebras havia e confere-se no
// `input` se o que acabou de entrar foi uma.
let visto = null; // o campo e as quebras no último `beforeinput`
const quebras = (s) => {
  let n = 0;
  for (let i = s.indexOf('\n'); i >= 0; i = s.indexOf('\n', i + 1)) n++;
  return n;
};
const DIGITACAO = /^(insertLineBreak|insertParagraph|insertText|insertCompositionText)$/;

const depoisDeDigitar = (e) => {
  const ta = campo();
  // O `input` do canal do texto.js chega antes, de dentro do `input` do campo: não é este.
  if (!ta || e.target !== ta) return;
  const v = visto;
  visto = null;
  if (!v || aplicando || v.ta !== ta || !DIGITACAO.test(e.inputType)) return;
  const fim = ta.selectionStart;
  if (fim !== ta.selectionEnd || ta.value[fim - 1] !== '\n' || quebras(ta.value) !== v.n + 1) return;
  const valor = ta.value;
  const continuar = () => {
    if (!vivo || campo() !== ta || ta.readOnly || ta.value !== valor || ta.selectionStart !== fim) return;
    // Só com a composição encerrada se mexe no texto.
    if (compondo) {
      document.addEventListener('compositionend', () => setTimeout(continuar, 0), { once: true });
      return;
    }
    const p = fim - 1; // a quebra
    const sem = valor.slice(0, p) + valor.slice(fim);
    const antes = sem.slice(0, p);
    if (!ITEM.test(antes.slice(antes.lastIndexOf('\n') + 1))) return;
    const m = enterMarkdown(sem, p, p);
    // A troca é sobre o texto sem a quebra; no campo ela está lá, um a mais depois de `p`.
    if (!m || m.ini > p || m.fim < p) return;
    trocar(ta, valor, { ini: m.ini, fim: m.fim + 1, novo: m.novo });
    ta.setSelectionRange(m.sini, m.sfim);
  };
  setTimeout(continuar, 0);
};

// Enter em lista, tarefa ou citação. Durante a composição do teclado, não se mexe.
const antesDeDigitar = (e) => {
  visto = !aplicando && e.target === campo() ? { ta: e.target, n: quebras(e.target.value) } : null;
  // O refazer do teclado segue a mesma regra do botão.
  if (e.inputType === 'historyRedo' && e.target === campo() && !podeRefazer(e.target)) {
    e.preventDefault();
    if (perdidos) avisar(SEM_REFAZER);
    return;
  }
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
  ['input', aoMudar],
  ['input', depoisDeDigitar],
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
