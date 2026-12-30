// Enter em lista, tarefa ou citação: a mesma regra de `logica::formatar::enter`, para o Enter
// ser aplicado na hora, onde foi dado. As duas são conferidas pela mesma tabela
// (logica/casos_enter.json) e por um sorteio no CI (android/testes/js.mjs). O texto vem do
// `<textarea>`: só `\n`. Posições em UTF-16.
function enterMarkdown(texto, ini, fim) {
  const U64 = 18446744073709551615n;
  const branco = (c) => c === ' ' || c === '\t';
  // O `trim` do Rust (White_Space do Unicode): o do JavaScript difere em U+0085 e U+FEFF.
  const VAZIOS = '[\\t-\\r \\x85\\xa0\\u1680\\u2000-\\u200a\\u2028\\u2029\\u202f\\u205f\\u3000]+';
  const NO_COMECO = new RegExp('^' + VAZIOS);
  const NO_FIM = new RegExp(VAZIOS + '$');
  const apararComeco = (s) => s.replace(NO_COMECO, '');
  const apararFim = (s) => s.replace(NO_FIM, '');
  const inicioDaLinha = (p) => (p ? texto.lastIndexOf('\n', p - 1) + 1 : 0);
  const contar = (s, de, serve) => {
    let n = 0;
    while (de + n < s.length && serve(s[de + n])) n++;
    return n;
  };
  // Cada linha com a sua quebra.
  const linhas = (s) => s.match(/[^\n]*\n|[^\n]+$/g) || [];

  function fimDoFrontMatter() {
    const sem = texto.startsWith('\ufeff') ? texto.slice(1) : texto;
    if (!sem.startsWith('---\n')) return 0;
    let ate = texto.length - sem.length + 4;
    for (const linha of linhas(sem.slice(4))) {
      ate += linha.length;
      if (apararFim(linha) === '---') return ate;
    }
    return 0;
  }

  function emCodigo(inicio) {
    let aberto = null;
    let pos = fimDoFrontMatter();
    const dentro = (abre, fecha) => abre <= inicio && (inicio < fecha || (fecha === texto.length && inicio === fecha));
    for (const linha of linhas(texto.slice(pos))) {
      const conteudo = apararComeco(linha.replace(/[\r\n]+$/, ''));
      const marca = conteudo[0];
      const n = contar(conteudo, 0, (c) => c === marca);
      if (!aberto) {
        if ((marca === '`' || marca === '~') && n >= 3 && !(marca === '`' && conteudo.slice(n).includes('`'))) {
          aberto = { abre: pos, marca, n };
        }
      } else if (marca === aberto.marca && n >= aberto.n && !apararComeco(conteudo.slice(n))) {
        if (dentro(aberto.abre, pos + linha.replace(/[\r\n]+$/, '').length)) return true;
        aberto = null;
      }
      pos += linha.length;
    }
    return !!aberto && dentro(aberto.abre, texto.length);
  }

  function comecoDeItem(linha) {
    const n = contar(linha, 0, branco);
    let i = n;
    while (linha[i] === '>') {
      i++;
      if (linha[i] === ' ') i++;
    }
    const citacao = linha.slice(n, i);
    const resto = linha.slice(i);
    let marcador = null;
    let numero = null;
    const sinal = /^(?:([-+*])|(\d+)([.)]))/.exec(resto);
    if (sinal) {
      const tamanho = sinal[0].length;
      const espacos = contar(resto, tamanho, branco);
      if (espacos) {
        if (sinal[1]) marcador = sinal[1];
        else numero = { digitos: sinal[2], ponto: sinal[3] };
        i += tamanho + espacos;
      }
    }
    let tarefa = false;
    if (linha[i] === '[' && ' xX'.includes(linha[i + 1] || '?') && linha[i + 2] === ']') {
      const espacos = contar(linha, i + 3, branco);
      if (espacos) {
        tarefa = true;
        i += 3 + espacos;
      }
    }
    return { recuo: linha.slice(0, n), citacao, marcador, numero, tarefa, fim: i };
  }

  // Os itens abaixo que continuavam a sequência antiga andam um número.
  function renumerar(cauda, frente, ponto, depoisDe) {
    let esperado = depoisDe + 1n;
    let naCerca = false;
    let andando = true;
    let pronto = '';
    for (const linha of linhas(cauda)) {
      const sem = apararComeco(linha);
      if (sem.startsWith('```') || sem.startsWith('~~~')) naCerca = !naCerca;
      if (andando && !naCerca) {
        const c = comecoDeItem(linha.replace(/[\r\n]+$/, ''));
        if (c.marcador || c.numero) {
          const lead = c.recuo + c.citacao;
          if (lead === frente) {
            const v = c.numero;
            const valor = v ? BigInt(v.digitos) : null;
            if (v && v.ponto === ponto && valor <= U64 && valor === (esperado > U64 ? U64 : esperado)) {
              const proximo = valor >= U64 ? U64 : valor + 1n;
              pronto += lead + proximo + linha.slice(lead.length + v.digitos.length);
              esperado = proximo;
              continue;
            }
            andando = false;
          } else if (lead.length < frente.length) {
            andando = false;
          }
        }
      }
      pronto += linha;
    }
    return pronto;
  }

  // No meio de um par substituto vale o começo do caractere.
  const inteiro = (p) => (p > 0 && /[\ud800-\udbff][\udc00-\udfff]/.test(texto.slice(p - 1, p + 1)) ? p - 1 : p);
  const a = inteiro(Math.min(ini, fim));
  const b = inteiro(Math.max(ini, fim));

  if (texto.slice(a, b).includes('\n')) return null;
  const inicio = inicioDaLinha(a);
  let ate = texto.indexOf('\n', b);
  if (ate < 0) ate = texto.length;
  if (inicio < fimDoFrontMatter() || emCodigo(inicio)) return null;
  const linha = texto.slice(inicio, ate);
  const c = comecoDeItem(linha);
  const item = !!(c.marcador || c.numero);
  if ((!item && !c.citacao) || a < inicio + c.fim) return null;

  let depois;
  let cursor;
  if (!apararComeco(linha.slice(c.fim))) {
    let sobra;
    if (item) sobra = c.recuo + c.citacao;
    else if (c.citacao.endsWith('> ')) sobra = c.recuo + c.citacao.slice(0, -2);
    else if (c.citacao.endsWith('>')) sobra = c.recuo + c.citacao.slice(0, -1);
    else sobra = c.recuo;
    cursor = inicio + sobra.length;
    const anteriores = texto.slice(0, inicio).replace(/\n$/, '').split('\n');
    // Sair de uma citação pede uma linha em branco: a de baixo ainda pertenceria a ela.
    if (!item && !sobra.includes('>') && inicio && apararComeco(anteriores[anteriores.length - 1]).startsWith('>')) {
      sobra = '\n' + sobra;
      cursor += 1;
    }
    depois = texto.slice(0, inicio) + sobra + texto.slice(ate);
  } else {
    let segue = '\n' + c.recuo + c.citacao;
    let numero = null;
    if (c.numero) {
      numero = BigInt(c.numero.digitos);
      if (numero >= U64) return null;
      segue += `${numero + 1n}${c.numero.ponto} `;
    } else if (c.marcador) {
      segue += c.marcador + ' ';
    }
    if (item && c.tarefa) segue += '[ ] ';
    cursor = a + segue.length;
    depois = texto.slice(0, a) + segue + texto.slice(b);
    if (numero !== null) {
      const cauda = ate + segue.length - (b - a);
      depois = depois.slice(0, cauda) + renumerar(depois.slice(cauda), c.recuo + c.citacao, c.numero.ponto, numero);
    }
  }

  // A menor troca, começando no máximo onde estava o cursor.
  const max = Math.min(texto.length, depois.length, a);
  let p = 0;
  while (p < max && texto[p] === depois[p]) p++;
  if (p && /[\ud800-\udbff]/.test(texto[p - 1])) p--;
  let s = 0;
  const sobraMax = Math.min(texto.length, depois.length) - p;
  while (s < sobraMax && texto[texto.length - 1 - s] === depois[depois.length - 1 - s]) s++;
  if (s && /[\udc00-\udfff]/.test(texto[texto.length - s])) s--;
  return { ini: p, fim: texto.length - s, novo: depois.slice(p, depois.length - s), sini: cursor, sfim: cursor };
}
