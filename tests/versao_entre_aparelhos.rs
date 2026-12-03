//! Aparelhos com versões diferentes do Rustidian sincronizando o mesmo cofre.
//!
//! Com atualização automática, um aparelho novo pode gravar uma nota num formato que o aparelho
//! velho ainda não conhece (aqui: um blob com `VERSAO_BLOB` maior). O velho NÃO pode apagar nem
//! sobrescrever essa nota, não pode parar de sincronizar as outras, e tem de avisar em português
//! que precisa atualizar; quando atualizar, tudo se resolve pelo caminho normal.
//!
//! O "aparelho novo" é simulado no servidor em memória: um blob de verdade com o primeiro byte
//! (a versão do formato) trocado. Nada aqui usa rede nem o estado real do usuário.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use nota_cripto::{ChaveCofre, VERSAO_BLOB};
use nota_sync::memoria::Chamada;
use nota_sync::protocolo::ItemRemoto;
use nota_sync::protocolo::{CABECALHO_VERSAO, VERSAO_PROTOCOLO};
use nota_sync::{Config, Opcoes, Relatorio, Remoto, RemotoHttp, RemotoMemoria, Sincronizador};

struct Aparelho {
    cofre: tempfile::TempDir,
    _estado: tempfile::TempDir,
    sinc: Sincronizador<RemotoMemoria>,
}

impl Aparelho {
    fn novo(nome: &str, central: &RemotoMemoria, chave: &ChaveCofre) -> Self {
        Self::com_remoto(nome, central.outro_aparelho(), chave)
    }

    fn com_remoto(nome: &str, remoto: RemotoMemoria, chave: &ChaveCofre) -> Self {
        let cofre = tempfile::tempdir().unwrap();
        let estado = tempfile::tempdir().unwrap();
        let sinc = Sincronizador::novo(
            Opcoes {
                cofre: cofre.path().to_path_buf(),
                estado: estado.path().join("sync.redb"),
                aparelho: nome.into(),
            },
            ChaveCofre::de_bytes(&chave.bytes()[..]).unwrap(),
            remoto,
        )
        .unwrap();
        Self {
            cofre,
            _estado: estado,
            sinc,
        }
    }

    fn escrever(&self, rel: &str, texto: &str) {
        let p = self.cofre.path().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, texto).unwrap();
    }

    fn ler(&self, rel: &str) -> Option<String> {
        fs::read_to_string(self.cofre.path().join(rel)).ok()
    }

    fn apagar(&self, rel: &str) {
        fs::remove_file(self.cofre.path().join(rel)).unwrap();
    }

    fn ciclo(&mut self) -> Relatorio {
        self.sinc.ciclo().expect("o ciclo não pode falhar")
    }

    fn conflitos(&self) -> Vec<String> {
        let mut v = Vec::new();
        for e in fs::read_dir(self.cofre.path()).unwrap().flatten() {
            let nome = e.file_name().to_string_lossy().to_string();
            if nome.contains("(conflito ") {
                v.push(nome);
            }
        }
        v
    }
}

/// Um servidor, uma chave e o aparelho "velho" (o que o teste observa).
struct Cenario {
    central: RemotoMemoria,
    chave: ChaveCofre,
}

impl Cenario {
    fn novo() -> Self {
        Self {
            central: RemotoMemoria::novo(),
            chave: ChaveCofre::nova(),
        }
    }

    fn aparelho(&self, nome: &str) -> Aparelho {
        Aparelho::novo(nome, &self.central, &self.chave)
    }

    fn id(&self, caminho: &str) -> String {
        self.chave.id_de(caminho).unwrap().0
    }

    fn item(&self, caminho: &str) -> ItemRemoto {
        self.central
            .item(&self.id(caminho))
            .expect("item no servidor")
    }

    /// O que um aparelho de versão futura faz: grava a nota num blob com versão de formato
    /// maior que a conhecida. O índice do servidor avança normalmente.
    fn publicar_versao_futura(&self, caminho: &str, texto: &str) -> ItemRemoto {
        let id = self.id(caminho);
        let mut blob = self.chave.cifrar(caminho, texto.as_bytes()).unwrap();
        assert_eq!(blob[0], VERSAO_BLOB);
        blob[0] = VERSAO_BLOB + 1;
        let mut remoto = self.central.outro_aparelho();
        let hash = remoto.enviar_blob(&blob).unwrap();
        let base = self.central.item(&id).map_or(0, |i| i.versao);
        remoto.publicar(&id, base, &hash, false).unwrap().unwrap();
        self.item(caminho)
    }

    /// O aparelho antigo foi atualizado e o novo (ou um terceiro) grava no formato que ele lê.
    fn publicar_legivel(&self, caminho: &str, texto: &str) -> ItemRemoto {
        let id = self.id(caminho);
        let blob = self.chave.cifrar(caminho, texto.as_bytes()).unwrap();
        let mut remoto = self.central.outro_aparelho();
        let hash = remoto.enviar_blob(&blob).unwrap();
        let base = self.central.item(&id).map_or(0, |i| i.versao);
        remoto.publicar(&id, base, &hash, false).unwrap().unwrap();
        self.item(caminho)
    }
}

fn aviso_de(rel: &Relatorio, nota: &str) -> String {
    let achados: Vec<&String> = rel.recusados.iter().filter(|r| r.contains(nota)).collect();
    assert_eq!(
        achados.len(),
        1,
        "esperava um aviso sobre {nota}: {:?}",
        rel.recusados
    );
    achados[0].clone()
}

#[test]
fn nota_de_versao_futura_nao_apaga_nem_trava_as_outras() {
    let c = Cenario::novo();
    let mut velho = c.aparelho("velho");
    let mut outro = c.aparelho("outro");
    velho.escrever("n.md", "original");
    velho.escrever("m.md", "m1");
    velho.ciclo();
    outro.ciclo();
    assert_eq!(outro.ler("n.md").as_deref(), Some("original"));

    let futuro = c.publicar_versao_futura("n.md", "texto do aparelho novo");
    // Enquanto isso, as outras notas seguem o caminho normal nos dois sentidos.
    outro.escrever("o.md", "do outro");
    outro.ciclo();
    velho.escrever("m.md", "m2");

    let rel = velho.ciclo();
    let aviso = aviso_de(&rel, "n.md");
    assert!(
        aviso.contains("versão mais nova") && aviso.contains("atualize o Rustidian"),
        "{aviso}"
    );
    assert_eq!(
        velho.ler("n.md").as_deref(),
        Some("original"),
        "nota local intacta"
    );
    assert_eq!(
        velho.ler("o.md").as_deref(),
        Some("do outro"),
        "outra nota desceu"
    );
    assert_eq!(c.item("m.md").versao, 2, "outra nota subiu");
    assert_eq!(c.item("n.md"), futuro, "o servidor não mudou nada em n.md");
    assert!(!c.item("n.md").apagado);
    assert!(velho.conflitos().is_empty());

    // De novo, no ciclo seguinte: ainda pendente, ainda avisando, sem estragar nada.
    let rel = velho.ciclo();
    aviso_de(&rel, "n.md");
    assert_eq!(c.item("n.md"), futuro);
}

#[test]
fn edicao_local_nao_sobrescreve_a_nota_de_versao_futura() {
    let c = Cenario::novo();
    let mut velho = c.aparelho("velho");
    velho.escrever("n.md", "original");
    velho.ciclo();
    let futuro = c.publicar_versao_futura("n.md", "texto do aparelho novo");

    velho.escrever("n.md", "editado no aparelho velho");
    let rel = velho.ciclo();
    aviso_de(&rel, "n.md");
    assert_eq!(
        c.item("n.md"),
        futuro,
        "a versão do aparelho novo não pode ser pisada"
    );
    assert_eq!(
        velho.ler("n.md").as_deref(),
        Some("editado no aparelho velho")
    );

    // O aparelho velho é atualizado e a nota do aparelho novo vira legível: edição local e
    // edição remota divergem, então vira conflito (as duas versões ficam), como sempre.
    c.publicar_legivel("n.md", "texto do aparelho novo");
    let rel = velho.ciclo();
    assert!(rel.recusados.is_empty(), "{:?}", rel.recusados);
    assert_eq!(velho.ler("n.md").as_deref(), Some("texto do aparelho novo"));
    let conflitos = velho.conflitos();
    assert_eq!(conflitos.len(), 1, "{conflitos:?}");
    assert_eq!(
        velho.ler(&conflitos[0]).as_deref(),
        Some("editado no aparelho velho")
    );
}

#[test]
fn apagar_localmente_nao_apaga_a_nota_de_versao_futura() {
    let c = Cenario::novo();
    let mut velho = c.aparelho("velho");
    velho.escrever("n.md", "original");
    velho.ciclo();
    let futuro = c.publicar_versao_futura("n.md", "texto do aparelho novo");

    velho.apagar("n.md");
    let rel = velho.ciclo();
    aviso_de(&rel, "n.md");
    assert_eq!(
        c.item("n.md"),
        futuro,
        "nada de lápide por cima da versão nova"
    );
    assert!(!c.item("n.md").apagado);
}

#[test]
fn copia_local_sem_historico_nao_pisa_na_nota_de_versao_futura() {
    // Aparelho que ainda não sincronizou esta nota, mas já tem um arquivo com o mesmo caminho.
    let c = Cenario::novo();
    let futuro = {
        let mut primeiro = c.aparelho("primeiro");
        primeiro.escrever("n.md", "original");
        primeiro.ciclo();
        c.publicar_versao_futura("n.md", "texto do aparelho novo")
    };
    let mut velho = c.aparelho("velho");
    velho.escrever("n.md", "cópia antiga que eu já tinha");
    let rel = velho.ciclo();
    aviso_de(&rel, "n.md");
    assert_eq!(c.item("n.md"), futuro);
    assert_eq!(
        velho.ler("n.md").as_deref(),
        Some("cópia antiga que eu já tinha")
    );
}

#[test]
fn nota_nova_de_versao_futura_fica_pendente_e_baixa_depois_de_atualizar() {
    let c = Cenario::novo();
    let mut velho = c.aparelho("velho");
    velho.escrever("a.md", "a");
    velho.ciclo();
    c.publicar_versao_futura("nova.md", "criada no aparelho novo");

    let rel = velho.ciclo();
    let aviso = aviso_de(&rel, "versão mais nova");
    assert!(aviso.contains("atualize o Rustidian"), "{aviso}");
    assert!(velho.ler("nova.md").is_none());
    assert_eq!(velho.ler("a.md").as_deref(), Some("a"));

    // Atualizado, o aparelho lê o que antes não lia.
    c.publicar_legivel("nova.md", "criada no aparelho novo");
    let rel = velho.ciclo();
    assert!(rel.recusados.is_empty(), "{:?}", rel.recusados);
    assert_eq!(
        velho.ler("nova.md").as_deref(),
        Some("criada no aparelho novo")
    );
}

#[test]
fn nota_de_versao_futura_nao_e_baixada_de_novo_a_cada_ciclo() {
    let c = Cenario::novo();
    let baixadas = Arc::new(AtomicUsize::new(0));
    let contador = Arc::clone(&baixadas);
    let remoto = c.central.outro_aparelho().com_gancho(move |chamada| {
        if chamada == Chamada::BaixarBlob {
            contador.fetch_add(1, Ordering::SeqCst);
        }
    });
    let mut velho = Aparelho::com_remoto("velho", remoto, &c.chave);
    c.publicar_versao_futura("grande.md", "pretende ser enorme");
    for _ in 0..3 {
        let rel = velho.ciclo();
        aviso_de(&rel, "versão mais nova");
    }
    assert_eq!(
        baixadas.load(Ordering::SeqCst),
        1,
        "só a primeira vez baixa"
    );
}

// ------------------------------------------------- identificação em toda requisição

/// Um servidor de uma resposta só: devolve o que o cliente mandou (a parte dos cabeçalhos).
fn requisicao_capturada(pedir: impl FnOnce(&Config) -> Result<(), String>) -> String {
    let escuta = TcpListener::bind("127.0.0.1:0").unwrap();
    let porta = escuta.local_addr().unwrap().port();
    let servidor = std::thread::spawn(move || {
        let (mut conexao, _) = escuta.accept().unwrap();
        let mut lido = Vec::new();
        let mut buf = [0u8; 1024];
        while !lido.windows(4).any(|j| j == b"\r\n\r\n") {
            let n = conexao.read(&mut buf).unwrap();
            assert!(n > 0, "o cliente fechou antes de terminar os cabeçalhos");
            lido.extend_from_slice(&buf[..n]);
        }
        let corpo = r#"{"itens":[],"seq":0,"mais":false}"#;
        write!(
            conexao,
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{corpo}",
            corpo.len()
        )
        .unwrap();
        String::from_utf8_lossy(&lido).to_lowercase()
    });
    let config = Config {
        servidor: format!("http://127.0.0.1:{porta}"),
        token: "token-de-teste".into(),
        aparelho: "pc".into(),
    };
    pedir(&config).unwrap();
    servidor.join().unwrap()
}

#[test]
fn toda_requisicao_diz_a_versao_do_protocolo_e_do_cliente() {
    let pedido = requisicao_capturada(|config| {
        RemotoHttp::novo(config)?
            .mudancas(0)
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
    assert!(pedido.starts_with("get /v1/mudancas?desde=0 "), "{pedido}");
    assert!(
        pedido.contains(&format!("{CABECALHO_VERSAO}: {VERSAO_PROTOCOLO}\r\n")),
        "{pedido}"
    );
    assert!(pedido.contains("user-agent: nota-sync/"), "{pedido}");
    assert!(pedido.contains("authorization: bearer token-de-teste"));
    assert_eq!(VERSAO_PROTOCOLO, "1");
    assert_eq!(CABECALHO_VERSAO, "x-nota-versao");
}

#[test]
fn o_programa_entra_no_user_agent_sem_tirar_a_versao_do_cliente() {
    let pedido = requisicao_capturada(|config| {
        RemotoHttp::novo_com_programa(config, "rustidian/9.9.9")?
            .mudancas(0)
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
    let linha = pedido
        .lines()
        .find(|l| l.starts_with("user-agent:"))
        .expect("cabeçalho user-agent");
    assert!(linha.starts_with("user-agent: nota-sync/"), "{linha}");
    assert!(linha.ends_with(" rustidian/9.9.9"), "{linha}");
}
