// Confere o JavaScript do app contra as mesmas tabelas dos testes em Rust. Sem dependências.
//   node testes/js.mjs                      confere as duas tabelas
//   node testes/js.mjs casos-sorteados.json também compara o enter.js com o sorteio do Rust
//   node testes/js.mjs --gerar              refaz src/logica/casos_espelho.json
import { readFileSync, writeFileSync } from 'node:fs';

const raiz = new URL('../src/', import.meta.url);
const ler = (nome) => readFileSync(new URL(nome, raiz), 'utf8');
let falhas = 0;
const confere = (nome, ok, extra) => {
  if (ok) return;
  if (falhas++ < 10) console.log('FALHA', nome, JSON.stringify(extra));
};

const enterMarkdown = new Function(ler('ui/enter.js') + '\nreturn enterMarkdown;')();
const aplicado = (texto, a, b) => {
  const m = enterMarkdown(texto, a, b);
  return m ? { t: texto.slice(0, m.ini) + m.novo + texto.slice(m.fim), c: m.sfim } : null;
};

// A tabela: `¦` é o cursor (ou as pontas da seleção); null é o Enter comum.
const tabela = JSON.parse(ler('logica/casos_enter.json'));
for (const [entrada, saida] of tabela) {
  const pontas = entrada.split('¦');
  const texto = pontas.join('');
  const a = pontas[0].length;
  const b = pontas.length > 2 ? a + pontas[1].length : a;
  const r = aplicado(texto, a, b);
  const marcado = r && r.t.slice(0, r.c) + '¦' + r.t.slice(r.c);
  confere('enter ' + JSON.stringify(entrada), marcado === saida, { marcado, saida });
}
console.log(`enter: ${tabela.length} casos da tabela`);

const sorteados = process.argv[2] && !process.argv[2].startsWith('--') ? process.argv[2] : null;
if (sorteados) {
  const casos = JSON.parse(readFileSync(sorteados, 'utf8'));
  let continuados = 0;
  for (const { t, a, b, s } of casos) {
    const r = aplicado(t, a, b);
    if (s) continuados++;
    confere('sorteio', (r === null && s === null) || (r && s && r.t === s.t && r.c === s.c), { t, a, b, rust: s, js: r });
  }
  confere('o sorteio exercita a regra', continuados > casos.length / 20, { continuados, total: casos.length });
  console.log(`enter: ${casos.length} casos sorteados pelo Rust, ${continuados} com continuação`);
}

// O texto.js roda no navegador; aqui só as contas dele, com uma página de mentira.
const janela = { addEventListener() {} };
const documento = { addEventListener() {}, querySelectorAll: () => [] };
new Function('window', 'document', 'MutationObserver', ler('ui/texto.js'))(janela, documento, class { observe() {} });
const { diferenca, partes, resumo } = janela.__texto;
const longo = 'ação 🦀 '.repeat(700);
const pares = [
  ['', 'a'], ['a', ''], ['abc', 'abXc'], ['um dois', 'um **dois**'], ['coração', 'coraçã'],
  ['a🦀b', 'a🦁b'], ['a🦀b', 'ab'], ['ab', 'a🦀b'], ['🦀🦀', '🦀x🦀'], ['aaaa', 'aaaaaa'],
  ['linha\nlinha\n', 'linha\nnova\nlinha\n'], ['ini fim', 'ini ' + longo + 'fim'], [longo, ''],
  ['x', 'y' + '🦀'.repeat(1500)], [longo, longo + '!'],
];
const casosEspelho = pares.map(([antes, depois]) => {
  const d = diferenca(antes, depois);
  return { antes, depois, resumo: resumo(depois), partes: partes(d.a, d.b, d.s, antes.length) };
});
// O texto inteiro de novo (quando o Rust recusa o trecho).
casosEspelho.push({ antes: 'qualquer coisa', depois: longo, resumo: resumo(longo), partes: partes(0, null, longo, null) });
for (const c of casosEspelho) {
  let t = c.antes;
  for (const p of c.partes) t = t.slice(0, p.a) + p.s + t.slice(p.b ?? t.length);
  confere('pedaços', t === c.depois && c.partes.every((p) => p.s.length <= 1500 && p.s.isWellFormed()), c.antes.slice(0, 40));
}
const gerado = JSON.stringify(casosEspelho) + '\n';
if (process.argv[2] === '--gerar') writeFileSync(new URL('logica/casos_espelho.json', raiz), gerado);
else confere('casos_espelho.json em dia (rode com --gerar)', ler('logica/casos_espelho.json').replace(/\r\n/g, '\n') === gerado, {});
console.log(`texto: ${casosEspelho.length} casos do espelho`);

// A conferência ao sair do campo: avisa quando o texto ficou sem ir, e só então.
const sair = async ({ pendente, fica }) => {
  const ouvintes = {};
  const pagina = {
    addEventListener: (nome, f) => (ouvintes[nome] ||= []).push(f),
    querySelectorAll: () => [],
  };
  const avisos = [];
  const janelaNova = { addEventListener() {} };
  new Function('window', 'document', 'MutationObserver', ler('ui/texto.js'))(janelaNova, pagina, class { observe() {} });
  janelaNova.__avisoSolto = (msg) => avisos.push(msg);
  let ligado = true;
  const canal = { value: '', dispatchEvent: (e) => { if (ligado) e.preventDefault(); } };
  const campo = { value: 'velho', defaultValue: 'velho', isConnected: true, matches: () => true, parentNode: { querySelector: () => canal } };
  const dispara = (nome) => ouvintes[nome].forEach((f) => f({ target: campo, stopPropagation() {} }));
  campo.value = 'velho e novo';
  dispara('input');
  // O Dioxus soltou o canal; o `blur` chega antes de o campo sair da página.
  ligado = false;
  if (pendente) campo.value += ' que não foi';
  dispara('blur');
  const naHora = avisos.length;
  campo.isConnected = fica;
  await new Promise((ok) => setTimeout(ok, 5));
  return [naHora, avisos.length];
};
for (const [nome, caso, esperado] of [
  ['campo saindo, texto já salvo', { pendente: false, fica: false }, [0, 0]],
  ['campo na tela, canal recusa', { pendente: false, fica: true }, [0, 1]],
  ['campo saindo, texto por enviar', { pendente: true, fica: false }, [1, 1]],
  ['campo na tela, texto por enviar', { pendente: true, fica: true }, [1, 1]],
]) {
  const visto = await sair(caso);
  confere('aviso: ' + nome, visto[0] === esperado[0] && visto[1] === esperado[1], { visto, esperado });
}
console.log('texto: 4 casos de aviso na saída do campo');

// O indicador: "Salvando…" na própria tecla, só com texto novo que o Rust aceitou, e no mesmo
// nó de texto (o Dioxus continua a redesenhá-lo).
{
  const ouvintes = {};
  const pagina = {
    addEventListener: (nome, f) => (ouvintes[nome] ||= []).push(f),
    querySelectorAll: () => [],
  };
  const janelaNova = { addEventListener() {} };
  new Function('window', 'document', 'MutationObserver', ler('ui/texto.js'))(janelaNova, pagina, class { observe() {} });
  janelaNova.__avisoSolto = () => {};
  let aceita = true;
  const canal = { value: '', dispatchEvent: (e) => { if (aceita) e.preventDefault(); } };
  const texto = { nodeValue: 'Salvo' };
  const aviso = { className: 'estado salvo', firstChild: texto };
  const procurar = (s) => (s.startsWith('input') ? canal : aviso.className === 'estado salvo' ? aviso : null);
  const campo = { value: 'a', defaultValue: 'a', matches: () => true, parentNode: { querySelector: procurar } };
  const tecla = () => ouvintes.input.forEach((f) => f({ target: campo, stopPropagation() {} }));
  tecla();
  confere('indicador: tecla sem texto novo', texto.nodeValue === 'Salvo', aviso);
  aceita = false;
  campo.value = 'ab';
  tecla();
  confere('indicador: canal recusa', texto.nodeValue === 'Salvo', aviso);
  aceita = true;
  tecla();
  confere('indicador: na própria tecla', texto.nodeValue === 'Salvando…' && aviso.className === 'estado salvando' && aviso.firstChild === texto, aviso);
  aviso.className = 'estado erro';
  texto.nodeValue = 'Não salvou: x';
  campo.value = 'abc';
  tecla();
  confere('indicador: o erro fica na tela', texto.nodeValue === 'Não salvou: x', aviso);
}
console.log('texto: indicador de salvamento');

// Enter do teclado da tela com palavra sublinhada: a quebra entra sem `beforeinput` cancelável e
// o marcador é posto depois, a partir do `input`.
const comQuebra = async (antes, depois) => {
  const ouvintes = {};
  const campo = {
    value: antes, readOnly: false, isConnected: true,
    selectionStart: antes.length, selectionEnd: antes.length,
    setSelectionRange(a, b) { this.selectionStart = a; this.selectionEnd = b; },
    setRangeText(novo, a, b) {
      this.value = this.value.slice(0, a) + novo + this.value.slice(b);
      this.setSelectionRange(a + novo.length, a + novo.length);
    },
    focus() {}, dispatchEvent() {},
  };
  const pagina = {
    activeElement: campo,
    documentElement: { style: { setProperty() {}, removeProperty() {} } },
    addEventListener: (nome, f) => (ouvintes[nome] ||= []).push(f),
    removeEventListener() {},
    querySelector: (s) => (s === 'textarea.editor' ? campo : null),
    querySelectorAll: () => [],
    execCommand: () => false,
  };
  const Assincrona = (async () => {}).constructor;
  new Assincrona('window', 'document', 'history', 'dioxus', ler('ui/enter.js') + ler('ui/barra.js'))(
    {}, pagina, {}, { send() {}, recv: () => new Promise(() => {}) },
  ).catch((e) => confere('barra.js sobe', false, e.message));
  const dispara = (nome, alvo, extra) => (ouvintes[nome] || []).forEach((f) => f({ target: alvo, preventDefault() {}, ...extra }));
  dispara('compositionstart', campo, { type: 'compositionstart' });
  dispara('beforeinput', campo, { inputType: 'insertCompositionText', data: depois.slice(antes.length), isComposing: true, cancelable: false });
  campo.value = depois;
  campo.setSelectionRange(depois.length, depois.length);
  dispara('input', {}, {}); // o `input` do canal do texto.js chega antes
  dispara('input', campo, { inputType: 'insertCompositionText', isComposing: true });
  await new Promise((ok) => setTimeout(ok, 2));
  const comSublinhado = campo.value;
  dispara('compositionend', campo, { type: 'compositionend' });
  await new Promise((ok) => setTimeout(ok, 2));
  return [comSublinhado, campo.value];
};
const quebrasSublinhadas = [
  ['- um\n- dois', '- um\n- dois\n', '- um\n- dois\n- '],
  ['- [x] um', '- [x] um\n', '- [x] um\n- [ ] '],
  ['1. um', '1. um\n', '1. um\n2. '],
  ['- um\n- ', '- um\n- \n', '- um\n'],
  ['texto', 'texto\n', 'texto\n'],
];
for (const [antes, quebrado, esperado] of quebrasSublinhadas) {
  const [durante, fim] = await comQuebra(antes, quebrado);
  confere('enter sublinhado ' + JSON.stringify(antes), durante === quebrado && fim === esperado, { durante, fim, esperado });
}
console.log(`enter: ${quebrasSublinhadas.length} casos com palavra sublinhada`);

// Imagem: com o FileReader falhando, os mesmos bytes saem pelo arrayBuffer.
const fonteLeitura = ler('ui/barra.js').replace(/\r/g, '').match(/function peloLeitor[\s\S]*?\nasync function emBase64[\s\S]*?\n}\n/)[0];
class LeitorQueFalha {
  readAsDataURL() {
    this.error = new Error('NotReadableError');
    setTimeout(() => this.onerror(), 0);
  }
}
const emBase64 = new Function('FileReader', fonteLeitura + 'return emBase64;')(LeitorQueFalha);
const bytesDaImagem = Uint8Array.from({ length: 100003 }, (_, i) => (i * 31 + 7) % 256);
const emTexto = await emBase64(new Blob([bytesDaImagem]));
confere('imagem sem FileReader', emTexto === Buffer.from(bytesDaImagem).toString('base64'), emTexto.length);
console.log('imagem: leitura de reserva');

console.log(falhas ? `${falhas} FALHA(S)` : 'tudo ok');
process.exit(falhas ? 1 : 0);
