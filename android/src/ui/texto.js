// O caminho do texto digitado até o Rust (ver logica/espelho.rs). Instalado uma vez, no começo
// do app.
//
// O Dioxus manda o valor inteiro do campo a cada `input` (e a cada clique nele) num cabeçalho
// montado com `String.fromCharCode.apply`, que estoura acima de ~120 KB. Aqui o evento do campo
// é segurado na captura e vai só o trecho que mudou, em pedaços pequenos, por um campo escondido:
// o mesmo pedido síncrono, na ordem dos toques. O Rust confirma com `preventDefault`.
(function () {
  if (window.__texto) return;
  const PEDACO = 1500;
  const bases = new WeakMap(); // campo -> o texto que o Rust já tem
  const vistos = new WeakSet(); // canais já apresentados
  let segurando = 0;

  const comoNoCampo = (s) => s.replace(/\r\n?/g, '\n');
  const alto = (c) => c >= 0xd800 && c <= 0xdbff;
  const baixo = (c) => c >= 0xdc00 && c <= 0xdfff;
  // Metade de par sozinha não atravessa o JSON: vira o caractere de substituição (mesmo tamanho).
  const inteiro = (s) => s.replace(/[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/g, '\ufffd');

  // O trecho `a..b` de `antes` que vira `s`, sem partir par substituto.
  function diferenca(antes, depois) {
    const max = Math.min(antes.length, depois.length);
    let p = 0;
    while (p < max && antes.charCodeAt(p) === depois.charCodeAt(p)) p++;
    if (p && alto(antes.charCodeAt(p - 1))) p--;
    let f = 0;
    while (f < max - p && antes.charCodeAt(antes.length - 1 - f) === depois.charCodeAt(depois.length - 1 - f)) f++;
    if (f && baixo(antes.charCodeAt(antes.length - f))) f--;
    return { a: p, b: antes.length - f, s: depois.slice(p, depois.length - f) };
  }

  // Os pedaços de uma troca. `b` nulo é até o fim; `n` nulo não confere o tamanho.
  function partes(a, b, novo, n) {
    const texto = inteiro(novo);
    const lista = [];
    let i = 0;
    do {
      let f = Math.min(texto.length, i + PEDACO);
      if (f < texto.length && alto(texto.charCodeAt(f - 1))) f--;
      const s = texto.slice(i, f);
      lista.push(i ? { a: a + i, b: a + i, s, f: f === texto.length } : { a, b, s, n, f: f === texto.length });
      i = f;
    } while (i < texto.length);
    return lista;
  }

  function mandar(canal, parte) {
    canal.value = JSON.stringify(parte);
    const e = new Event('input', { bubbles: true, cancelable: true });
    canal.dispatchEvent(e);
    canal.value = '';
    return e.defaultPrevented;
  }

  // Aviso fora da árvore do Dioxus: vale mesmo depois de trocar de tela.
  window.__avisoSolto = (msg) => {
    let a = document.querySelector('.aviso-solto');
    if (!a) {
      a = document.createElement('div');
      a.className = 'aviso-solto';
      a.setAttribute('role', 'alert');
      a.addEventListener('click', () => a.remove());
      document.body.appendChild(a);
    }
    a.textContent = msg;
    clearTimeout(a.__fim);
    a.__fim = setTimeout(() => a.remove(), 9000);
  };

  // Manda o que mudou desde a última vez. `true` se o Rust está com o texto do campo.
  function enviar(ta) {
    const canal = ta.parentNode && ta.parentNode.querySelector('input.canal-texto');
    if (!canal) return false;
    const antes = bases.has(ta) ? bases.get(ta) : comoNoCampo(ta.defaultValue);
    const agora = ta.value;
    if (antes === agora) return true;
    const d = diferenca(antes, agora);
    const vai = (lista) => lista.every((p) => mandar(canal, p));
    // Recusado o trecho, vai o texto inteiro.
    if (vai(partes(d.a, d.b, d.s, antes.length)) || vai(partes(0, null, agora, null))) {
      bases.set(ta, agora);
      return true;
    }
    window.__avisoSolto('Não consegui mandar o texto para salvar. Copie o que escreveu antes de sair.');
    return false;
  }

  const eOCampo = (t) => !!(t && t.matches && t.matches('textarea.editor'));

  document.addEventListener('input', (e) => {
    if (!eOCampo(e.target)) return;
    // Sem entrega confirmada o evento segue para o Dioxus (vale em nota pequena).
    if (segurando || enviar(e.target)) e.stopPropagation();
  }, true);
  // Clique e `change` no campo também fariam o Dioxus serializar o texto inteiro.
  ['click', 'change'].forEach((nome) => document.addEventListener(nome, (e) => {
    if (eOCampo(e.target)) e.stopPropagation();
  }, true));
  // Conferência ao sair do campo e ao ir para segundo plano (não deve haver nada pendente).
  const despejar = () => document.querySelectorAll('textarea.editor').forEach(enviar);
  document.addEventListener('blur', (e) => {
    if (eOCampo(e.target) && !segurando) enviar(e.target);
  }, true);
  window.addEventListener('visibilitychange', despejar, true);
  window.addEventListener('pagehide', despejar, true);

  // Aperto de mão com cada canal novo: só depois dele uma nota grande aceita escrita.
  function apresentar(canal, vez) {
    if (!canal.isConnected) return;
    if (!mandar(canal, { pronto: true }) && vez < 40) setTimeout(() => apresentar(canal, vez + 1), 50);
  }
  function procurar() {
    document.querySelectorAll('input.canal-texto').forEach((c) => {
      if (vistos.has(c)) return;
      vistos.add(c);
      setTimeout(() => apresentar(c, 0), 0);
    });
  }
  new MutationObserver(procurar).observe(document, { childList: true, subtree: true });
  procurar();

  window.__texto = {
    // Enquanto uma troca de várias linhas acontece, nada sai; no fim sai uma vez só.
    segurar() { segurando++; },
    soltar(ta) {
      segurando = Math.max(0, segurando - 1);
      if (!segurando) enviar(ta);
    },
    diferenca,
    partes,
  };
})();
