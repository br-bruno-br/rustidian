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

console.log(falhas ? `${falhas} FALHA(S)` : 'tudo ok');
process.exit(falhas ? 1 : 0);
