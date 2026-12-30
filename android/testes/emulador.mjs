// Prova o app num emulador Android de verdade (ver .github/workflows/android-emulador.yml).
//
//   node --experimental-websocket testes/emulador.mjs <basico|grandes|ciclo|blocos> <pasta de saída>
//
//   (o grupo `png` é diagnóstico da leitura da foto: alterna com e sem as leituras do roteiro)
// Toques e teclas saem do `adb shell input`. O devtools da WebView só LÊ a tela (para saber onde
// tocar e o que está escrito). O resultado é conferido no arquivo da nota, dentro do aparelho.
// Notas e imagens são inventadas; nada de servidor nem de token.
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync, readFileSync, appendFileSync } from 'node:fs';

const [grupo, SAIDA] = process.argv.slice(2);
mkdirSync(SAIDA, { recursive: true });
const PACOTE = 'dev.rustidian.app';
// O app diz onde ficou o cofre (rodapé da lista).
let COFRE = null;

const dorme = (ms) => new Promise((ok) => setTimeout(ok, ms));
const adb = (...a) => execFileSync('adb', a, { maxBuffer: 1 << 28, timeout: 120000 });
const sh = (c) => adb('shell', c).toString().replace(/\r/g, '');
const dizer = (...a) => {
  const linha = a.join(' ');
  console.log(linha);
  appendFileSync(`${SAIDA}/roteiro.log`, linha + '\n');
};
let fotos = 0;
const foto = (nome) => {
  const arq = `${grupo}-${String(++fotos).padStart(2, '0')}-${nome}.png`;
  try {
    writeFileSync(`${SAIDA}/${arq}`, adb('exec-out', 'screencap', '-p'));
  } catch (e) {
    dizer('sem captura', arq, e.message);
  }
  return arq;
};

async function ate(nome, f, ms = 20000) {
  const fim = Date.now() + ms;
  let ultimo;
  while (Date.now() < fim) {
    try {
      const v = await f();
      if (v) return v;
    } catch (e) {
      ultimo = e;
    }
    await dorme(250);
  }
  throw new Error(`esperei ${ms} ms por: ${nome}${ultimo ? ' (' + ultimo.message + ')' : ''}`);
}

// ---------- DevTools da WebView (só leitura) ----------
let ws = null;
let seq = 0;
const esperas = new Map();
const erros = [];

async function ligar() {
  ws?.close();
  const porta = 9222;
  await ate('o soquete de depuração da WebView', async () => {
    const pid = sh(`pidof ${PACOTE} || true`).trim();
    if (!pid || !sh('cat /proc/net/unix').includes(`webview_devtools_remote_${pid}`)) return false;
    adb('forward', `tcp:${porta}`, `localabstract:webview_devtools_remote_${pid}`);
    return true;
  }, 60000);
  const alvo = await ate('a página no devtools', async () => {
    const l = await (await fetch(`http://127.0.0.1:${porta}/json`)).json();
    return l.find((p) => p.type === 'page' && p.webSocketDebuggerUrl);
  });
  ws = new WebSocket(alvo.webSocketDebuggerUrl);
  await new Promise((ok, falha) => {
    ws.onopen = ok;
    ws.onerror = () => falha(new Error('devtools recusou a ligação'));
  });
  ws.onmessage = (ev) => {
    const m = JSON.parse(ev.data);
    if (m.id && esperas.has(m.id)) {
      esperas.get(m.id)(m);
      esperas.delete(m.id);
    } else if (m.method === 'Runtime.exceptionThrown') {
      const d = m.params.exceptionDetails;
      erros.push((d.exception?.description || d.text || '').split('\n')[0]);
    } else if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') {
      erros.push('console: ' + m.params.args.map((a) => a.value ?? a.description).join(' ').slice(0, 300));
    }
  };
  await cdp('Runtime.enable');
}
const cdp = (method, params = {}) => new Promise((ok, falha) => {
  const id = ++seq;
  const prazo = setTimeout(() => falha(new Error('devtools sem resposta: ' + method)), 30000);
  esperas.set(id, (m) => {
    clearTimeout(prazo);
    m.error ? falha(new Error(JSON.stringify(m.error))) : ok(m.result);
  });
  ws.send(JSON.stringify({ id, method, params }));
});
async function js(expr) {
  const r = await cdp('Runtime.evaluate', { expression: expr, returnByValue: true });
  if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || expr);
  return r.result.value;
}

// ---------- tela ----------
let webview = null;
function medirWebview() {
  for (let i = 0; i < 5; i++) {
    try {
      sh('uiautomator dump /sdcard/ui.xml');
      const xml = sh('cat /sdcard/ui.xml');
      writeFileSync(`${SAIDA}/${grupo}-ui.xml`, xml);
      const m = xml.match(/class="android\.webkit\.WebView"[^>]*?bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/);
      if (m) return { x: +m[1], y: +m[2], l: +m[3] - +m[1], a: +m[4] - +m[2] };
    } catch (e) {
      dizer('uiautomator falhou:', e.message.split('\n')[0]);
    }
  }
  throw new Error('não achei a WebView no uiautomator');
}
const q = (css) => `document.querySelector(${JSON.stringify(css)})`;
const comTexto = (css, texto) => `Array.from(document.querySelectorAll(${JSON.stringify(css)})).find((e) => e.textContent.trim() === ${JSON.stringify(texto)})`;
// O ponto da tela (em pixels) do centro de um elemento visível.
async function ponto(expr) {
  const r = await ate(`ver ${expr}`, () => js(`(() => { const e = ${expr}; if (!e) return null; const r = e.getBoundingClientRect();
    return r.width && r.height ? [r.x + r.width / 2, r.y + r.height / 2, devicePixelRatio] : null; })()`));
  return [Math.round(webview.x + r[0] * r[2]), Math.round(webview.y + r[1] * r[2])];
}
const toque = async (x, y, pausa = 500) => {
  sh(`input tap ${x} ${y}`);
  await dorme(pausa);
};
const tocar = async (expr, pausa) => toque(...(await ponto(expr)), pausa);
const botaoBarra = (nome) => q(`.barra [data-cmd="${nome}"], .barra [data-acao="${nome}"]`);
const itemPainel = (acao) => q(`.painel:not([hidden]) [data-acao="${acao}"]`);
const digitar = (s) => sh(`input text '${s.replace(/ /g, '%s')}'`);
const tecla = (codigo) => sh(`input keyevent ${codigo}`);
const VOLTAR = 4;
const INICIO = 3;
const ENTER = 66;
const tecladoAberto = () => /mInputShown=true/.test(sh('dumpsys input_method'));
const campo = () => js(`${q('textarea.editor')}?.value ?? null`);
const estado = () => js(`${q('.estado')}?.textContent ?? null`);
const painelAberto = () => js(`!!document.querySelector('.painel:not([hidden])')`);

// ---------- cofre ----------
const notas = () => sh(`ls -t '${COFRE}' 2>/dev/null || true`).split('\n').filter((n) => n.endsWith('.md'));
const lerBytes = (nome) => adb('exec-out', `cat '${COFRE}/${nome}'`);
const ler = (nome) => lerBytes(nome).toString('utf8');
function colocar(local, destino) {
  adb('push', local, '/data/local/tmp/colocar');
  sh(`cp /data/local/tmp/colocar '${destino}'`);
  // Mesmo dono e mesmo rótulo SELinux da pasta: senão o app não lê.
  sh(`chown $(stat -c %u:%g '${COFRE}') '${destino}' && chmod 660 '${destino}' && chcon $(ls -Zd '${COFRE}' | cut -d' ' -f1) '${destino}'`);
}

// ---------- app ----------
let saidas = 0; // vezes em que o app terminou sozinho logo ao abrir
async function abrirApp() {
  for (let vez = 1; ; vez++) {
    sh(`am start -W -n ${PACOTE}/dev.dioxus.main.MainActivity`);
    await dorme(1500);
    try {
      await ligar();
      await ate('a tela do app', () => js(`!!${q('.tela')}`), 60000);
      await dorme(800);
      webview = medirWebview();
      return;
    } catch (e) {
      if (vez >= 3 || sh(`pidof ${PACOTE} || true`).trim()) throw e;
      saidas++;
      dizer('o app terminou sozinho na abertura; abrindo de novo');
    }
  }
}
async function reiniciar() {
  sh(`am force-stop ${PACOTE}`);
  await dorme(800);
  await abrirApp();
}
async function voltarParaLista() {
  for (let i = 0; i < 4; i++) {
    if (await js(`!${q('textarea.editor')} && !!${comTexto('button', 'Nova nota')}`)) return;
    tecla(VOLTAR);
    await dorme(900);
  }
  await reiniciar();
}
async function novaNota() {
  await voltarParaLista();
  const antes = new Set(notas());
  await tocar(comTexto('button', 'Nova nota'), 900);
  const nome = await ate('o arquivo da nota nova', () => notas().find((n) => !antes.has(n)));
  await ate('o campo de texto', () => js(`!!${q('textarea.editor')}`));
  return nome;
}
async function abrirNota(titulo) {
  await voltarParaLista();
  await tocar(comTexto('.linha .nome', titulo), 1200);
  await ate('o campo de texto', () => js(`!!${q('textarea.editor')}`));
}
async function focarCampo() {
  if (!tecladoAberto()) await tocar(q('textarea.editor'), 1200);
  await ate('o teclado abrir', () => tecladoAberto(), 15000);
}
// Espera o arquivo ficar como se quer; se não ficar, o erro mostra o que há nele.
async function arquivoFica(nome, esperado, ms = 8000) {
  let visto;
  try {
    await ate('o arquivo', () => (visto = ler(nome)) === esperado, ms);
  } catch {
    throw new Error(`${nome}: esperava ${JSON.stringify(esperado)}, há ${JSON.stringify(visto?.slice(0, 200))}`);
  }
}
const exigir = (cond, msg) => {
  if (!cond) throw new Error(msg);
};

// ---------- segundo plano e o que a página avisou ----------
// Quando o arquivo foi gravado, pelo relógio do aparelho, em ms.
const gravadoEm = (nome) => {
  const visto = sh(`stat -c %y '${COFRE}/${nome}'`).trim();
  const [dia, hora, fuso] = visto.split(' ');
  const z = fuso || sh('date +%z').trim();
  return Date.parse(`${dia}T${hora.slice(0, 12)}${z.slice(0, 3)}:${z.slice(3)}`);
};
const naFrente = () => sh('dumpsys activity activities | grep -m1 -E "topResumedActivity|mResumedActivity" || true').trim();

// Digita e vai para a tela inicial no mesmo comando. O arquivo tem de ficar certo com o app fora
// da tela, sem ninguém tocar nele; só depois o app é morto e reaberto.
async function digitarESair(nome, texto, esperado) {
  await js(`(() => { window.__ocultou = null;
    document.addEventListener('visibilitychange', () => { if (document.hidden) window.__ocultou ??= Date.now(); });
    return 1; })()`);
  const t0 = Math.round(parseFloat(sh(`input text '${texto}' && date +%s.%N && input keyevent ${INICIO}`)) * 1000);
  let visto;
  try {
    await ate('o arquivo com o texto, app em segundo plano', () => (visto = ler(nome)) === esperado, 15000);
  } catch {
    const frente = naFrente();
    const oculto = await js('window.__ocultou').catch((e) => e.message);
    sh(`am start -W -n ${PACOTE}/dev.dioxus.main.MainActivity`);
    await dorme(4000);
    const c = (await campo().catch(() => null)) ?? '';
    throw new Error(`em segundo plano o arquivo não ficou certo: termina em ${JSON.stringify(visto?.slice(-40))}, `
      + `o digitado está na posição ${visto?.indexOf(texto)}; página oculta em ${oculto ? oculto - t0 : 'nunca'} ms; `
      + `de volta à tela, o campo termina em ${JSON.stringify(c.slice(-40))} e o arquivo em ${JSON.stringify(ler(nome).slice(-40))}; ${frente}`);
  }
  const ms = gravadoEm(nome) - t0;
  const oculto = await js('window.__ocultou');
  const frente = naFrente();
  exigir(!frente.includes(PACOTE), `o app continuou na frente: ${frente}`);
  foto('segundo-plano');
  sh(`am force-stop ${PACOTE}`);
  await dorme(500);
  exigir(ler(nome) === esperado, 'matar o app mudou o arquivo');
  await abrirApp();
  return `gravado ${ms} ms depois da última tecla, página oculta ${oculto ? oculto - t0 + ' ms depois' : 'sem evento'}; morto em seguida, o arquivo ficou igual`;
}

// Anota na página o arquivo escolhido e todo aviso que aparecer (o aviso solto some sozinho).
const observar = (ler_tambem = true) => js(`(() => { window.__registro = []; window.__extra = ${ler_tambem}; window.__arquivo = null;
  if (window.__olho) return 1; window.__olho = true;
  const anotar = (t) => window.__registro.includes(t) || window.__registro.push(t);
  const erro = (e) => (e ? e.name + ': ' + e.message : 'sem erro');
  // Diagnóstico da leitura da imagem (só leitura): cada caminho que a WebView tem até os bytes.
  document.addEventListener('change', (e) => { const f = e.target.files?.[0]; if (!f) return;
    anotar('escolhido ' + f.type + ' ' + f.size + ' data ' + f.lastModified);
    window.__arquivo = f;
    if (!window.__extra) return;
    f.arrayBuffer().then((b) => anotar('arrayBuffer leu ' + b.byteLength), (x) => anotar('arrayBuffer falhou ' + erro(x)));
    fetch(URL.createObjectURL(f)).then((r) => r.blob()).then((b) => anotar('blob url leu ' + b.size), (x) => anotar('blob url falhou ' + erro(x)));
  }, true);
  const ler = FileReader.prototype.readAsDataURL;
  FileReader.prototype.readAsDataURL = function (b) {
    this.addEventListener('loadend', () => anotar('FileReader ' + (this.error ? 'falhou ' + erro(this.error) : 'leu ' + this.result.length)));
    return ler.call(this, b);
  };
  new MutationObserver(() => document.querySelectorAll('.aviso-solto, .aviso span').forEach((a) => anotar('aviso ' + a.textContent)))
    .observe(document.body, { childList: true, subtree: true, characterData: true });
  return 1; })()`);
const registro = () => js('window.__registro ?? []');

// ---------- teclado da tela (Gboard ou o do AOSP) ----------
let teclas = null;
// Descobre onde ficam as teclas tocando numa coluna do meio e vendo o que aparece.
async function acharTeclas() {
  if (teclas) return teclas;
  await focarCampo();
  await dorme(1500);
  const { largura, altura } = (() => {
    const m = sh('wm size').match(/(\d+)x(\d+)/);
    return { largura: +m[1], altura: +m[2] };
  })();
  const topo = webview.y + Math.round((await js('innerHeight * devicePixelRatio')));
  const achados = {};
  // Começa abaixo da faixa de sugestões: um toque nela troca a palavra ou abre um painel.
  for (let y = topo + 170; y < altura - 130; y += 45) {
    const antes = await campo();
    await toque(Math.round(largura * 0.5), y, 450);
    const depois = await campo();
    const novo = depois.length === antes.length + 1 ? depois.slice(antes.length).toLowerCase() : null;
    if (novo) (achados[novo] ||= []).push(y);
  }
  const meio = (l) => (l ? l[Math.floor(l.length / 2)] : null);
  const linha1 = meio(achados.t || achados.y);
  const linha2 = meio(achados.g);
  const linha3 = meio(achados.v);
  const linha4 = meio(achados[' ']);
  dizer('teclado: topo', topo, 'linhas', JSON.stringify({ linha1, linha2, linha3, linha4 }), 'visto', Object.keys(achados).join(''));
  foto('teclado-calibrado');
  exigir(linha1 && linha2 && linha3, 'não consegui mapear o teclado da tela');
  const col = largura / 10;
  const mapa = {};
  [...'qwertyuiop'].forEach((c, i) => (mapa[c] = [Math.round(col * (i + 0.5)), linha1]));
  [...'asdfghjkl'].forEach((c, i) => (mapa[c] = [Math.round(col * (i + 1)), linha2]));
  [...'zxcvbnm'].forEach((c, i) => (mapa[c] = [Math.round(col * (i + 2)), linha3]));
  mapa['\n'] = [Math.round(largura - col * 0.7), linha4 || linha3 + (linha3 - linha2)];
  teclas = mapa;
  return mapa;
}
// A calibração escreve lixo no campo: acontece numa nota só dela, antes do caso.
async function calibrar() {
  if (teclas) return;
  await novaNota();
  await acharTeclas();
}
async function tocarTeclas(s) {
  exigir(teclas, 'teclado não calibrado');
  for (const c of s) await toque(...teclas[c], 350);
}

// Anota o que o teclado faz no campo (só leitura), para explicar o Enter.
const ouvirTeclado = () => js(`(() => { window.__ev = [];
  if (window.__ouve) return 1; window.__ouve = true;
  for (const n of ['keydown', 'beforeinput', 'input', 'compositionstart', 'compositionend']) document.addEventListener(n, (e) => {
    if (e.target.matches?.('textarea.editor')) window.__ev.push([n, e.inputType || e.key || '', JSON.stringify(e.data ?? '').slice(0, 24), e.isComposing ? 'compondo' : '', e.cancelable ? 'cancelável' : ''].join(' ').trim());
  }, true);
  return 1; })()`);

// ---------- casos ----------
const resultados = [];
// Num emulador novo o Google Play services reinicia sozinho e o Android mata quem usa as fontes
// dele, o app junto. Só nesse caso, visto no logcat, o caso é repetido, uma vez.
const mortesDoSistema = () => Number(sh(`logcat -d -s ActivityManager:I | grep -c '${PACOTE}/.*depends on provider' || true`).trim());
let repetidos = 0;
async function caso(nome, f, repetido = false) {
  dizer(`\n=== ${nome}`);
  const antes = erros.length;
  const mortes = mortesDoSistema();
  try {
    const obs = (await f()) || '';
    const novos = erros.slice(antes);
    exigir(!novos.length, 'erro de JavaScript na tela: ' + novos.join(' | '));
    resultados.push(['passou', nome, obs]);
  } catch (e) {
    if (!repetido && mortesDoSistema() > mortes) {
      repetidos++;
      dizer('o sistema matou o app no meio (provedor de fontes do GMS); repetindo o caso');
      await reiniciar();
      return caso(nome, f, true);
    }
    resultados.push(['FALHOU', nome, e.message]);
    foto('falha');
    try {
      dizer('tela:', (await js(`document.body.innerText.slice(0, 400)`)).replace(/\n/g, ' / '));
    } catch {}
    try {
      await reiniciar();
    } catch (e2) {
      dizer('não consegui reabrir o app:', e2.message);
    }
  }
  dizer(resultados.at(-1).join(' | '));
}

const grupos = {
  async basico() {
    let nota;
    await caso('criar nota, digitar e conferir o arquivo', async () => {
      nota = await novaNota();
      await focarCampo();
      digitar('ola mundo');
      await arquivoFica(nota, 'ola mundo');
      await ate('Salvo', async () => (await estado()) === 'Salvo');
      foto('digitado');
      return nota;
    });
    await caso('barra acima do teclado aberto', async () => {
      await voltarParaLista();
      await abrirNota(nota.replace(/\.md$/, ''));
      if (tecladoAberto()) tecla(VOLTAR);
      await dorme(1000);
      const alto = await js('innerHeight');
      await focarCampo();
      await dorme(1500);
      const [baixo, pe, sob] = await js(`[innerHeight, ${q('.barra')}.getBoundingClientRect().bottom, getComputedStyle(document.documentElement).getPropertyValue('--sob-teclado')]`);
      const arq = foto('teclado-e-barra');
      exigir(pe <= baixo + 1, `barra termina em ${pe}, tela visível até ${baixo}`);
      exigir(alto - baixo > 150, `a tela não encolheu com o teclado: ${alto} -> ${baixo} (sob-teclado ${sob || 'vazio'})`);
      return `tela ${alto} -> ${baixo} px css, pé da barra ${Math.round(pe)}, --sob-teclado "${sob}"; ver ${arq}`;
    });
    await caso('teclado da tela: digitar com composição', async () => {
      await calibrar();
      nota = await novaNota();
      await focarCampo();
      await tocarTeclas('casa');
      await dorme(1200);
      const v = await campo();
      foto('composicao');
      exigir(v.toLowerCase() === 'casa', `no campo: ${JSON.stringify(v)}`);
      await arquivoFica(nota, v);
      return JSON.stringify(v);
    });
    await caso('Negrito numa palavra digitada (teclado da tela) e continuar digitando', async () => {
      await calibrar();
      nota = await novaNota();
      await focarCampo();
      await tocarTeclas('casa');
      await dorme(1200);
      const antes = await campo();
      await tocar(botaoBarra('marcas'));
      await tocar(botaoBarra('negrito'), 900);
      foto('negrito');
      const aberto = tecladoAberto();
      await tocarTeclas('z');
      await dorme(1200);
      const v = await campo();
      foto('negrito-depois');
      await arquivoFica(nota, v);
      exigir(v.toLowerCase() === (antes + '**z**').toLowerCase() || v.toLowerCase() === `**${antes}**z`.toLowerCase(), `antes ${JSON.stringify(antes)}, depois ${JSON.stringify(v)}`);
      await tocar(botaoBarra('principal'));
      return `${JSON.stringify(v)}; teclado ${aberto ? 'continuou aberto' : 'FECHOU'} ao tocar no botão`;
    });
    await caso('lista com Enter (tecla Enter do adb e do teclado da tela)', async () => {
      await calibrar();
      nota = await novaNota();
      await focarCampo();
      digitar('- um');
      await dorme(300);
      tecla(ENTER);
      await dorme(500);
      digitar('dois');
      await dorme(800);
      await ouvirTeclado();
      await tocarTeclas('\n');
      await dorme(800);
      foto('lista-enter');
      const meio = await campo();
      const eventos = await js('window.__ev.join(" | ")');
      dizer('eventos do Enter do teclado:', eventos);
      await tocarTeclas('\n');
      await dorme(800);
      digitar('fim');
      await dorme(1500);
      const v = await campo();
      await arquivoFica(nota, v);
      exigir(v === '- um\n- dois\nfim', `no meio ${JSON.stringify(meio)}, no fim ${JSON.stringify(v)}; eventos: ${eventos}`);
      return JSON.stringify(v);
    });
    await caso('lista: palavra escrita no teclado da tela e Enter com ela sublinhada', async () => {
      await calibrar();
      nota = await novaNota();
      await focarCampo();
      digitar('- ');
      await dorme(500);
      await tocarTeclas('casa');
      await dorme(1000);
      await ouvirTeclado();
      await tocarTeclas('\n');
      await dorme(1500);
      foto('lista-sublinhada');
      const v = await campo();
      const eventos = await js('window.__ev.join(" | ")');
      dizer('eventos do Enter do teclado:', eventos);
      await arquivoFica(nota, v);
      exigir(v.toLowerCase() === '- casa\n- ', `no campo ${JSON.stringify(v)}; eventos: ${eventos}`);
      return JSON.stringify(v);
    });
    await caso('+ e um bloco (Tarefa)', async () => {
      nota = await novaNota();
      await focarCampo();
      digitar('abc');
      await arquivoFica(nota, 'abc');
      await tocar(botaoBarra('mais'), 900);
      foto('painel-mais');
      await tocar(itemPainel('novo-tarefa'), 900);
      await arquivoFica(nota, 'abc\n- [ ] ');
      foto('tarefa');
    });
    await caso('Transformar em (Título 1)', async () => {
      await focarCampo();
      digitar('x');
      await arquivoFica(nota, 'abc\n- [ ] x');
      await tocar(botaoBarra('virar'), 900);
      foto('painel-virar');
      await tocar(itemPainel('vira-titulo1'), 900);
      await arquivoFica(nota, 'abc\n# x');
      foto('titulo');
    });
    await caso('desfazer e refazer pela barra', async () => {
      await tocar(botaoBarra('desfazer'), 900);
      await arquivoFica(nota, 'abc\n- [ ] x');
      await tocar(botaoBarra('refazer'), 900);
      await arquivoFica(nota, 'abc\n# x');
    });
    await caso('Voltar do Android com painel aberto', async () => {
      await tocar(botaoBarra('mais'), 900);
      exigir(await painelAberto(), 'o painel não abriu');
      foto('voltar-painel-aberto');
      tecla(VOLTAR);
      await dorme(1200);
      foto('voltar-depois');
      exigir(!(await painelAberto()), 'o painel continuou aberto');
      exigir(await js(`!!${q('textarea.editor')}`), 'saiu da nota junto com o painel');
      tecla(VOLTAR);
      await dorme(1200);
      if (await js(`!!${q('textarea.editor')}`)) {
        tecla(VOLTAR);
        await dorme(1200);
      }
      exigir(await js(`!${q('textarea.editor')}`), 'o Voltar seguinte não saiu da nota');
      exigir(ler(nota) === 'abc\n# x', 'o arquivo mudou ao voltar');
    });
    // Por último: troca a pasta do cofre. Não muda o app, só confirma por que ele usa a interna.
    await caso('diagnóstico da pasta do cofre (só confirma a causa)', async () => {
      const pasta = `/data/media/0/Android/data/${PACOTE}`;
      const antes = sh(`ls -d ${pasta} 2>/dev/null || echo ausente`).trim();
      await voltarParaLista();
      const quantas = () => js(`document.querySelectorAll('.linha .nome').length`);
      const notasAntes = await quantas();
      sh(`am force-stop ${PACOTE}`);
      // A pasta do pacote como o sistema criaria (getExternalFilesDir).
      const dono = sh(`stat -c %u /data/data/${PACOTE}`).trim();
      sh(`mkdir -p ${pasta}/files && chown -R ${dono}:ext_data_rw ${pasta} && chmod -R 2770 ${pasta}`);
      await abrirApp();
      const rodape = await js(`${q('.rodape-cofre')}?.textContent ?? 'sem rodapé'`);
      foto('pasta-do-cofre');
      return `pasta do pacote antes: ${antes}; criada por fora, o rodapé passou a "${rodape}" e a lista foi de ${notasAntes} para ${await quantas()} nota(s)`;
    });
  },

  async grandes() {
    const linha = 'coração 🦀 ação — linha de teste número';
    const tamanhos = [130, 500, 1900];
    const originais = {};
    for (const kb of tamanhos) {
      let t = '';
      for (let i = 0; Buffer.byteLength(t) < kb * 1024; i++) t += `${linha} ${i}\n`;
      originais[kb] = t;
      writeFileSync(`${SAIDA}/original-${kb}.md`, t);
      colocar(`${SAIDA}/original-${kb}.md`, `${COFRE}/Grande${kb}.md`);
    }
    await reiniciar();
    for (const kb of tamanhos) {
      const nome = `Grande${kb}.md`;
      const original = originais[kb];
      await caso(`nota de ${kb} KB: abrir, digitar no meio e no fim, sair, conferir o arquivo`, async () => {
        const t0 = Date.now();
        await abrirNota(`Grande${kb}`);
        await ate('o texto inteiro no campo, liberado para escrever', () => js(`(() => { const t = ${q('textarea.editor')}; return t && !t.readOnly && t.value.length === ${original.length}; })()`), 60000);
        const abrir = Date.now() - t0;
        exigir(ler(nome) === original, 'abrir já mudou o arquivo');
        foto(`grande-${kb}`);
        await focarCampo();
        await dorme(1000);
        // Um toque no meio do texto visível põe o cursor lá.
        await tocar(q('textarea.editor'), 900);
        digitar('QQ');
        await dorme(2500);
        sh('input keycombination 113 123'); // Ctrl+End
        await dorme(1000);
        digitar('xyz');
        const t1 = Date.now();
        await ate('o fim do arquivo mudar', () => ler(nome).endsWith('xyz'), 60000);
        const gravar = Date.now() - t1;
        foto(`grande-${kb}-digitado`);
        await tocar(q('.topo button[aria-label="Voltar"]'), 2000);
        await ate('a lista', () => js(`!${q('textarea.editor')}`));
        const depois = ler(nome);
        writeFileSync(`${SAIDA}/depois-${kb}.md`, depois);
        exigir(depois.endsWith('xyz'), 'o que foi digitado no fim não está no arquivo');
        const sem = depois.slice(0, -3);
        const onde = sem.indexOf('QQ');
        exigir(onde >= 0, 'o que foi digitado no meio não está no arquivo');
        exigir(sem.slice(0, onde) + sem.slice(onde + 2) === original, 'o arquivo mudou além do que foi digitado');
        return `QQ na posição ${onde} de ${original.length}; abrir ${abrir} ms; no arquivo ${gravar} ms depois da última tecla`;
      });
    }
  },

  // Colunas, comentários e cartões de link (docs/bruno/PLANO-BLOCOS.md).
  async blocos() {
    const moldura = (c1, c2) => `> [!multi-column]\n>\n> > [!note] Coluna 1\n> > ${c1}\n>\n> > [!note] Coluna 2\n> > ${c2}`;
    await caso('+ e "2 colunas": o arquivo fica no formato do computador', async () => {
      const nota = await novaNota();
      await focarCampo();
      digitar('abc');
      await arquivoFica(nota, 'abc');
      await tocar(botaoBarra('mais'), 900);
      // Só rola o painel até o botão; o toque continua sendo do adb.
      await js(`${itemPainel('novo-colunas2')}.scrollIntoView({ block: 'center' })`);
      await dorme(500);
      foto('painel-colunas');
      await tocar(itemPainel('novo-colunas2'), 900);
      await arquivoFica(nota, `abc\n\n${moldura('', '')}`);
      await focarCampo();
      digitar('um');
      await arquivoFica(nota, `abc\n\n${moldura('um', '')}`);
      foto('colunas-inseridas');
      await tocar(q('.topo button.alterna'), 2000);
      await ate('as duas colunas na Leitura', () => js(`document.querySelectorAll('.leitura .colunas-corpo > .callout').length === 2`));
      foto('colunas-na-leitura');
    });
    await caso('comentar um trecho selecionado, ver na Leitura e resolver', async () => {
      const nota = await novaNota();
      await focarCampo();
      digitar('deve durar duas');
      await arquivoFica(nota, 'deve durar duas');
      // Seleciona "duas" com Shift e a seta.
      for (let i = 0; i < 4; i++) sh('input keycombination 59 21');
      await ate('a seleção', () => js(`(() => { const c = ${q('textarea.editor')}; return c.selectionStart === 11 && c.selectionEnd === 15; })()`));
      await tocar(botaoBarra('marcas'), 900);
      foto('faixa-com-comentar');
      await tocar(botaoBarra('comentar'), 1500);
      await ate('o diálogo do comentário', () => js(`!!${q('.dialogo input[aria-label="Comentário"]')}`));
      exigir((await js(`${q('.dialogo input[aria-label="Seu nome nos comentários"]')}.value`)) === '', 'o nome não nasceu vazio');
      // Recusa (comentário vazio): o diálogo continua aberto e diz o motivo.
      await tocar(comTexto('.dialogo button', 'Comentar'), 900);
      await ate('o motivo no diálogo', () => js(`(${q('.recusa-dialogo')}?.textContent ?? '').includes('vazio')`));
      exigir(ler(nota) === 'deve durar duas', 'a recusa mudou o arquivo');
      foto('dialogo-recusa');
      await tocar(q('.dialogo input[aria-label="Comentário"]'), 1200);
      digitar('confirmar o prazo');
      await ate('o aviso some ao digitar', () => js(`!${q('.recusa-dialogo')}`));
      await tocar(q('.dialogo input[aria-label="Seu nome nos comentários"]'), 1200);
      digitar('Ana');
      await dorme(800);
      foto('dialogo-do-comentario');
      exigir(ler(nota) === 'deve durar duas', 'gravou antes de confirmar');
      await tocar(comTexto('.dialogo button', 'Comentar'), 1500);
      const hoje = sh('date +%F').trim();
      const comentada = `deve durar ==duas==%%Ana ${hoje}: confirmar o prazo%%`;
      await arquivoFica(nota, comentada);
      foto('comentado-no-editor');
      await tocar(q('.topo button.alterna'), 2000);
      await ate('o número na Leitura', () => js(`!!${q('.leitura .num-comentario')}`));
      exigir(await js(`${q('.leitura .cartao-comentario')}.hidden`), 'o cartão nasceu aberto');
      exigir(await js(`!${q('.leitura')}.innerText.includes('%%')`), 'o comentário cru apareceu na Leitura');
      foto('comentario-fechado');
      await tocar(q('.leitura .num-comentario'), 900);
      await ate('o cartão aberto', () => js(`!${q('.leitura .cartao-comentario')}.hidden`));
      foto('comentario-aberto');
      exigir(ler(nota) === comentada, 'abrir o cartão mudou o arquivo');
      await tocar(q('.leitura .com-resolver'), 1500);
      await arquivoFica(nota, 'deve durar duas');
      await ate('a Leitura sem o comentário', () => js(`!${q('.leitura .num-comentario')} && !${q('.leitura mark')}`));
      foto('resolvido');
    });
    await caso('o nome fica guardado para o comentário seguinte e cancelar não grava', async () => {
      const nota = await novaNota();
      await focarCampo();
      digitar('outro trecho');
      await arquivoFica(nota, 'outro trecho');
      for (let i = 0; i < 6; i++) sh('input keycombination 59 21');
      await tocar(botaoBarra('marcas'), 900);
      await tocar(botaoBarra('comentar'), 1500);
      await ate('o diálogo do comentário', () => js(`!!${q('.dialogo input[aria-label="Comentário"]')}`));
      exigir((await js(`${q('.dialogo input[aria-label="Seu nome nos comentários"]')}.value`)) === 'Ana', 'o nome não ficou guardado');
      await tocar(comTexto('.dialogo button', 'Cancelar'), 1500);
      await dorme(1500);
      exigir(ler(nota) === 'outro trecho', `cancelar mudou o arquivo: ${JSON.stringify(ler(nota))}`);
    });
    const linkado = 'https://docs.google.com/spreadsheets/d/exemplo\n\nveja [o site](https://exemplo.com) aqui\n\n> [!multi-column]\n>\n> > [!todo] A fazer\n> > - [ ] pão 🦀\n> > - [ ] café\n>\n> > [!note] Fazendo\n> > - [ ] ação\n\n%%só meu%%\n';
    const abrirBlocos = async () => {
      writeFileSync(`${SAIDA}/blocos.md`, linkado);
      colocar(`${SAIDA}/blocos.md`, `${COFRE}/Blocos.md`);
      await reiniciar();
      await abrirNota('Blocos');
      await tocar(q('.topo button.alterna'), 2000);
      await ate('o cartão', () => js(`!!${q('.leitura .cartao-link')}`));
    };
    await caso('cartão de link e tarefa dentro da coluna na Leitura', async () => {
      await abrirBlocos();
      const visto = await js(`${q('.leitura .cartao-link')}.innerText`);
      exigir(visto.includes('docs.google.com') && visto.includes('Google Drive · planilha'), `cartão: ${JSON.stringify(visto)}`);
      exigir((await js(`document.querySelectorAll('.leitura .cartao-link').length`)) === 1, 'o link no meio da frase virou cartão');
      exigir(await js(`!${q('.leitura')}.innerText.includes('só meu')`), 'o comentário solto apareceu');
      foto('cartao-e-colunas');
      await tocar(q('.leitura [data-t="2"]'), 1200);
      await arquivoFica('Blocos.md', linkado.replace('- [ ] ação', '- [x] ação'));
      foto('tarefa-na-coluna');
    });
    // A prova da abertura: quem foi chamado, com qual endereço, por qual processo, e a volta.
    // O Google Drive da imagem atende docs.google.com e, sem conta, fecha sozinho: fora do
    // caminho neste caso, para o navegador receber o endereço e ele poder ser lido inteiro.
    await caso('cartão e link comum: outra atividade recebe o endereço e a volta mantém a nota', async () => {
      const uid = sh(`pm list packages -U ${PACOTE}`).match(/uid:(\d+)/)[1];
      const inicios = () => sh(`logcat -d -s ActivityTaskManager:I | grep 'START u0' | grep 'act=android.intent.action.VIEW' || true`).split('\n').filter(Boolean);
      sh(`echo 'chrome --disable-fre --no-first-run --no-default-browser-check' > /data/local/tmp/chrome-command-line`);
      sh('am set-debug-app --persistent com.android.chrome');
      sh('pm disable-user --user 0 com.google.android.apps.docs || true');
      const obs = [];
      try {
        for (const [rotulo, seletor, url] of [
          ['cartão', '.leitura .cartao-link', 'https://docs.google.com/spreadsheets/d/exemplo'],
          ['link comum', '.leitura .link-web', 'https://exemplo.com'],
        ]) {
          sh('am force-stop com.android.chrome');
          await abrirBlocos();
          const pid = sh(`pidof ${PACOTE}`).trim();
          const antes = inicios().length;
          const alvo = new RegExp(`dat=${url.replace(/[.\/]/g, '\\$&')}/?[ }]`);
          await tocar(q(seletor), 500);
          const recebido = await ate(`outra atividade com ${url}`, () => sh(`dumpsys activity activities | grep -F 'dat=https://' || true`)
            .split('\n').map((l) => l.trim()).find((l) => alvo.test(l + ' ')), 20000).catch((e) => e.message);
          await dorme(5000);
          const meu = inicios().slice(antes).find((l) => l.includes(`from uid ${uid} `));
          const frente = naFrente();
          foto(`aberto-${rotulo === 'cartão' ? 'cartao' : 'link'}`);
          dizer(`${rotulo}: ${meu?.trim()}`);
          dizer(`${rotulo}: na frente ${frente}`);
          dizer(`${rotulo}: ${recebido}`);
          // O logcat corta o caminho (`https://servidor/...`): nele se vê quem pediu; o endereço inteiro, no dumpsys.
          const servidor = url.match(/^https:\/\/[^/]+/)[0];
          exigir(meu && meu.includes(`dat=${servidor}/`), `${rotulo}: sem START pedido pelo app (uid ${uid}) para ${servidor}: ${JSON.stringify(inicios().slice(antes))}`);
          exigir(alvo.test(recebido + ' '), `${rotulo}: ${recebido}`);
          exigir(!frente.includes(PACOTE), `${rotulo}: o app continuou na frente: ${frente}`);
          let voltas = 0;
          while (!naFrente().includes(PACOTE) && voltas < 4) {
            tecla(VOLTAR);
            voltas++;
            await dorme(2000);
          }
          exigir(naFrente().includes(PACOTE), `${rotulo}: ${voltas} toques em Voltar não trouxeram o app: ${naFrente()}`);
          exigir(sh(`pidof ${PACOTE}`).trim() === pid, `${rotulo}: o app reiniciou`);
          await ate('a mesma nota na Leitura', () => js(`!!${q('.leitura .cartao-link')}`));
          exigir(ler('Blocos.md') === linkado, `${rotulo}: a nota mudou`);
          exigir(!(await js(`${q('.aviso')}?.textContent ?? ''`)).includes('navegador'), `${rotulo}: a tela avisou que não abriu`);
          foto(`de-volta-${rotulo === 'cartão' ? 'cartao' : 'link'}`);
          obs.push(`${rotulo}: ${url} em ${frente.match(/u0 ([^ }]+)/)?.[1]}, ${voltas} Voltar`);
        }
      } finally {
        sh('pm enable com.google.android.apps.docs || true');
      }
      return obs.join('; ');
    });
    await caso('sem navegador: o endereço aparece na tela e o app continua', async () => {
      sh('am force-stop com.android.chrome');
      await abrirBlocos();
      const pid = sh(`pidof ${PACOTE}`).trim();
      sh('pm disable-user --user 0 com.android.chrome');
      try {
        await tocar(q('.leitura .link-web'), 4000);
        exigir(sh(`pidof ${PACOTE} || true`).trim() === pid, 'o app morreu');
        const frente = naFrente();
        if (!frente.includes(PACOTE)) return `outro app atende http sem o Chrome: ${frente}`;
        const aviso = await js(`${q('.aviso span')}?.textContent ?? ''`);
        foto('sem-navegador');
        exigir(aviso.includes('Não consegui abrir o navegador') && aviso.includes('exemplo.com'), `aviso: ${JSON.stringify(aviso)}`);
        return aviso;
      } finally {
        sh('pm enable com.android.chrome');
      }
    });
    await caso('tema escuro: colunas, cartão, comentário e diálogo', async () => {
      sh('cmd uimode night yes');
      await dorme(3500);
      try {
        await abrirBlocos();
        exigir(await js(`matchMedia('(prefers-color-scheme: dark)').matches`), 'a WebView não ficou escura');
        const fundo = await js(`getComputedStyle(document.body).backgroundColor`);
        foto('escuro-cartao-e-colunas');
        const comentada = '# Garantia\n\ndeve durar ==duas semanas==%%Bruno 2026-12-29: confirmar o prazo%% no máximo.\n\nprazo';
        writeFileSync(`${SAIDA}/garantia.md`, comentada);
        colocar(`${SAIDA}/garantia.md`, `${COFRE}/Garantia.md`);
        await reiniciar();
        await abrirNota('Garantia');
        await tocar(q('.topo button.alterna'), 2000);
        await tocar(q('.leitura .num-comentario'), 1500);
        await ate('o cartão do comentário', () => js(`!${q('.leitura .cartao-comentario')}.hidden`));
        foto('escuro-comentario');
        await tocar(q('.topo button.alterna'), 1500);
        await focarCampo();
        sh('input keycombination 113 123');
        for (let i = 0; i < 5; i++) sh('input keycombination 59 21');
        await ate('a seleção', () => js(`(() => { const c = ${q('textarea.editor')}; return c.value.slice(c.selectionStart, c.selectionEnd) === 'prazo'; })()`));
        await tocar(botaoBarra('marcas'), 900);
        await tocar(botaoBarra('comentar'), 1500);
        await ate('o diálogo', () => js(`!!${q('.dialogo input[aria-label="Comentário"]')}`));
        await tocar(comTexto('.dialogo button', 'Comentar'), 900);
        await ate('o motivo no diálogo', () => js(`!!${q('.recusa-dialogo')}`));
        foto('escuro-dialogo-recusa');
        await tocar(comTexto('.dialogo button', 'Cancelar'), 1200);
        exigir(ler('Garantia.md') === comentada, 'a nota mudou');
        return `fundo ${fundo}`;
      } finally {
        sh('cmd uimode night no');
      }
    });
  },

  // Diagnóstico (uma rodada): o `NotReadableError` é do app ou das leituras que o roteiro faz
  // ao mesmo tempo? Alterna sem e com elas; na falha, tenta ler o mesmo arquivo depois.
  async png() {
    await caso('PNG: oito escolhas, alternando sem e com as leituras do roteiro', async () => {
      const local = `${process.env.FOTOS}/a.png`;
      const linhas = [];
      for (let vez = 0; vez < 8; vez++) {
        const extra = vez % 2 === 1;
        sh('rm -f /sdcard/Pictures/a.png /sdcard/Pictures/b.jpg');
        adb('push', local, '/sdcard/Pictures/a.png');
        sh('content call --uri content://media/ --method scan_volume --arg external_primary >/dev/null 2>&1 || true');
        await dorme(3000);
        const nota = await novaNota();
        await focarCampo();
        digitar('foto');
        await arquivoFica(nota, 'foto');
        const anexos = () => sh(`ls '${COFRE}'`).split('\n').filter((n) => n.endsWith('.png'));
        const antes = new Set(anexos());
        await observar(extra);
        await tocar(botaoBarra('imagem'), 2500);
        await escolherNoSistema('a.png');
        const fim = await ate('a imagem ou o aviso', async () => {
          if (anexos().some((n) => !antes.has(n))) return 'entrou';
          return (await registro()).some((l) => l.startsWith('aviso Não consegui')) ? 'recusada' : null;
        }, 60000).catch((e) => e.message);
        await dorme(1500);
        let depois = '';
        if (fim !== 'entrou') {
          depois = await cdp('Runtime.evaluate', { awaitPromise: true, returnByValue: true, expression:
            `(async () => { await new Promise((ok) => setTimeout(ok, 3000));
              try { return 'releitura depois: ' + (await window.__arquivo.arrayBuffer()).byteLength + ' bytes'; }
              catch (e) { return 'releitura depois falhou: ' + e.name; } })()` }).then((r) => r.result.value, (e) => e.message);
        }
        const linha = `vez ${vez + 1} ${extra ? 'COM' : 'sem'} leituras do roteiro: ${fim}; ${(await registro()).join(' / ')}${depois ? '; ' + depois : ''}`;
        dizer(linha);
        linhas.push(linha);
      }
      return linhas.join(' || ');
    });
  },

  async ciclo() {
    await caso('ir para segundo plano logo depois de digitar', async () => {
      const nota = await novaNota();
      await focarCampo();
      digitar('antes');
      await arquivoFica(nota, 'antes');
      return digitarESair(nota, 'depois', 'antesdepois');
    });
    await caso('nota de 500 KB: segundo plano logo depois de digitar', async () => {
      let t = '';
      for (let i = 0; Buffer.byteLength(t) < 500 * 1024; i++) t += `coração 🦀 linha ${i}\n`;
      writeFileSync(`${SAIDA}/plano-500.md`, t);
      colocar(`${SAIDA}/plano-500.md`, `${COFRE}/Plano500.md`);
      await reiniciar();
      await abrirNota('Plano500');
      await ate('campo liberado', () => js(`!${q('textarea.editor')}.readOnly`), 60000);
      await focarCampo();
      await dorme(1500);
      sh('input keycombination 113 123');
      await ate('o cursor no fim', () => js(`(() => { const c = ${q('textarea.editor')}; return c.selectionStart === c.value.length; })()`), 20000);
      return digitarESair('Plano500.md', 'tchau', t + 'tchau');
    });
    await caso('Voltar do Android com o foco no campo: a lista abre sem aviso', async () => {
      const nota = await novaNota();
      await focarCampo();
      await observar();
      digitar('volta');
      tecla(VOLTAR); // fecha o teclado; o foco fica no campo
      await dorme(1500);
      exigir(await js(`document.activeElement === ${q('textarea.editor')}`), 'fechar o teclado tirou o foco do campo');
      tecla(VOLTAR);
      await ate('a lista', () => js(`!${q('textarea.editor')} && !!${comTexto('button', 'Nova nota')}`));
      await dorme(1500);
      foto('voltar-com-foco');
      const visto = await registro();
      exigir(!visto.some((v) => v.includes('Não consegui mandar')), `apareceu aviso: ${JSON.stringify(visto)}`);
      await arquivoFica(nota, 'volta');
    });
    await caso('matar o app depois do "Salvo"', async () => {
      const nota = await novaNota();
      await focarCampo();
      // Anota o que o indicador mostra: o "Salvo" de antes da digitação não vale; só o que
      // vem depois de "Salvando…".
      await js(`(() => { window.__estados = []; window.__olhaEstado?.disconnect();
        window.__olhaEstado = new MutationObserver(() => { const t = document.querySelector('.estado')?.textContent;
          if (t && window.__estados.at(-1) !== t) window.__estados.push(t); });
        window.__olhaEstado.observe(document.body, { childList: true, subtree: true, characterData: true }); return 1; })()`);
      digitar('guardado');
      await ate('o texto no campo', async () => (await campo()) === 'guardado');
      await ate('"Salvando…" e depois "Salvo"', () => js(`(() => { const e = window.__estados; const i = e.indexOf('Salvando…');
        return i >= 0 && e.indexOf('Salvo', i) > i; })()`));
      sh(`am force-stop ${PACOTE}`);
      const lido = ler(nota);
      await abrirApp();
      exigir(lido === 'guardado', `no arquivo: ${JSON.stringify(lido)}`);
      await abrirNota(nota.replace(/\.md$/, ''));
      exigir((await campo()) === 'guardado', 'ao reabrir o texto não é o mesmo');
      foto('reaberta');
    });
    // A tecla e a saída do campo na mesma tarefa: o Rust grava antes de o Dioxus redesenhar.
    await caso('tecla e saída do campo juntas: o indicador não fica em "Salvando…"', async () => {
      const nota = await novaNota();
      await focarCampo();
      for (const texto of ['um', 'um dois', 'um dois três']) {
        await focarCampo();
        await js(`(() => { const c = document.querySelector('textarea.editor'); c.value = ${JSON.stringify(texto)};
          c.dispatchEvent(new Event('input', { bubbles: true })); c.blur(); return 1; })()`);
        await arquivoFica(nota, texto);
        await dorme(2000);
        exigir((await estado()) === 'Salvo', `depois de "${texto}" o indicador ficou em ${await estado()}`);
      }
    });
    for (const [rotulo, arquivo, ext] of [['PNG pouco abaixo de 3 MB', 'a.png', 'png'], ['JPEG acima de 3 MB', 'b.jpg', 'jpg']]) {
      await caso(`imagem da galeria: ${rotulo}`, () => imagem(arquivo, ext));
    }
    await caso('tema escuro e fonte maior com a nota aberta: o app não fecha', async () => {
      const nota = await novaNota();
      await focarCampo();
      digitar('tema');
      await arquivoFica(nota, 'tema');
      const pid = sh(`pidof ${PACOTE}`).trim();
      try {
        sh('cmd uimode night yes');
        await dorme(3000);
        sh('settings put system font_scale 1.3');
        await dorme(3000);
        foto('tema-e-fonte');
        const depois = sh(`pidof ${PACOTE} || true`).trim();
        exigir(depois === pid, `o processo era ${pid} e passou a ${depois || 'nenhum'}`);
        exigir((await campo()) === 'tema', 'o campo perdeu o texto');
        await focarCampo();
        digitar('mais');
        await arquivoFica(nota, 'temamais');
        return `mesmo processo (${pid}) e a escrita continuou`;
      } finally {
        sh('cmd uimode night no');
        sh('settings put system font_scale 1.0');
      }
    });
  },
};

// O seletor de imagens é do sistema: acha a primeira miniatura (ou o arquivo pelo nome).
async function escolherNoSistema(arquivo) {
  const xmlDaTela = () => {
    sh('uiautomator dump /sdcard/ui.xml');
    return sh('cat /sdcard/ui.xml');
  };
  const nos = (xml) => (xml.match(/<node [^>]*>/g) || []).map((n) => {
    const a = (nome) => n.match(new RegExp(` ${nome}="([^"]*)"`))?.[1] || '';
    const b = a('bounds').match(/\d+/g)?.map(Number);
    return { texto: a('text'), desc: a('content-desc'), id: a('resource-id'), pacote: a('package'), x: b && (b[0] + b[2]) / 2, y: b && (b[1] + b[3]) / 2 };
  });
  let xml = '';
  const achado = await ate('o seletor de imagens do sistema', () => {
    xml = xmlDaTela();
    const l = nos(xml).filter((n) => n.pacote !== PACOTE);
    return l.find((n) => n.texto === arquivo) || l.find((n) => /^(Photo|Media|Image) taken/i.test(n.desc))
      || l.find((n) => /icon_thumbnail|thumbnail/.test(n.id));
  }, 30000).catch((e) => {
    writeFileSync(`${SAIDA}/seletor.xml`, xml);
    foto('seletor');
    throw e;
  });
  writeFileSync(`${SAIDA}/seletor-${arquivo}.xml`, xml);
  foto(`seletor-${arquivo}`);
  await toque(Math.round(achado.x), Math.round(achado.y), 2000);
  const confirmar = nos(xmlDaTela()).find((n) => n.pacote !== PACOTE && /^(Add|Done|Select|Open)( \(\d+\))?$/i.test(n.texto || n.desc));
  if (confirmar) await toque(Math.round(confirmar.x), Math.round(confirmar.y), 1500);
}

async function imagem(arquivo, ext) {
  const local = `${process.env.FOTOS}/${arquivo}`;
  const original = readFileSync(local);
  sh('rm -f /sdcard/Pictures/a.png /sdcard/Pictures/b.jpg');
  adb('push', local, `/sdcard/Pictures/${arquivo}`);
  sh('content call --uri content://media/ --method scan_volume --arg external_primary >/dev/null 2>&1 || true');
  await dorme(3000);
  const nota = await novaNota();
  await focarCampo();
  digitar('foto');
  await arquivoFica(nota, 'foto');
  const anexos = () => sh(`ls '${COFRE}'`).split('\n').filter((n) => n.endsWith('.' + ext));
  const antes = new Set(anexos());
  await observar();
  await tocar(botaoBarra('imagem'), 2500);
  await escolherNoSistema(arquivo);
  let nome;
  try {
    nome = await ate('a imagem no cofre', () => anexos().find((n) => !antes.has(n)), 90000);
  } catch (e) {
    throw new Error(`${e.message}; na página: ${JSON.stringify(await registro())}; campo: ${JSON.stringify(await campo())}`);
  }
  await arquivoFica(nota, `foto\n![[${nome}]]\n`, 20000);
  const gravada = lerBytes(nome);
  foto(`imagem-${ext}-na-nota`);
  const aviso = await js(`${q('.aviso span')}?.textContent ?? ''`);
  if (original.length <= 3 * 1024 * 1024) exigir(gravada.equals(original), `a imagem gravada (${gravada.length} bytes) difere da escolhida (${original.length})`);
  else {
    exigir(gravada.length <= 3 * 1024 * 1024 && gravada[0] === 0xff && gravada[1] === 0xd8, `a reduzida tem ${gravada.length} bytes`);
    exigir(aviso.includes('reduzida'), `sem o aviso de redução: ${JSON.stringify(aviso)}`);
  }
  await tocar(q('.topo button.alterna'), 2500);
  await ate('a imagem na Leitura', () => js(`(() => { const i = ${q('.leitura img')}; return !!(i && i.complete && i.naturalWidth > 0); })()`), 30000);
  foto(`imagem-${ext}-na-leitura`);
  const leituras = (await registro()).filter((l) => !l.startsWith('aviso '));
  return `${original.length} bytes escolhidos, ${gravada.length} gravados em "${nome}"${aviso ? `; aviso: ${aviso}` : ''}; leituras: ${leituras.join(', ')}`;
}

try {
  await abrirApp();
  dizer('app aberto; WebView em', JSON.stringify(webview), await js(`navigator.userAgent`));
  const rodape = await ate('o rodapé com a pasta do cofre', () => js(`${q('.rodape-cofre')}?.textContent ?? null`));
  COFRE = rodape.replace(/^Cofre:\s*/, '').trim().replace('/storage/emulated/0', '/data/media/0');
  const reserva = await js(`${q('.aviso span')}?.textContent ?? ${q('.aviso')}?.textContent ?? ''`);
  dizer('pasta do cofre no aparelho:', COFRE, reserva ? `(aviso na tela: ${reserva})` : '');
  dizer('cofre:', sh(`ls -la '${COFRE}' || true`));
  foto('inicio');
  await grupos[grupo]();
} catch (e) {
  resultados.push(['FALHOU', 'preparação do roteiro', e.stack]);
  foto('preparo');
}
ws?.close();
const resumo = resultados.map((r) => r.join(' | ')).join('\n')
  + `\nvezes em que o app terminou sozinho ao abrir: ${saidas}`
  + `\ncasos repetidos porque o sistema matou o app: ${repetidos}`
  + '\nerros de JavaScript vistos: ' + (erros.join(' || ') || 'nenhum') + '\n';
writeFileSync(`${SAIDA}/resultados-${grupo}.txt`, resumo);
console.log('\n' + resumo);
process.exit(resultados.some((r) => r[0] !== 'passou') ? 1 : 0);
