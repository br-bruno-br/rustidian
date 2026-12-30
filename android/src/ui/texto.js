// O caminho do texto digitado até o Rust (ver logica/espelho.rs). Instalado uma vez, no começo
// do app.
//
// O Dioxus manda o valor inteiro do campo a cada `input` (e a cada clique nele) num cabeçalho
// montado com `String.fromCharCode.apply`, que estoura acima de ~120 KB. Aqui o evento do campo
// é segurado na captura e vai só o trecho que mudou, em pedaços pequenos, por um campo escondido:
// o mesmo pedido síncrono, na ordem dos toques. O Rust confirma com `preventDefault`.
(function () {
  // Rodar de novo (o campo de uma nota grande ganhou o foco) é pedir outra apresentação.
  if (window.__texto) {
    window.__texto.tentar();
    return;
  }
  const PEDACO = 1500;
  // campo -> o texto que o Rust já tem; `null` é "não sei": o próximo envio leva tudo.
  const bases = new WeakMap();
  const vistos = new WeakSet(); // canais já vistos
  const confirmados = new WeakSet(); // canais que o Rust já respondeu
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

  // FNV-1a das unidades UTF-16: a mesma conta de logica/espelho.rs.
  function resumo(s) {
    let h = 0x811c9dc5;
    for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 0x01000193);
    return h >>> 0;
  }

  const canalDe = (ta) => ta.parentNode && ta.parentNode.querySelector('input.canal-texto');

  const FALHOU = 'Não consegui mandar o texto para salvar. Copie o que escreveu antes de sair.';

  // Manda o que mudou desde a última vez. `true` se o Rust está com o texto do campo.
  // `quieto`: na falha quem chama decide se há o que avisar.
  function enviar(ta, quieto) {
    const canal = canalDe(ta);
    // Sem canal o texto vai pelo caminho comum do Dioxus: aqui não se sabe o que chegou.
    if (!canal) {
      bases.set(ta, null);
      return false;
    }
    const antes = bases.has(ta) ? bases.get(ta) : comoNoCampo(ta.defaultValue);
    const agora = ta.value;
    if (antes === agora) return true;
    const vai = (lista) => lista.every((p) => mandar(canal, p));
    let foi = false;
    if (antes !== null) {
      const d = diferenca(antes, agora);
      foi = vai(partes(d.a, d.b, d.s, antes.length));
    }
    // Base desconhecida, ou trecho recusado: vai o texto inteiro.
    if (foi || vai(partes(0, null, agora, null))) {
      bases.set(ta, agora);
      return true;
    }
    bases.set(ta, null);
    if (!quieto) window.__avisoSolto(FALHOU);
    return false;
  }

  // Ao sair do campo ou da tela: o Rust confere tamanho e resumo; se divergir, vai tudo.
  function conferir(ta) {
    if (segurando || !enviar(ta)) return;
    const texto = inteiro(ta.value);
    if (mandar(canalDe(ta), { resumo: resumo(texto), n: texto.length })) return;
    bases.set(ta, null);
    // Aqui não havia nada por enviar. Quando o campo focado sai da página o Chrome dá `blur`
    // depois de o Dioxus ter soltado o canal: só é falha se o campo continuar na tela.
    if (enviar(ta, true)) return;
    setTimeout(() => {
      if (ta.isConnected && bases.get(ta) === null) window.__avisoSolto(FALHOU);
    }, 0);
  }

  // O indicador diz "Salvando…" na própria tecla, sem esperar o redesenho; "Salvo" só o Rust
  // volta a dizer. Mexe no texto que o Dioxus já criou (`nodeValue`), sem trocar o nó, para o
  // próximo redesenho dele continuar valendo; um erro na tela não é coberto.
  function salvando(ta) {
    const aviso = ta.parentNode && ta.parentNode.querySelector('.estado.salvo');
    if (!aviso || !aviso.firstChild) return;
    aviso.firstChild.nodeValue = 'Salvando…';
    aviso.className = 'estado salvando';
  }

  // Envia e, se foi texto novo (o Rust acabou de marcar a nota como não gravada), avisa.
  function digitou(ta) {
    const antes = bases.get(ta);
    const foi = enviar(ta);
    if (foi && bases.get(ta) !== antes) salvando(ta);
    return foi;
  }

  const eOCampo = (t) => !!(t && t.matches && t.matches('textarea.editor'));

  document.addEventListener('input', (e) => {
    if (!eOCampo(e.target)) return;
    // Sem entrega confirmada o evento segue para o Dioxus (vale em nota pequena).
    if (segurando || digitou(e.target)) e.stopPropagation();
  }, true);
  // Clique e `change` no campo também fariam o Dioxus serializar o texto inteiro.
  ['click', 'change'].forEach((nome) => document.addEventListener(nome, (e) => {
    if (eOCampo(e.target)) e.stopPropagation();
  }, true));
  // Conferência ao sair do campo, ao ir para segundo plano, no Voltar e nos botões do topo
  // (Ler, voltar, renomear, apagar): antes de o Rust fazer a parte dele.
  const campos = () => document.querySelectorAll('textarea.editor');
  const conferirTudo = () => campos().forEach(conferir);
  document.addEventListener('blur', (e) => {
    if (eOCampo(e.target)) conferir(e.target);
  }, true);
  document.addEventListener('click', (e) => {
    if (e.target && e.target.closest && e.target.closest('.topo button')) conferirTudo();
  }, true);
  window.addEventListener('visibilitychange', conferirTudo, true);
  window.addEventListener('pagehide', conferirTudo, true);
  // A ponte (ui/ponte.rs) é instalada depois: este ouvinte corre antes dela.
  window.addEventListener('popstate', conferirTudo);
  // O que o campo já tinha quando este script subiu pode ter ido por outro caminho.
  campos().forEach((ta) => bases.set(ta, null));

  // Aperto de mão com cada canal novo: só depois dele uma nota grande aceita escrita.
  function apresentar(canal, vez) {
    if (!canal.isConnected || confirmados.has(canal)) return;
    if (mandar(canal, { pronto: true })) confirmados.add(canal);
    else if (vez < 40) setTimeout(() => apresentar(canal, vez + 1), 50);
  }
  // De novo, para os canais que ainda não responderam.
  const tentar = () => document.querySelectorAll('input.canal-texto').forEach((c) => apresentar(c, 39));
  document.addEventListener('pointerdown', (e) => {
    if (eOCampo(e.target) && e.target.readOnly) tentar();
  }, true);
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
      if (!segurando) digitou(ta);
    },
    tentar,
    diferenca,
    partes,
    resumo,
  };
})();
