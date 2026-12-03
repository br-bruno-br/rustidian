# Instalar o `nota` no re-servidor (HP, Ubuntu 24.04)

Passo a passo para pôr o `nota` (o Rustidian sem tela) no notebook HP "re-servidor", atualizado
sozinho a cada push verde na `main` do GitHub, destravado sozinho depois de cada reinício e com
as notas copiadas para o Google Drive. Nada aqui grava segredo em arquivo do repositório.

Quem faz cada passo está marcado: **[orquestrador]** (acesso ao HP) ou **[dono]** (digita a
frase-senha do cofre no terminal dele).

## O que fica onde

| O quê | Onde |
| --- | --- |
| Binário, uma pasta por commit | `/opt/rustidian/versoes/<sha>/nota` |
| Versão em uso | `/opt/rustidian/atual` (symlink para `versoes/<sha>`) |
| O que o systemd executa | `/usr/local/bin/nota` (symlink para `/opt/rustidian/atual/nota`) |
| Versões que não subiram (não se tenta de novo) | `/opt/rustidian/ruins` (um sha por linha) |
| Atualizador | `/usr/local/sbin/nota-atualizar` + `nota-atualizar.service` e `.timer` |
| Cópia para o Drive | `/usr/local/bin/nota-drive` + `nota-drive.service` e `.timer` |
| Serviço do nota | `/etc/systemd/system/nota.service` (usuário `replay`) |
| Cofre (as notas) | `/home/replay/cofre` |
| Estado da sync (sem segredo) | `/var/lib/nota` (dono `replay`, modo 0700) |
| Token do aparelho, cifrado | `/etc/credstore.encrypted/nota-token` |
| Frase-senha do cofre, cifrada | `/etc/credstore.encrypted/nota-frase` |
| Servidor de sync (já roda no mesmo HP) | `http://100.122.119.49:8765` |
| HTTP/MCP somente leitura do `nota` | `100.122.119.49:8081` (só pela Tailscale) |

Os comandos abaixo são para rodar **no HP** (por `ssh re-servidor`), a partir de uma cópia desta
pasta (`packaging/headless/`). Os arquivos têm de estar com fim de linha LF (`file nota-atualizar`
não pode dizer "CRLF").

## 0. Antes de começar

1. A release `continuo` precisa existir: faça o push desta mudança na `main`, espere o "Rust checks"
   ficar verde e o workflow "Release continua do nota" terminar. Confira (de qualquer lugar):
   `curl -fsSL https://github.com/br-bruno-br/rustidian/releases/download/continuo/BUILD` deve
   imprimir um SHA de 40 caracteres.
2. No HP:
   ```sh
   systemctl --version | head -1          # 250 ou mais novo (o 24.04 traz o 255)
   id replay                              # o usuário existe
   which curl flock runuser sha256sum rclone rustic
   sudo -u replay rclone lsd gdrive:      # o remoto gdrive responde (escopo drive.file: só enxerga o que o rclone criou)
   systemctl is-active nota-servidor      # active (o servidor de sync, 100.122.119.49:8765)
   ss -ltn | grep ':8081 ' || echo "8081 livre"
   ```

## 1. Instalar os scripts e as unidades

**[orquestrador]** A partir da pasta `packaging/headless/` (copie para o HP com `scp` ou baixe da
`main`; o repositório é público):

```sh
sudo install -m 0755 nota-atualizar /usr/local/sbin/nota-atualizar
sudo install -m 0755 nota-drive /usr/local/bin/nota-drive
sudo install -m 0644 nota-atualizar.service nota-atualizar.timer nota-drive.service nota-drive.timer /etc/systemd/system/

# O modelo traz USUARIO e 100.x.y.z: troque pelos do HP.
sed -e 's/USUARIO/replay/g' -e 's/100\.x\.y\.z/100.122.119.49/g' nota.service | sudo tee /etc/systemd/system/nota.service >/dev/null
grep -nE 'User=|ExecStart=|ReadWritePaths=|LoadCredentialEncrypted=' /etc/systemd/system/nota.service
sudo systemctl daemon-reload
```

O `nota.service` fica com `LoadCredentialEncrypted=nota-token:...` **e** `nota-frase:...`.
**Os dois arquivos cifrados são obrigatórios**: a documentação do systemd 255 não promete ignorar
uma credencial ausente (só o `SetCredential=` com o mesmo ID serve de reserva), então sem os
arquivos o serviço não sobe. Por isso os passos 4 e 5 vêm **antes** do `enable --now`. Quem não
quiser destravar sozinho apaga a linha `nota-frase` e destrava à mão (`nota destravar`).

## 2. Instalar o `nota` (primeira execução do atualizador)

**[orquestrador]** O `nota.service` ainda não existe de verdade, então a primeira rodada só baixa,
confere (SHA-256 e `nota --version`) e põe os links no lugar, sem reiniciar nada:

```sh
sudo ATUALIZAR_REINICIAR=true ATUALIZAR_SAUDE=true /usr/local/sbin/nota-atualizar
ls -l /opt/rustidian/atual /usr/local/bin/nota
nota --ajuda | head -3
```

Esperado: `nota-atualizar: atualizado: <sha12> no ar e destravado.` (a frase é da saúde de
mentira desta rodada), `atual -> versoes/<sha>` e `nota -> /opt/rustidian/atual/nota`.

## 3. Estado, cofre e token do aparelho

**[orquestrador]**

```sh
sudo install -d -o replay -m 0700 /var/lib/nota
sudo -u replay mkdir -p /home/replay/cofre /home/replay/.cache/rclone
# O servidor emite o token UMA vez; vai direto para um arquivo 0600 do replay (apagado no passo 4).
# A saída tem uma linha de aviso antes do token: o grep guarda só a linha do token (nst_...),
# senão o `nota conectar` recusa com "token vazio ou com espaço".
sudo -u replay sh -c 'umask 077; nota-servidor token novo re-servidor --dados /home/replay/nota-servidor/dados | grep -m1 "^nst_" > /tmp/nota-token.txt'
sudo -u replay awk '{print "linhas:", NR, "caracteres:", length($0)}' /tmp/nota-token.txt   # 1 linha, sem mostrar o token
```

## 4. Parear o aparelho e cifrar o token

**[dono]** Pareia com a frase-senha do cofre (a que abre a chave; digitada sem eco, fica só na
memória do comando). Rode no terminal do seu computador:

```sh
ssh -t re-servidor 'sudo -u replay nota conectar --cofre /home/replay/cofre --estado /var/lib/nota --servidor http://100.122.119.49:8765 --token-arquivo /tmp/nota-token.txt --aparelho re-servidor'
```

Termina com "Conectado a ... como o aparelho "re-servidor"". Frase errada não grava nada: repita.

No `cmd` do Windows as aspas simples não funcionam (o HP recebe a linha inteira como nome de
programa: "No such file or directory"). Ali, entre primeiro com `ssh re-servidor` e cole os
comandos dos passos 4 e 5 já dentro do HP, sem o `ssh -t re-servidor '...'` em volta. A frase
não aparece na tela ao colar (nem asteriscos); no `cmd`, cole com o botão direito e aperte Enter.

**[orquestrador]** Cifra o token para este computador e apaga o arquivo em claro:

```sh
sudo systemd-creds setup 2>/dev/null || true
sudo install -d -m 0700 /etc/credstore.encrypted
sudo systemd-creds encrypt --with-key=host --name=nota-token /tmp/nota-token.txt /etc/credstore.encrypted/nota-token
sudo shred -u /tmp/nota-token.txt
sudo systemd-creds decrypt --name=nota-token /etc/credstore.encrypted/nota-token - | wc -c   # só o tamanho; nunca mostre o token
```

## 5. Cifrar a frase-senha (credencial `nota-frase`)

**[dono]** A frase não passa por arquivo em claro, nem por argumento de comando, nem pelo
histórico do shell (`read -s` não ecoa e o `printf` é um builtin, que não aparece no `ps`). Rode no
terminal do seu computador; pede primeiro a senha do `sudo` e depois a frase:

```sh
ssh -t re-servidor 'sudo -v && bash -c '"'"'read -rsp "Frase secreta do cofre: " F; echo; printf %s "$F" | sudo systemd-creds encrypt --with-key=host --name=nota-frase - /etc/credstore.encrypted/nota-frase; unset F'"'"''
```

(O mesmo comando, sem as aspas aninhadas, para ler com calma: dentro do `ssh -t re-servidor '...'`,
`sudo -v && bash -c 'read -rsp "Frase secreta do cofre: " F; echo; printf %s "$F" | sudo
systemd-creds encrypt --with-key=host --name=nota-frase - /etc/credstore.encrypted/nota-frase;
unset F'`.)

A frase tem de ser a MESMA do passo 4. O arquivo cifrado só abre neste HP (a chave do host fica
em `/var/lib/systemd/credential.secret`, só do root). Se o disco for refeito, a credencial se
perde e o dono refaz este passo.

**[orquestrador]** Confere sem ver a frase:

```sh
sudo ls -l /etc/credstore.encrypted/
sudo systemd-creds decrypt --name=nota-frase /etc/credstore.encrypted/nota-frase - | wc -c   # o tamanho da frase, nada mais
sudo chmod 0600 /etc/credstore.encrypted/nota-frase /etc/credstore.encrypted/nota-token
```

## 6. Subir o serviço

**[orquestrador]**

```sh
sudo systemctl enable --now nota.service
sleep 20
systemctl is-active nota.service
sudo -u replay nota estado --cofre /home/replay/cofre --estado /var/lib/nota
journalctl -u nota.service -n 15 --no-pager | grep -E 'destravado pela credencial|nao destravou|não destravou'
```

Esperado: `estado: destravado (sincronizado)`, `token: systemd` e, no journal, "destravado pela
credencial nota-frase". Se aparecer "não destravou ... Frase secreta incorreta", o serviço ficou
de pé e trancado: peça ao dono para refazer o passo 5. Servidor de sync fora do ar: o serviço
tenta de novo por uns 10 minutos.

As notas chegam pela sync; `ls /home/replay/cofre` deve mostrar o cofre depois do primeiro ciclo.
Teste de reinício do serviço (volta destravado sem ninguém digitar):

```sh
sudo systemctl restart nota.service && sleep 25 && sudo -u replay nota estado --estado /var/lib/nota --json
# "destravado":true
```

## 7. Ligar o atualizador

**[orquestrador]**

```sh
sudo systemctl enable --now nota-atualizar.timer
systemctl list-timers nota-atualizar.timer --no-pager
sudo systemctl start nota-atualizar.service      # um teste na hora
journalctl -u nota-atualizar.service -n 10 --no-pager
```

Sem novidade o atualizador não escreve nada no journal (o BUILD é igual ao instalado). Quando a
`main` receber um commit verde ele escreve "versao nova ...", "trocado para ...", "atualizado: ...".
Se a versão nova não ficar `active` e destravada em 60 s, ele volta sozinho: o link para a
anterior, os dados da cópia mais nova (`nota copias restaurar`, quando a versão anterior tem esse
comando), reinicia, e anota o sha em `/opt/rustidian/ruins`. O serviço fica `failed` no
`systemctl --failed` para você ver. Para tentar uma versão marcada ruim de novo, apague a linha
dela em `/opt/rustidian/ruins`.

## 8. Cópia legível para o Google Drive

**[orquestrador]** O `nota-drive` copia só de ida, a cada 15 min, as notas do cofre (sem
`.rustidian/` e sem `.nota-*.tmp`) para `gdrive:Rustidian-notas`; o que for apagado ou trocado vai
para `gdrive:Rustidian-notas-apagadas/<AAAA-MM-DD>`. Recusa rodar com o cofre vazio e para sozinho
se quiser apagar mais de 50 arquivos de uma vez.

```sh
sudo -u replay env DRIVE_COFRE=/home/replay/cofre DRIVE_PASTA=Rustidian-notas /usr/local/bin/nota-drive   # a primeira, a mão
sudo -u replay rclone lsf gdrive:Rustidian-notas | head
sudo systemctl enable --now nota-drive.timer
systemctl list-timers nota-drive.timer --no-pager
```

(O nome da pasta no Drive está em `Environment=DRIVE_PASTA=` do `nota-drive.service`.)

## 9. O cofre no backup cifrado (`rustic`)

**[orquestrador]** Acrescente `/home/replay/cofre` às fontes do perfil `~/.config/rustic/rustic.toml`
(hoje só tem `/home/replay/nota-servidor/dados`). Veja a forma que o arquivo já usa:

```sh
grep -n -B2 -A4 'sources\|source ' ~/.config/rustic/rustic.toml
```

e deixe a lista assim (a sintaxe do rustic 0.11 é `sources` dentro de `[[backup.snapshots]]`):

```toml
[[backup.snapshots]]
sources = ["/home/replay/nota-servidor/dados", "/home/replay/cofre"]
```

Confira que o serviço do backup (`backup-notas.service`) consegue LER `/home/replay/cofre` (se ele
usa `ProtectHome=` ou `ReadOnlyPaths=`, inclua o cofre) e rode uma vez:
`sudo systemctl start backup-notas.service && journalctl -u backup-notas.service -n 20 --no-pager`,
depois `rustic snapshots` deve listar o novo caminho. O cofre inclui a pasta `.rustidian/` (tudo o
que o app guarda lá), o que é desejado no backup.

## 10. Conferências finais

```sh
systemctl is-active nota.service nota-atualizar.timer nota-drive.timer      # tudo active
sudo -u replay nota estado --cofre /home/replay/cofre --estado /var/lib/nota # destravado, token: systemd
readlink /usr/local/bin/nota /opt/rustidian/atual                            # /opt/rustidian/atual/nota e versoes/<sha>
cat /opt/rustidian/ruins 2>/dev/null || echo "nenhuma versão ruim"
ls /opt/rustidian/versoes                                                    # até 3 versões
sudo find /var/lib/nota /home/replay/cofre -type f -newer /etc/systemd/system/nota.service | head -3
# Nenhum segredo em claro: nada com a frase ou o token no disco.
sudo ls -l /tmp/nota-token.txt 2>&1 | head -1                                # No such file
sudo grep -rl "nst_" /var/lib/nota /home/replay/cofre 2>/dev/null | head -1  # vazio (o token do aparelho começa com nst_)
```

Teste de reinício completo do HP (peça ao dono antes): `sudo reboot`, e 3 minutos depois
`sudo -u replay nota estado --estado /var/lib/nota` deve dizer destravado sem ninguém digitar.

## Desinstalar ou voltar

- **Parar de atualizar sozinho**: `sudo systemctl disable --now nota-atualizar.timer`. O `nota`
  instalado fica como está.
- **Fixar uma versão**: `sudo ln -sfn versoes/<sha> /opt/rustidian/atual && sudo systemctl restart nota.service`
  (com o timer desligado; ligado, ele volta para o BUILD da release).
- **Voltar à versão anterior à mão**: as últimas 3 ficam em `/opt/rustidian/versoes`; aponte o
  `atual` para a que quiser (comando acima) e anote o sha ruim em `/opt/rustidian/ruins`.
- **Parar a cópia para o Drive**: `sudo systemctl disable --now nota-drive.timer` (o que já está
  no Drive fica; as pastas `...-apagadas/` guardam o que o sync tirou).
- **Voltar a destravar à mão**: apague a linha `LoadCredentialEncrypted=nota-frase` do
  `nota.service`, `sudo systemctl daemon-reload && sudo systemctl restart nota.service` e use
  `sudo -u replay nota destravar --cofre /home/replay/cofre --estado /var/lib/nota`.
  Para esquecer a frase cifrada: `sudo shred -u /etc/credstore.encrypted/nota-frase`.
- **Desinstalar tudo**:
  ```sh
  sudo systemctl disable --now nota.service nota-atualizar.timer nota-drive.timer
  sudo rm /etc/systemd/system/nota.service /etc/systemd/system/nota-atualizar.* /etc/systemd/system/nota-drive.*
  sudo rm /usr/local/sbin/nota-atualizar /usr/local/bin/nota-drive /usr/local/bin/nota
  sudo rm -r /opt/rustidian
  sudo shred -u /etc/credstore.encrypted/nota-token /etc/credstore.encrypted/nota-frase
  sudo systemctl daemon-reload
  ```
  O cofre (`/home/replay/cofre`) e o estado (`/var/lib/nota`) não são apagados por isso.

## Quando algo dá errado

- `journalctl -u nota.service -b` e `journalctl -u nota-atualizar.service -b`.
- Serviço não sobe com "Failed to load credential": falta `/etc/credstore.encrypted/nota-token` ou
  `nota-frase` (passos 4 e 5), ou o nome embutido no arquivo não bate com o ID da unidade (refaça
  o `systemd-creds encrypt` com `--name=` igual).
- `nota estado` diz trancado: frase da credencial errada (ver o journal) ou o servidor de sync
  fora do ar (`systemctl status nota-servidor`).
- O atualizador diz "o SHA-256 ... não confere": a release foi trocada no meio do download ou
  foi adulterada; ele não troca nada e tenta de novo em 15 min.
