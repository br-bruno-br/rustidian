//! Cenários do executor, um por vez e sem sorte. A propriedade aleatória está em
//! `propriedade.rs`.

mod comum;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use comum::{Mundo, clone_chave};
use nota_cripto::ChaveCofre;
use nota_sync::estado::Intencao;
use nota_sync::memoria::{Chamada, Falha, Quando};
use nota_sync::motor::EntradaBase;
use nota_sync::protocolo::{Conflito409, Mudancas};
use nota_sync::remoto::{EnvioChave, ErroRemoto};
use nota_sync::{ErroSync, Etapa, Opcoes, Progresso, Remoto, RemotoMemoria, Sincronizador, cofre};

fn estabilizar(aps: &mut [&mut comum::Aparelho]) {
    for _ in 0..20 {
        let mut quieto = true;
        for a in aps.iter_mut() {
            let r = a.ciclo().unwrap();
            quieto &= r.acoes == 0;
        }
        if quieto {
            return;
        }
    }
    panic!("não estabilizou em 20 rodadas");
}

#[test]
fn dois_aparelhos_convergem_e_o_servidor_nao_ve_o_texto() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("a.md", "texto secreto da nota A");
    a.escrever("pasta/b.md", "segunda nota");
    estabilizar(&mut [&mut a, &mut b]);
    assert_eq!(b.ler("a.md").as_deref(), Some("texto secreto da nota A"));
    assert_eq!(b.ler("pasta/b.md").as_deref(), Some("segunda nota"));

    b.escrever("a.md", "editada no celular");
    estabilizar(&mut [&mut b, &mut a]);
    assert_eq!(a.ler("a.md").as_deref(), Some("editada no celular"));
    assert_eq!(a.vivos(), b.vivos());
    assert!(a.conflitos().is_empty() && b.conflitos().is_empty());

    for blob in m.central.blobs() {
        let s = String::from_utf8_lossy(&blob);
        assert!(!s.contains("secreto") && !s.contains("a.md") && !s.contains("celular"));
    }
}

/// Todos os andamentos de um ciclo, na ordem.
fn andamentos(ap: &mut comum::Aparelho) -> Vec<Progresso> {
    let vistos = Arc::new(Mutex::new(Vec::new()));
    let anotar = Arc::clone(&vistos);
    ap.sinc
        .definir_ao_progredir(Some(Box::new(move |p: &Progresso| {
            anotar.lock().unwrap().push(p.clone());
        })));
    ap.ciclo().unwrap();
    ap.sinc.definir_ao_progredir(None);
    let vistos = vistos.lock().unwrap().clone();
    let mut ultimo = 0.0;
    for p in &vistos {
        if p.total == 0 {
            ultimo = 0.0; // entre a retomada e o trabalho novo
            continue;
        }
        assert!(p.feitos <= p.total, "{p:?}");
        let parte = p.feitos as f64 / p.total as f64;
        assert!(parte >= ultimo, "o andamento voltou: {p:?}");
        ultimo = parte;
    }
    vistos
}

#[test]
fn o_andamento_conta_cada_nota_enviada_e_recebida() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    for i in 0..5 {
        a.escrever(&format!("n{i}.md"), &format!("nota {i}"));
    }
    let ida = andamentos(&mut a);
    let fim = ida.last().unwrap();
    assert_eq!((fim.feitos, fim.total), (5, 5));
    assert_eq!((fim.enviados, fim.a_enviar, fim.no_cofre), (5, 5, 5));
    assert!(fim.bytes_enviados > 0 && fim.bytes_recebidos == 0);
    // Com três notas prontas, a quarta aparece pelo nome e o total já é o certo.
    let meio = ida
        .iter()
        .find(|p| p.etapa == Etapa::Enviando && p.feitos == 3)
        .unwrap();
    assert_eq!((meio.enviados, meio.total), (3, 5));
    assert!(meio.caminho.as_deref().unwrap().ends_with(".md"));

    let volta = andamentos(&mut b);
    let fim = volta.last().unwrap();
    // Cada nota recebida são dois passos: baixar e gravar.
    assert_eq!((fim.feitos, fim.total), (10, 10));
    assert_eq!((fim.recebidos, fim.a_receber), (5, 5));
    assert!(fim.bytes_recebidos > 0 && fim.bytes_enviados == 0);
    assert!(volta.iter().any(|p| p.etapa == Etapa::Gravando));

    // Nada mudou: nenhum passo, mas a contagem do cofre está lá.
    let parado = andamentos(&mut b);
    let fim = parado.last().unwrap();
    assert_eq!((fim.feitos, fim.total, fim.no_cofre), (0, 0, 5));
}

#[test]
fn o_andamento_nao_volta_com_exclusao_renomeacao_e_conflito() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    for i in 0..10 {
        a.escrever(&format!("velha/n{i}.md"), &format!("nota {i}"));
        a.escrever(&format!("some{i}.md"), "x");
        a.escrever(&format!("daqui{i}.md"), "y");
    }
    a.escrever("dois.md", "base");
    estabilizar(&mut [&mut a, &mut b]);
    // No celular: pasta renomeada, dez apagadas, uma editada. No PC: mais quatro apagadas e a
    // mesma nota editada (conflito).
    for i in 0..10 {
        b.apagar(&format!("velha/n{i}.md"));
        b.escrever(&format!("nova/n{i}.md"), &format!("nota {i}"));
        b.apagar(&format!("some{i}.md"));
    }
    b.escrever("dois.md", "do celular");
    b.sinc.permitir_exclusao_em_massa(true);
    andamentos(&mut b);
    for i in 0..4 {
        a.apagar(&format!("daqui{i}.md"));
    }
    a.escrever("dois.md", "do pc");
    let vistos = andamentos(&mut a);
    let fim = vistos.last().unwrap();
    assert_eq!(fim.feitos, fim.total);
    // 11 baixadas e gravadas, 20 levadas para a lixeira, 4 lápides e a cópia de conflito.
    assert_eq!(fim.total, 11 + 11 + 20 + 4 + 1);
    let primeiro = vistos.iter().find(|p| p.total > 0).unwrap();
    assert_eq!(primeiro.total, fim.total, "a estimativa já era o total");
}

#[test]
fn o_andamento_recomeca_depois_de_retomar_e_o_relatorio_parcial_fica() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    for i in 0..4 {
        a.escrever(&format!("a{i}.md"), "a");
    }
    // 0 = mudancas; cada nota são enviar_blob e publicar: a terceira não chega a subir.
    a.sinc.remoto().injetar(vec![Falha {
        n: 5,
        quando: Quando::Antes,
    }]);
    assert!(a.ciclo().is_err());
    assert_eq!(a.sinc.relatorio_parcial().enviados, 2);
    a.sinc.remoto().injetar(vec![]);
    for i in 0..5 {
        b.escrever(&format!("b{i}.md"), "b");
    }
    b.ciclo().unwrap();
    let vistos = andamentos(&mut a);
    assert_eq!((vistos[0].feitos, vistos[0].total), (0, 2));
    let fim = vistos.last().unwrap();
    assert_eq!((fim.feitos, fim.total, fim.recebidos), (10, 10, 5));
}

#[test]
fn ciclo_sem_mudanca_nao_faz_nada() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    a.escrever("a.md", "x");
    assert_eq!(a.ciclo().unwrap().enviados, 1);
    let r = a.ciclo().unwrap();
    assert_eq!(r.acoes, 0, "{r:?}");
    assert!(r.recusados.is_empty());
}

#[test]
fn mudou_nos_dois_lados_remoto_vira_principal_e_local_vira_conflito() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("n.md", "base");
    estabilizar(&mut [&mut a, &mut b]);
    a.escrever("n.md", "versao do pc");
    b.escrever("n.md", "versao do celular");
    a.ciclo().unwrap(); // o pc publica primeiro
    b.ciclo().unwrap();
    assert_eq!(b.ler("n.md").as_deref(), Some("versao do pc"));
    let conflitos = b.conflitos();
    assert_eq!(conflitos.len(), 1, "{conflitos:?}");
    assert!(conflitos[0].starts_with("n (conflito celular 2026-11-15 "));
    assert_eq!(b.ler(&conflitos[0]).as_deref(), Some("versao do celular"));
    estabilizar(&mut [&mut a, &mut b]);
    assert_eq!(a.vivos(), b.vivos());
    assert_eq!(a.conflitos().len(), 1);
}

#[test]
fn apagado_x_editado_a_edicao_vence() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("n.md", "base");
    estabilizar(&mut [&mut a, &mut b]);
    a.apagar("n.md");
    b.escrever("n.md", "editada");
    a.ciclo().unwrap(); // lápide no servidor
    b.ciclo().unwrap(); // a edição vence a lápide
    estabilizar(&mut [&mut a, &mut b]);
    assert_eq!(a.ler("n.md").as_deref(), Some("editada"));
    assert_eq!(b.ler("n.md").as_deref(), Some("editada"));
    assert!(a.conflitos().is_empty());
}

#[test]
fn editado_x_apagado_o_arquivo_volta() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("n.md", "base");
    estabilizar(&mut [&mut a, &mut b]);
    b.apagar("n.md");
    b.ciclo().unwrap(); // lápide publicada
    a.escrever("n.md", "editada no pc");
    estabilizar(&mut [&mut a, &mut b]);
    assert_eq!(b.ler("n.md").as_deref(), Some("editada no pc"));
    assert_eq!(a.vivos(), b.vivos());
}

#[test]
fn apagar_remoto_manda_para_a_lixeira_nunca_apaga() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("p/n.md", "conteudo precioso");
    estabilizar(&mut [&mut a, &mut b]);
    a.apagar("p/n.md");
    estabilizar(&mut [&mut a, &mut b]);
    assert!(b.ler("p/n.md").is_none());
    assert!(b.lixeira().contains(&"conteudo precioso".to_string()));
    assert!(a.vivos().is_empty() && b.vivos().is_empty());
}

#[test]
fn apagado_nos_dois_lados_nao_gera_erro_nem_conflito() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("n.md", "x");
    estabilizar(&mut [&mut a, &mut b]);
    a.apagar("n.md");
    b.apagar("n.md");
    estabilizar(&mut [&mut a, &mut b]);
    assert!(a.vivos().is_empty() && b.vivos().is_empty());
}

#[test]
fn criado_igual_nos_dois_lados_nao_e_conflito() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("n.md", "mesmo texto");
    b.escrever("n.md", "mesmo texto");
    estabilizar(&mut [&mut a, &mut b]);
    assert!(a.conflitos().is_empty() && b.conflitos().is_empty());
    assert_eq!(a.vivos(), b.vivos());
}

#[test]
fn arquivo_mudou_entre_a_varredura_e_a_escrita_vira_conflito() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("n.md", "v1");
    estabilizar(&mut [&mut a, &mut b]);
    a.escrever("n.md", "v2 do pc");
    a.ciclo().unwrap();
    // No ciclo do celular, o usuário edita DEPOIS da varredura (no primeiro download).
    let arq = b.caminho("n.md");
    let feito = Arc::new(Mutex::new(false));
    let f2 = feito.clone();
    b.sinc.remoto().definir_gancho(Some(Box::new(move |c| {
        if c == Chamada::BaixarBlob {
            let mut f = f2.lock().unwrap();
            if !*f {
                std::fs::write(&arq, "edicao no meio do ciclo").unwrap();
                *f = true;
            }
        }
    })));
    b.ciclo().unwrap();
    b.sinc.remoto().definir_gancho(None);
    assert!(*feito.lock().unwrap());
    assert_eq!(b.ler("n.md").as_deref(), Some("v2 do pc"));
    let conflitos = b.conflitos();
    assert_eq!(conflitos.len(), 1);
    assert_eq!(
        b.ler(&conflitos[0]).as_deref(),
        Some("edicao no meio do ciclo")
    );
}

#[test]
fn queda_depois_da_publicacao_nao_duplica_nem_perde() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("n.md", "texto");
    // chamadas do ciclo: 0 = mudancas, 1 = enviar_blob, 2 = publicar
    a.sinc.remoto().injetar(vec![Falha {
        n: 2,
        quando: Quando::Depois,
    }]);
    assert!(matches!(a.ciclo(), Err(ErroSync::Remoto(_))));
    a.sinc.remoto().injetar(vec![]);
    estabilizar(&mut [&mut a, &mut b]);
    assert_eq!(b.ler("n.md").as_deref(), Some("texto"));
    assert!(a.conflitos().is_empty() && b.conflitos().is_empty());
    let id = m.chave.id_de("n.md").unwrap().0;
    assert_eq!(
        m.central.item(&id).unwrap().versao,
        1,
        "publicou duas vezes"
    );
}

#[test]
fn queda_antes_de_publicar_retoma_do_diario() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    a.escrever("n.md", "texto");
    a.sinc.remoto().injetar(vec![Falha {
        n: 2,
        quando: Quando::Antes,
    }]);
    assert!(a.ciclo().is_err());
    assert!(!a.sinc.estado().diario_vazio().unwrap());
    a.sinc.remoto().injetar(vec![]);
    a.ciclo().unwrap();
    assert!(a.sinc.estado().diario_vazio().unwrap());
    let id = m.chave.id_de("n.md").unwrap().0;
    assert_eq!(m.central.item(&id).unwrap().versao, 1);
}

#[test]
fn queda_de_processo_em_cada_ponto_retoma_sem_perder_nem_duplicar() {
    for n in 0..4 {
        for depois in [false, true] {
            let m = Mundo::novo();
            let mut a = m.aparelho("pc");
            let mut b = m.aparelho("celular");
            a.escrever("a.md", "A1");
            a.escrever("b.md", "B1");
            estabilizar(&mut [&mut a, &mut b]);
            // edições dos dois lados e uma apagada
            a.escrever("a.md", "A2");
            b.escrever("a.md", "A2 do celular");
            a.apagar("b.md");
            a.escrever("c.md", "C1");
            a.ciclo().unwrap();
            b.sinc.injetar_queda(n, depois);
            let r = b.ciclo();
            // o plano tem 4 intenções (conflito, baixar a.md, apagar b.md, baixar c.md)
            assert_eq!(
                r.unwrap_err(),
                ErroSync::Interrompido,
                "n={n} depois={depois}"
            );
            b.sinc.limpar_queda();
            b.reiniciar();
            estabilizar(&mut [&mut b, &mut a]);
            assert_eq!(a.vivos(), b.vivos(), "n={n} depois={depois}");
            assert_eq!(
                b.ler("a.md").as_deref(),
                Some("A2"),
                "n={n} depois={depois}"
            );
            assert_eq!(b.ler("c.md").as_deref(), Some("C1"));
            assert!(b.ler("b.md").is_none());
            let conflitos = b.conflitos();
            assert_eq!(conflitos.len(), 1, "{conflitos:?} n={n} depois={depois}");
            assert_eq!(b.ler(&conflitos[0]).as_deref(), Some("A2 do celular"));
            assert!(b.lixeira().contains(&"B1".to_string()));
        }
    }
}

#[test]
fn blob_de_outro_id_e_recusado_e_nada_e_escrito() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    a.escrever("n.md", "texto");
    a.ciclo().unwrap();
    // O servidor (ou um invasor) aponta o item de "x.md" para o blob de "n.md".
    let id_n = m.chave.id_de("n.md").unwrap().0;
    let id_x = m.chave.id_de("x.md").unwrap().0;
    let blob = m.central.item(&id_n).unwrap().hash_blob.unwrap();
    let mut srv = m.central.outro_aparelho();
    srv.publicar(&id_x, 0, &blob, false).unwrap().unwrap();
    let mut b = m.aparelho("celular");
    let r = b.ciclo().unwrap();
    assert!(!r.recusados.is_empty(), "{r:?}");
    assert!(b.ler("x.md").is_none());
    assert_eq!(b.ler("n.md").as_deref(), Some("texto"));
}

#[test]
fn chave_errada_nao_escreve_nem_apaga_nada() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    a.escrever("n.md", "texto");
    a.ciclo().unwrap();
    let outra = ChaveCofre::nova();
    let mut b = comum::Aparelho::novo("intruso", &m.central, &outra, m.tempo.clone());
    b.escrever("meu.md", "meu");
    let r = b.ciclo().unwrap();
    assert!(!r.recusados.is_empty());
    assert_eq!(b.vivos().len(), 1);
    assert_eq!(b.ler("meu.md").as_deref(), Some("meu"));
}

#[test]
fn guarda_contra_exclusao_em_massa() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    for n in 0..30 {
        a.escrever(&format!("n{n}.md"), &format!("nota {n}"));
    }
    a.ciclo().unwrap();
    // cofre "desmontado": a pasta existe mas está vazia
    for n in 0..30 {
        std::fs::remove_file(a.caminho(&format!("n{n}.md"))).unwrap();
    }
    let r = a.ciclo();
    assert!(matches!(r, Err(ErroSync::ExclusaoEmMassa { .. })), "{r:?}");
    let id = m.chave.id_de("n0.md").unwrap().0;
    assert!(!m.central.item(&id).unwrap().apagado);
    a.sinc.permitir_exclusao_em_massa(true);
    a.ciclo().unwrap();
    assert!(m.central.item(&id).unwrap().apagado);
}

#[test]
fn cofre_que_nao_existe_e_erro() {
    let m = Mundo::novo();
    let d = tempfile::tempdir().unwrap();
    let r = nota_sync::Sincronizador::novo(
        nota_sync::Opcoes {
            cofre: d.path().join("nao-existe"),
            estado: d.path().join("s.redb"),
            aparelho: "pc".into(),
        },
        clone_chave(&m.chave),
        m.central.outro_aparelho(),
    );
    assert!(r.is_err());
}

#[test]
fn maiusculas_e_minusculas_nao_perdem_nada() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("nota.md", "do pc");
    b.escrever("Nota.md", "do celular");
    estabilizar(&mut [&mut a, &mut b]);
    // Os dois textos continuam vivos em cada aparelho e ninguém fica com dois caminhos que
    // só diferem na caixa.
    for ap in [&a, &b] {
        let v = ap.vivos();
        let mut dobrados: Vec<String> = v.keys().map(|k| k.to_lowercase()).collect();
        dobrados.sort();
        dobrados.dedup();
        assert_eq!(dobrados.len(), v.len(), "{:?}", v.keys());
    }
    let tudo: Vec<String> = a
        .vivos()
        .into_values()
        .chain(b.vivos().into_values())
        .collect();
    assert!(tudo.contains(&"do pc".to_string()));
    assert!(tudo.contains(&"do celular".to_string()));
}

#[cfg(unix)]
#[test]
fn symlink_no_cofre_nao_e_seguido_nem_escrito() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    let fora = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(fora.path(), b.caminho("pasta")).unwrap();
    a.escrever("pasta/n.md", "texto");
    a.ciclo().unwrap();
    let r = b.ciclo().unwrap();
    assert!(
        std::fs::read_dir(fora.path()).unwrap().next().is_none(),
        "{r:?}"
    );
}

#[test]
fn apagar_nao_leva_para_a_lixeira_o_arquivo_editado_depois_da_varredura() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("n.md", "base");
    estabilizar(&mut [&mut a, &mut b]);
    a.apagar("n.md");
    a.ciclo().unwrap(); // lápide no servidor
    let arq = b.caminho("n.md");
    let editou = Arc::new(Mutex::new(false));
    let e2 = editou.clone();
    b.sinc.definir_gancho_efeito(Some(Box::new(move |_, i| {
        if matches!(i, Intencao::ApagarLocal { .. }) {
            std::fs::write(&arq, "editada entre a varredura e a lixeira").unwrap();
            *e2.lock().unwrap() = true;
        }
    })));
    b.ciclo().unwrap();
    b.sinc.definir_gancho_efeito(None);
    assert!(*editou.lock().unwrap());
    assert_eq!(
        b.ler("n.md").as_deref(),
        Some("editada entre a varredura e a lixeira")
    );
    assert!(b.lixeira().is_empty());
    estabilizar(&mut [&mut a, &mut b]);
    assert_eq!(
        a.ler("n.md").as_deref(),
        Some("editada entre a varredura e a lixeira")
    );
}

#[test]
fn enviar_manda_o_que_esta_no_disco_na_hora_do_envio() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("n.md", "primeira");
    let arq = a.caminho("n.md");
    a.sinc.definir_gancho_efeito(Some(Box::new(move |_, i| {
        if matches!(i, Intencao::Enviar { .. }) {
            std::fs::write(&arq, "segunda, escrita depois da varredura").unwrap();
        }
    })));
    a.ciclo().unwrap();
    a.sinc.definir_gancho_efeito(None);
    estabilizar(&mut [&mut a, &mut b]);
    assert_eq!(
        b.ler("n.md").as_deref(),
        Some("segunda, escrita depois da varredura")
    );
    assert!(a.conflitos().is_empty() && b.conflitos().is_empty());
}

/// Cria, na hora de gravar a cópia de conflito, uma pasta com o nome dela: a gravação falha.
fn ocupar_o_nome_do_conflito(ap: &mut comum::Aparelho) {
    let raiz = ap.cofre.path().to_path_buf();
    ap.sinc.definir_gancho_efeito(Some(Box::new(move |_, i| {
        if let Intencao::GravarConflito { nome, .. } = i {
            std::fs::create_dir(raiz.join(nome)).unwrap();
        }
    })));
}

#[test]
fn sem_a_copia_de_conflito_o_texto_local_nao_e_sobrescrito() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("n.md", "base");
    estabilizar(&mut [&mut a, &mut b]);
    a.escrever("n.md", "versao do pc");
    b.escrever("n.md", "versao do celular");
    a.ciclo().unwrap();
    ocupar_o_nome_do_conflito(&mut b);
    let r = b.ciclo().unwrap();
    assert_eq!(b.ler("n.md").as_deref(), Some("versao do celular"), "{r:?}");
    assert_eq!(r.baixados, 0);
    assert!(!r.recusados.is_empty());
    // Com o nome livre (a hora é outra) o ciclo seguinte resolve, sem perder nada.
    b.sinc.definir_gancho_efeito(None);
    estabilizar(&mut [&mut b, &mut a]);
    assert_eq!(b.ler("n.md").as_deref(), Some("versao do pc"));
    let conflitos = b.conflitos();
    assert_eq!(conflitos.len(), 1, "{conflitos:?}");
    assert_eq!(b.ler(&conflitos[0]).as_deref(), Some("versao do celular"));
}

#[cfg(unix)]
#[test]
fn sem_a_copia_de_conflito_a_outra_caixa_nao_vai_para_a_lixeira() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    a.escrever("X.md", "um");
    a.escrever("x.md", "dois");
    ocupar_o_nome_do_conflito(&mut a);
    a.ciclo().unwrap();
    assert_eq!(a.ler("x.md").as_deref(), Some("dois"));
    assert!(a.lixeira().is_empty());
}

#[test]
fn renomear_so_a_caixa_nao_vira_conflito() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("nota.md", "texto");
    estabilizar(&mut [&mut a, &mut b]);
    std::fs::rename(b.caminho("nota.md"), b.caminho("Nota.md")).unwrap();
    estabilizar(&mut [&mut b, &mut a]);
    for ap in [&a, &b] {
        let nomes: Vec<String> = ap.vivos().into_keys().collect();
        assert_eq!(nomes, ["Nota.md"], "{}", ap.nome);
    }
}

/// O servidor ainda tem a nota, e o outro aparelho continua com ela.
fn segue_viva(m: &Mundo, outro: &mut comum::Aparelho, rel: &str, texto: &str) {
    let id = m.chave.id_de(rel).unwrap().0;
    assert!(!m.central.item(&id).unwrap().apagado, "{rel} virou lápide");
    outro.ciclo().unwrap();
    assert_eq!(outro.ler(rel).as_deref(), Some(texto));
}

#[test]
fn arquivo_que_passou_de_50_mib_nao_vira_exclusao() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("n.md", "base");
    estabilizar(&mut [&mut a, &mut b]);
    let tamanho = nota_cripto::TAMANHO_MAXIMO as u64 + 1;
    std::fs::File::create(a.caminho("n.md"))
        .unwrap()
        .set_len(tamanho)
        .unwrap();
    let r = a.ciclo().unwrap();
    assert_eq!(r.lapides, 0, "{r:?}");
    assert!(r.recusados.iter().any(|x| x.contains("50 MiB")), "{r:?}");
    segue_viva(&m, &mut b, "n.md", "base");
    // Uma edição de fora não passa por cima do arquivo grande enquanto ele não é lido.
    b.escrever("n.md", "editada no celular");
    b.ciclo().unwrap();
    a.ciclo().unwrap();
    assert_eq!(std::fs::metadata(a.caminho("n.md")).unwrap().len(), tamanho);
}

#[cfg(unix)]
#[test]
fn arquivo_ou_pasta_que_viraram_atalho_nao_viram_exclusao() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("n.md", "um");
    a.escrever("pasta/sub/p.md", "dois");
    estabilizar(&mut [&mut a, &mut b]);
    let fora = tempfile::tempdir().unwrap();
    std::fs::rename(a.caminho("n.md"), fora.path().join("n.md")).unwrap();
    std::os::unix::fs::symlink(fora.path().join("n.md"), a.caminho("n.md")).unwrap();
    std::fs::rename(a.caminho("pasta"), fora.path().join("pasta")).unwrap();
    std::os::unix::fs::symlink(fora.path().join("pasta"), a.caminho("pasta")).unwrap();
    let r = a.ciclo().unwrap();
    assert_eq!(r.lapides, 0, "{r:?}");
    segue_viva(&m, &mut b, "n.md", "um");
    segue_viva(&m, &mut b, "pasta/sub/p.md", "dois");
}

#[cfg(unix)]
#[test]
fn arquivo_ilegivel_nao_vira_exclusao() {
    use std::os::unix::fs::PermissionsExt;
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("n.md", "um");
    estabilizar(&mut [&mut a, &mut b]);
    let alvo = a.caminho("n.md");
    let modo = |m| std::fs::set_permissions(&alvo, std::fs::Permissions::from_mode(m));
    modo(0o000).unwrap();
    // Como root a permissão não vale nada: aí não há o que testar.
    let vale = std::fs::read(&alvo).is_err();
    let r = a.ciclo();
    modo(0o644).unwrap();
    if !vale {
        return;
    }
    assert_eq!(r.unwrap().lapides, 0);
    segue_viva(&m, &mut b, "n.md", "um");
}

/// Um servidor de uma versão futura: o item `id` vem com um hash de formato desconhecido.
struct Futuro {
    dentro: RemotoMemoria,
    id: String,
    ligado: Arc<AtomicBool>,
}

impl Remoto for Futuro {
    fn baixar_chave(&mut self) -> Result<Option<Vec<u8>>, ErroRemoto> {
        self.dentro.baixar_chave()
    }
    fn enviar_chave(&mut self, bytes: &[u8]) -> Result<EnvioChave, ErroRemoto> {
        self.dentro.enviar_chave(bytes)
    }
    fn mudancas(&mut self, desde: u64) -> Result<Mudancas, ErroRemoto> {
        let mut m = self.dentro.mudancas(desde)?;
        if self.ligado.load(Ordering::SeqCst) {
            for item in m.itens.iter_mut().filter(|i| i.id == self.id) {
                item.hash_blob = Some("formato-novo:abc".into());
            }
        }
        Ok(m)
    }
    fn baixar_blob(&mut self, hash: &str) -> Result<Vec<u8>, ErroRemoto> {
        self.dentro.baixar_blob(hash)
    }
    fn enviar_blob(&mut self, bytes: &[u8]) -> Result<String, ErroRemoto> {
        self.dentro.enviar_blob(bytes)
    }
    fn publicar(
        &mut self,
        id: &str,
        versao_base: u64,
        hash: &str,
        apagado: bool,
    ) -> Result<Result<u64, Conflito409>, ErroRemoto> {
        self.dentro.publicar(id, versao_base, hash, apagado)
    }
}

#[test]
fn item_que_o_programa_nao_entende_nao_e_esquecido() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    a.escrever("n.md", "do futuro");
    a.ciclo().unwrap();
    a.escrever("m.md", "comum");
    a.ciclo().unwrap();

    let pasta = tempfile::tempdir().unwrap();
    let estado = tempfile::tempdir().unwrap();
    let ligado = Arc::new(AtomicBool::new(true));
    let mut b = Sincronizador::novo(
        Opcoes {
            cofre: pasta.path().to_path_buf(),
            estado: estado.path().join("sync.redb"),
            aparelho: "celular".into(),
        },
        clone_chave(&m.chave),
        Futuro {
            dentro: m.central.outro_aparelho().com_pagina(1),
            id: m.chave.id_de("n.md").unwrap().0,
            ligado: ligado.clone(),
        },
    )
    .unwrap();
    let ler = |rel: &str| std::fs::read_to_string(pasta.path().join(rel)).ok();
    let r = b.ciclo().unwrap();
    assert!(!r.recusados.is_empty(), "{r:?}");
    assert_eq!(ler("m.md").as_deref(), Some("comum"), "o resto continua");
    assert!(ler("n.md").is_none());
    // O aviso fica no relatório enquanto o item estiver pendente, e no log uma vez só.
    for _ in 0..3 {
        assert_eq!(b.ciclo().unwrap().recusados, r.recusados);
    }
    assert_eq!(b.estado().log().unwrap(), r.recusados);
    assert_eq!(b.estado().commits_de_log(), 1);
    // Atualizado o programa, o item é pedido de novo.
    ligado.store(false, Ordering::SeqCst);
    b.ciclo().unwrap();
    assert_eq!(ler("n.md").as_deref(), Some("do futuro"));
}

/// Publica `rel` direto no servidor, como uma versão antiga faria com um temporário.
fn publicar_como_antes(m: &Mundo, rel: &str, texto: &[u8]) -> String {
    let id = m.chave.id_de(rel).unwrap().0;
    let mut srv = m.central.outro_aparelho();
    let blob = srv
        .enviar_blob(&m.chave.cifrar(rel, texto).unwrap())
        .unwrap();
    srv.publicar(&id, 0, &blob, false).unwrap().unwrap();
    id
}

#[test]
fn temporarios_do_app_nao_sobem_nem_descem() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    a.escrever(".tmpAb12Cd", "meio salvo");
    a.escrever("p/.rustidian-copy-Ab12Cd/nota.md", "copiando");
    assert_eq!(a.ciclo().unwrap().enviados, 0);

    // Um temporário que uma versão antiga publicou como nota não chega aqui, nem avisa.
    publicar_como_antes(&m, ".tmpZz99Yy", b"resto");
    let mut b = m.aparelho("celular");
    for _ in 0..2 {
        let r = b.ciclo().unwrap();
        assert_eq!((r.acoes, r.recusados.len()), (0, 0), "{r:?}");
        assert!(b.ler(".tmpZz99Yy").is_none());
    }
}

#[test]
fn temporario_que_ja_esta_na_base_e_no_disco_nao_vira_exclusao() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    a.escrever(".tmpAb12Cd", "resto de uma queda");
    let id = publicar_como_antes(&m, ".tmpAb12Cd", b"resto de uma queda");
    // A base como a versão antiga a deixou.
    let entrada = EntradaBase {
        id: id.clone(),
        caminho: Some(".tmpAb12Cd".into()),
        versao: 1,
        hash: Some(cofre::hash_de(b"resto de uma queda")),
    };
    a.sinc.estado().gravar_base(&entrada, None).unwrap();
    assert_eq!(a.ciclo().unwrap().lapides, 0);
    assert!(!m.central.item(&id).unwrap().apagado);
    assert_eq!(a.ler(".tmpAb12Cd").as_deref(), Some("resto de uma queda"));
}

/// O arquivo trocado também pode ser uma cópia de conflito: ele mesmo não vale como "cópia já
/// guardada" (achado pelo teste de propriedade).
#[test]
fn baixar_sobre_uma_copia_de_conflito_editada_no_meio_guarda_a_edicao() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    let nome = "n (conflito pc 2026-11-15 0800).md";
    a.escrever(nome, "do pc");
    a.ciclo().unwrap();
    let alvo = b.caminho(nome);
    b.sinc.definir_gancho_efeito(Some(Box::new(move |_, i| {
        if matches!(i, Intencao::Baixar { .. }) {
            std::fs::write(&alvo, "do celular, no meio do ciclo").unwrap();
        }
    })));
    b.ciclo().unwrap();
    b.sinc.definir_gancho_efeito(None);
    assert_eq!(b.ler(nome).as_deref(), Some("do pc"));
    assert!(
        b.vivos()
            .into_values()
            .any(|t| t == "do celular, no meio do ciclo"),
        "{:?}",
        b.vivos()
    );
}

/// Põe a data do arquivo uma hora atrás (fora do tique do relógio: o hash dele é lembrado).
fn datar(a: &comum::Aparelho, rel: &str, quando: std::time::SystemTime) {
    std::fs::File::options()
        .write(true)
        .open(a.caminho(rel))
        .unwrap()
        .set_modified(quando)
        .unwrap();
}

fn uma_hora_atras() -> std::time::SystemTime {
    std::time::SystemTime::now() - std::time::Duration::from_secs(3600)
}

/// A10: o ciclo sem mudança não relê o cofre; o editado é relido e enviado.
#[test]
fn ciclo_sem_mudanca_nao_rele_o_cofre() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    for p in ["a.md", "p/b.md"] {
        a.escrever(p, p);
        datar(&a, p, uma_hora_atras());
    }
    assert_eq!(a.ciclo().unwrap().enviados, 2);
    assert_eq!(a.sinc.arquivos_lidos(), 2);
    assert_eq!(a.ciclo().unwrap(), Default::default());
    assert_eq!(a.sinc.arquivos_lidos(), 0);
    a.escrever("a.md", "editada");
    assert_eq!(a.ciclo().unwrap().enviados, 1);
    assert_eq!(a.sinc.arquivos_lidos(), 1);
    a.sinc.conferir_tudo();
    a.ciclo().unwrap();
    assert_eq!(a.sinc.arquivos_lidos(), 2);
}

/// A10: mesmo que a memória não veja uma edição (mesmo tamanho e data), o que vem do servidor
/// não passa por cima dela sem cópia de conflito.
#[test]
fn edicao_que_a_memoria_nao_viu_vira_conflito_quando_o_servidor_manda_outra() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("n.md", "base");
    estabilizar(&mut [&mut a, &mut b]);
    let antes = uma_hora_atras();
    datar(&b, "n.md", antes);
    b.ciclo().unwrap(); // lembra o hash
    b.escrever("n.md", "daqu");
    datar(&b, "n.md", antes);
    a.escrever("n.md", "do pc");
    a.ciclo().unwrap();
    b.ciclo().unwrap();
    assert_eq!(b.ler("n.md").as_deref(), Some("do pc"));
    assert!(
        b.vivos().into_values().any(|t| t == "daqu"),
        "{:?}",
        b.vivos()
    );
}

/// A12: o relatório lista o que o ciclo gravou, copiou ou tirou do lugar, e só isso.
#[test]
fn relatorio_lista_os_caminhos_que_o_ciclo_mexeu() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    let mut b = m.aparelho("celular");
    a.escrever("p/fica.md", "fica");
    a.escrever("p/muda.md", "um");
    a.escrever("sai.md", "sai");
    estabilizar(&mut [&mut a, &mut b]);
    a.escrever("p/muda.md", "dois");
    a.escrever("novo.md", "novo");
    a.apagar("sai.md");
    // Quem envia não mexe no próprio disco.
    assert!(a.ciclo().unwrap().alterados.is_empty());
    b.escrever("p/muda.md", "do celular");
    let mut alterados = b.ciclo().unwrap().alterados;
    alterados.sort();
    let copia = b.conflitos().remove(0);
    let mut esperado = vec![
        "novo.md".to_owned(),
        copia,
        "p/muda.md".to_owned(),
        "sai.md".to_owned(),
    ];
    esperado.sort();
    assert_eq!(alterados, esperado);
}

/// A13: as recusas do ciclo vão numa transação só, e a mesma recusa do ciclo anterior não é
/// gravada de novo; o relatório continua a trazê-las em todo ciclo.
#[cfg(unix)]
#[test]
fn recusas_vao_numa_transacao_e_nao_se_repetem_no_log() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    // Nomes que não cabem no Windows.
    a.escrever("x:y.md", "x");
    a.escrever("CON.md", "x");
    a.escrever("boa.md", "x");
    let primeiro = a.ciclo().unwrap().recusados;
    assert_eq!(primeiro.len(), 2, "{primeiro:?}");
    assert_eq!(a.sinc.estado().commits_de_log(), 1);
    assert_eq!(a.sinc.estado().log().unwrap(), primeiro);
    for _ in 0..3 {
        assert_eq!(a.ciclo().unwrap().recusados, primeiro);
    }
    assert_eq!(a.sinc.estado().commits_de_log(), 1);
    assert_eq!(a.sinc.estado().log().unwrap(), primeiro);
    // Uma recusa nova entra; as antigas não se repetem.
    a.escrever("outra|.md", "x");
    assert_eq!(a.ciclo().unwrap().recusados.len(), 3);
    assert_eq!(a.sinc.estado().commits_de_log(), 2);
    assert_eq!(a.sinc.estado().log().unwrap().len(), 3);
}

/// A16: um blob recusado de vez não é baixado de novo a cada ciclo; o aviso continua, e um
/// blob novo no mesmo item é baixado.
#[test]
fn blob_recusado_de_vez_nao_e_baixado_de_novo() {
    let m = Mundo::novo();
    let mut a = m.aparelho("pc");
    a.escrever("n.md", "texto");
    a.ciclo().unwrap();
    let id_n = m.chave.id_de("n.md").unwrap().0;
    let id_x = m.chave.id_de("x.md").unwrap().0;
    let blob = m.central.item(&id_n).unwrap().hash_blob.unwrap();
    let mut srv = m.central.outro_aparelho();
    srv.publicar(&id_x, 0, &blob, false).unwrap().unwrap();
    let mut b = m.aparelho("celular");
    let baixados = Arc::new(Mutex::new(0));
    let conta = baixados.clone();
    b.sinc
        .remoto()
        .definir_gancho(Some(Box::new(move |chamada| {
            if chamada == Chamada::BaixarBlob {
                *conta.lock().unwrap() += 1;
            }
        })));
    let primeiro = b.ciclo().unwrap();
    assert!(!primeiro.recusados.is_empty(), "{primeiro:?}");
    assert_eq!(*baixados.lock().unwrap(), 2);
    for _ in 0..3 {
        assert_eq!(b.ciclo().unwrap().recusados, primeiro.recusados);
    }
    assert_eq!(*baixados.lock().unwrap(), 2);
    assert!(b.ler("x.md").is_none());
    // O item passa a apontar para um blob bom.
    let bom = srv
        .enviar_blob(&m.chave.cifrar("x.md", b"agora sim").unwrap())
        .unwrap();
    srv.publicar(&id_x, 1, &bom, false).unwrap().unwrap();
    b.ciclo().unwrap();
    assert_eq!(*baixados.lock().unwrap(), 3);
    assert_eq!(b.ler("x.md").as_deref(), Some("agora sim"));
}

/// A1: a cópia de conflito falha e o processo cai antes de recusar a ida para a lixeira: ao
/// voltar, o arquivo continua no lugar (o diário lembra que não há cópia).
#[test]
fn queda_depois_da_copia_que_falhou_nao_leva_o_arquivo_para_a_lixeira() {
    let m = Mundo::novo();
    let cofre_b = tempfile::tempdir().unwrap();
    let estado = tempfile::tempdir().unwrap();
    std::fs::write(cofre_b.path().join("a.md"), "unico").unwrap();
    // Um arquivo no lugar da pasta da cópia: gravá-la falha.
    std::fs::write(cofre_b.path().join("b.md"), "outro").unwrap();
    let banco = estado.path().join("sync.redb");
    nota_sync::estado::Estado::abrir(&banco)
        .unwrap()
        .gravar_plano(&[
            Intencao::GravarConflito {
                caminho: "a.md".into(),
                nome: "b.md/a (conflito pc 2026-11-15 0800).md".into(),
                esperado: cofre::hash_de(b"unico"),
            },
            Intencao::ApagarLocal {
                id: m.chave.id_de("a.md").unwrap().0,
                caminho: "a.md".into(),
                rv: None,
                esperado: cofre::hash_de(b"unico"),
                sem_copia: false,
            },
        ])
        .unwrap();
    let abrir = || {
        Sincronizador::novo(
            Opcoes {
                cofre: cofre_b.path().to_path_buf(),
                estado: banco.clone(),
                aparelho: "celular".into(),
            },
            clone_chave(&m.chave),
            m.central.outro_aparelho(),
        )
        .unwrap()
    };
    let mut sinc = abrir();
    sinc.injetar_queda(0, true);
    assert!(matches!(sinc.ciclo(), Err(ErroSync::Interrompido)));
    drop(sinc);
    let r = abrir().ciclo().unwrap();
    assert!(
        r.recusados.iter().any(|x| x.contains("sem a cópia")),
        "{r:?}"
    );
    assert_eq!(r.apagados_local, 0);
    assert_eq!(
        std::fs::read_to_string(cofre_b.path().join("a.md")).unwrap(),
        "unico"
    );
}
