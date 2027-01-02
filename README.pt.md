<p align="center"><img src="src/logo.png" alt="ViceLauncher" width="128"></p>

<h1 align="center">ViceLauncher</h1>

<p align="center">
  <strong>Um launcher rápido e estável para ports de GTA no PC, feito em Rust.</strong><br>
  Ache o port que combina com o seu PC, instale com um clique e jogue. Para Windows, macOS, Linux e Steam Deck. E entre em servidores multijogador pela mesma janela.
</p>

<p align="center">
  <a href="https://github.com/LuckyHead11/ViceLauncher/releases/latest"><img alt="Versão mais nova" src="https://img.shields.io/github/v/release/LuckyHead11/ViceLauncher?style=for-the-badge&label=download&color=7B5CFF"></a>
  <a href="#feito-em-rust"><img alt="Feito em Rust" src="https://img.shields.io/badge/made%20in-Rust-CE422B?style=for-the-badge&logo=rust&logoColor=white"></a>
  <a href="https://luckyhead11.github.io/ViceLauncher/"><img alt="Launchers abertos" src="https://img.shields.io/endpoint?style=for-the-badge&url=https%3A%2F%2Fvice.kirbybirdies.com%2Fapi%2Fbadge.json"></a>
  <a href="https://github.com/LuckyHead11/ViceLauncher/stargazers"><img alt="Estrelas" src="https://img.shields.io/github/stars/LuckyHead11/ViceLauncher?style=for-the-badge&color=E0A93B"></a>
</p>

<p align="center">
  <a href="#instalação">Instalação</a> &middot;
  <a href="#jogar-online">Online</a> &middot;
  <a href="#feito-em-rust">Rust</a> &middot;
  <a href="#recursos">Recursos</a> &middot;
  <a href="#ports-incluídos">Ports</a> &middot;
  <a href="#o-vice-board">Vice Board</a> &middot;
  <a href="#segurança-e-privacidade">Privacidade</a> &middot;
  <a href="#solução-de-problemas">Ajuda</a>
</p>

<p align="center"><a href="README.md">English</a> &middot; <a href="README.de.md">Deutsch</a> &middot; <a href="README.es.md">Español</a> &middot; <a href="README.fr.md">Français</a> &middot; <strong>Português</strong> &middot; <a href="README.ru.md">Русский</a> &middot; <a href="README.zh-CN.md">简体中文</a></p>

<p align="center"><img src="screenshots/play.png" alt="A aba Jogar, com um port recomendado, seus ports instalados e o Vice Board" width="900"></p>

> [!IMPORTANT]
> O ViceLauncher não inclui arquivos do jogo. Cada port usa a cópia que você já tem, ligada à pasta do port em vez de copiada.

> [!NOTE]
> O launcher pode ficar em português na primeira página da configuração ou em Configurações, Aparência, a partir da versão 3.0.7. Se algo não bater, vale a [versão em inglês](README.md).

## Jogar online

**O multijogador já vem junto.** A aba **Online** reúne todos os servidores de FasterMP, VI:MP, AmericasM e LeonidaMP em uma lista, com jogadores ao vivo do [PortWatch](https://portwatch-vi.xyz/servers/). Escolha um e pressione **Entrar**.

- **Ele se instala sozinho.** O launcher baixa o mod multijogador do site do autor, coloca no seu port, define seu nome de jogador e leva você ao servidor (Windows).
- **Você escolhe o port** de cada mod. Só aparecem os ports em que ele funciona.
- **Ache seu servidor.** Pesquise, filtre por mod, tipo e idioma e deixe os favoritos no topo.
- **Seu jogo solo continua seu.** FasterMP, VI:MP e LeonidaMP saem do port depois do jogo online.

Os mods multijogador são feitos por outras pessoas. No Linux e no macOS dá para ver a lista e copiar o nome ou o endereço de um servidor.

## Feito em Rust

O ViceLauncher 3 foi reescrito do zero em [Rust](https://www.rust-lang.org), para ser rápido e estável.

- **Rápido.** É um programa nativo, desenhado pela sua placa de vídeo. Não há navegador dentro dele nem nada mais para instalar antes.
- **Estável.** O Rust elimina muitos tipos de erro de memória antes mesmo de o programa ser gerado. Downloads, instalações e verificações rodam em segundo plano, então a janela continua respondendo.
- **Igual em todo lugar.** Windows, macOS, Linux e Steam Deck usam um só programa e um só código, com as mesmas telas. Os testes rodam nos três sistemas.

## Em resumo

| | |
| --- | --- |
| **Multijogador incluído** | Servidores de FasterMP, VI:MP, AmericasM e LeonidaMP em uma lista. Entrar instala o mod e leva você lá (Windows). |
| **Feito em Rust** | Um programa nativo e rápido para Windows, macOS, Linux e Steam Deck. |
| **Ports avaliados para o seu PC** | Veja como cada um combina com sua placa de vídeo, processador e memória. |
| **Predefinições gráficas** | Um controle de Ultra FPS a Ultra qualidade, em todo port com opções de imagem. |
| **Páginas do seu jeito** | Organize Jogar e a página de cada port com painéis de verdade que você arrasta e redimensiona. |
| **As melhores configurações, achadas para você** | Voos de teste curtos pela cidade escolhem a predefinição gráfica para o seu PC. |
| **Controles** | PlayStation 4 e 5, Xbox, Switch, Steam, 8BitDo e quase todos os outros, com remapeamento, inclinação e controle do mouse. |
| **Mods** | Todos os mods do PortWatch, sem os outros launchers, com o que os testadores viram no seu port. |
| **Saves** | Backups antes de cada início, um save para todos os ports e progresso da história. |
| **Relatórios de sessão** | Taxa de quadros, mínimos, memória e um gráfico de cada vez que você joga. |
| **Verificação de vírus** | Ports e mods são verificados antes de instalar: com o Microsoft Defender no Windows, ou o ClamAV no Linux se você tiver. |

## Recursos

### Ports

<img src="screenshots/port.png" alt="A aba Ports com a página de um port aberta" width="100%">

- **Uma lista que muda com os projetos.** Ela mostra os dez primeiros do [PortWatch](https://portwatch-vi.xyz) e mais [alguns](#ports-incluídos). Os que você instalou sempre ficam nela, e um cartão no canto avisa quando surge um novo.
- **Avaliados para o seu PC.** Um contorno dourado marca o port mais avançado entre os que rodam nele.
- **Como vai com os outros.** A página de um port mostra a taxa de quadros típica de quem tem a sua placa de vídeo, quando há dados suficientes, e todas as avaliações dele.
- **Um clique para instalar.** O jogo é ligado à pasta do port, então ele só ocupa o espaço dos próprios arquivos. O larp-more-better é a exceção: prepara a própria cópia, com cerca de 65 GB.
- **Instale vários em sequência,** e pause ou pule qualquer um.
- **Escolha uma versão.** Fique na mais nova ou fixe uma antiga.
- **Cópias de ports retirados.** Quando um port não está mais no GitHub, o launcher procura uma cópia no GTA HUB. Essas cópias não têm checksum. Dá para desligar em **Configurações, Atualizações**.
- **Erros em palavras simples.** Uma instalação que falhou ou um travamento ganha a própria página, com coisas para tentar.
- **Seus próprios ports.** Adicione um port que não está na lista.
- **Uma verificação do seu PC.** Mostra o que impediria ou deixaria um port lento, e como resolver.
- **Páginas do seu jeito.** Na engrenagem de Jogar e da página de um port instalado você arrasta os painéis de verdade, muda o tamanho e vê uma prévia. Dá para salvar os layouts, e cada port pode ter o seu.
- **Volte atrás depois de uma atualização ruim.** A versão anterior fica guardada. Um clique a traz de volta, e seus saves ficam.
- **Ports que foram retirados.** Eles ficam uma semana na sua lista, ou para sempre se você quiser. Uma configuração mostra todos.

### Opções

<img src="screenshots/options.png" alt="As opções de um port, com o controle de predefinições gráficas" width="100%">

- **Cinco predefinições:** Ultra FPS, FPS, Equilibrado, Qualidade e Ultra qualidade.
- **Sugestões para a sua placa de vídeo,** aplicadas com um clique.
- **Cada opção em palavras simples,** da documentação do próprio port, em grupos com busca.
- **Encontrar minhas melhores configurações.** Escolha a taxa de quadros que você quer, e até três voos de teste curtos acham a melhor predefinição que a mantém. No Windows, com o [VIrage](https://github.com/VIrage-bench/VIrage).
- **Códigos de configuração.** Envie a um amigo suas opções e mods de um port como um código curto. Ele vê cada mudança antes de usar.

### Controles

<table>
  <tr>
    <td width="50%"><img src="screenshots/input.png" alt="Visão ao vivo de um controle"></td>
    <td width="50%"><img src="screenshots/tilt.png" alt="Controle por inclinação com um controle em 3D"></td>
  </tr>
  <tr>
    <td align="center"><sub>A visão ao vivo mostra o que você aperta e o que o jogo recebe.</sub></td>
    <td align="center"><sub>O controle por inclinação gira junto com o controle nas suas mãos.</sub></td>
  </tr>
</table>

- **PlayStation 4 e 5, Xbox, Switch 1 e 2, os dois Steam Controller, 8BitDo e quase todos os outros.** Dois Joy-Con funcionam como um só controle.
- **Seu layout.** Mude qualquer botão, ajuste analógicos e gatilhos e guarde tudo em perfis.
- **Mouse e inclinação.** Mova o mouse com um analógico ou inclinando, e dirija ou olhe inclinando. Controles de Xbox não têm sensor de movimento, então neles isso não funciona.
- **Voltar ao launcher.** Segure HOME, Xbox ou PS por 5 segundos para sair do jogo para o launcher, e de novo para voltar.
- **O próprio launcher** pode ser usado com um controle: A seleciona, B volta, e LB e RB trocam de aba.

#### Teclado e mouse

Você não precisa adicionar nada: os ports têm o próprio modo de teclado e mouse, em que as teclas agem como um controle. Dois complementos dão controles de PC de verdade. **Use um deles, não os dois.**

| | TrueKeys | JF PC Native Controls |
| --- | --- | --- |
| **Onde pegar** | **Controles, Configuração** | **Mods** |
| **Instalado para** | O seu jogo, então todos os ports abaixo usam | Um port por vez |
| **Funciona com** | VODKA, Vodka Continued, Tequila, victory-bogdy, Suspect e PengVIn | VODKA, Larpcity, larp-more-better, victory-bogdy e Darner |
| **Mudar teclas** | No próprio programa | F2 no jogo |

- **Na dúvida?** Comece pelo modo do próprio port. Se quiser controles de PC de verdade, use o TrueKeys se o seu port está na coluna dele, e o JF PC Native Controls para larp-more-better, Larpcity e Darner.
- **Adicionou os dois?** Enquanto o JF PC Native Controls está ligado, o ViceLauncher deixa o TrueKeys fora desse port.
- **O motor Native do Tequila** não funciona com o TrueKeys. O motor normal funciona.

### Mods

<img src="screenshots/mods.png" alt="A aba Mods" width="100%">

- **Todos os mods do PortWatch,** sem os outros launchers que ele lista, com o que os testadores viram em cada port. O launcher avisa antes de adicionar um mod não confirmado para o seu. Alguns não podem ser instalados para você, e dizem por quê.
- **Mods instalados.** Veja por port, ligue ou desligue, atualize ou remova, e adicione com um clique um mod que você usa em outro port.
- **Conjuntos.** Guarde conjuntos de mods com nome para um port e troque entre eles.
- **Sem mods.** Inicie um port uma vez sem os mods. Se um mod causou o travamento, o relatório diz qual.
- **Seus próprios arquivos.** Adicione um mod de um arquivo e remova sem deixar rastros depois.
- **Estes mods funcionam?** Depois de jogar com um mod, diga se funcionou. Cada mod mostra o que outros jogadores disseram em cada port.
- **Nativa ou Clássica.** Diga para qual versão de Tequila, Suspect ou Vodka Continued é um mod. Ele espera enquanto você joga a outra.

### Saves

- **Um gerenciador de saves para cada port.** Guarde saves com um nome e depois restaure, exporte ou exclua.
- **Backups automáticos** antes de cada início e de cada atualização.
- **Sincronização de saves.** Use um save em todos os seus ports. O de cada port ganha backup antes.
- **Progresso da história,** lido do próprio save.

### Estatísticas

<table>
  <tr>
    <td width="50%"><img src="screenshots/session.png" alt="O relatório de uma sessão"></td>
    <td width="50%"><img src="screenshots/stats.png" alt="A página Estatísticas"></td>
  </tr>
  <tr>
    <td align="center"><sub>Uma sessão, com a taxa de quadros do começo ao fim.</sub></td>
    <td align="center"><sub>Todas as sessões juntas, de cada port.</sub></td>
  </tr>
</table>

- **Um relatório por sessão:** média, mediana, 1% e 5% mais baixos, um gráfico de quadros, CPU, memória e memória de vídeo, e capturas. Os últimos 20 por port ficam guardados.
- **O começo fica de fora,** 10 minutos se você não mudar, para que carregamento e shaders não pesem contra o port.
- **Um console ao vivo** mostra a saída do port, a taxa de quadros e a memória enquanto ele roda.
- **Compartilhar é com você.** Um relatório só sai do PC quando você clica em **Compartilhar**, com até cinco capturas marcadas.
- **Taxa de quadros em todos os ports,** até nos que não mostram, com quadros reais e gerados em duas linhas no mesmo gráfico. No Windows e no Linux.

### Do seu jeito

<table>
  <tr>
    <td width="50%"><img src="screenshots/themes.png" alt="Cinco temas em uma imagem: Light, Nord, Gruvbox Dark, Dracula e Tokyo Night"></td>
    <td width="50%"><img src="screenshots/setup.png" alt="A primeira página da configuração"></td>
  </tr>
  <tr>
    <td align="center"><sub>Light, Nord, Gruvbox Dark, Dracula e Tokyo Night, cinco das 14 opções.</sub></td>
    <td align="center"><sub>Uma configuração curta para começar.</sub></td>
  </tr>
</table>

- **14 temas,** movimento reduzido, alto contraste, texto em negrito e cores de status próprias para daltônicos.
- **Steam.** Adicione à Steam o launcher ou qualquer port instalado.
- **Caches.** Veja quanto espaço os shaders e downloads de cada port ocupam, e limpe.
- **Ferramentas de IA.** Claude Code e OpenCode podem controlar o launcher por um servidor MCP local. Ele fica desligado até você ligar em **Configurações, Avançado**, e só responde neste PC.

## Ports incluídos

O ViceLauncher sabe instalar, iniciar e configurar estes. A lista do launcher mostra os dez primeiros do PortWatch, mais Coroq, VODKA, Vodka Continued e todos os que você instalou, então ela muda. O [Vice Board](https://luckyhead11.github.io/ViceLauncher/) tem as notas e avaliações atuais.

| Port | Placas de vídeo | Linux | O que é |
| --- | --- | --- | --- |
| AMER | NVIDIA, AMD | Proton | Um fork do LarpCity para placas de 6 ou 8 GB, com versões separadas para placas sem ray tracing. |
| CNF 2.0 | NVIDIA, AMD | Proton | Uma nova reescrita D3D12 do port Larpcity, com FSR 4, DLSS, gera??o de quadros e interface s? para controle. |
| Coroq | NVIDIA, AMD, Intel | Proton | Um port que nasceu do Kelvaroq. O ViceLauncher inicia o motor dele diretamente. |
| Darner | NVIDIA | Proton | A versão NVIDIA do VIctory como programa próprio, com ajustes no F1 e dados no F3. |
| Larpcity AMD | AMD | Não | Larpcity com as correções para AMD, geração de quadros FSR e Anti-Lag 2. |
| larp-more-better | NVIDIA, AMD | Proton | DLSS, FSR e XeSS, geração de quadros, perfis de hardware e um menu no F10. |
| PengVIn | AMD | Nativo | Um port só para Linux e placas Radeon RDNA 2, 3 e 4, compilado do código-fonte. |
| WingVIn | AMD | Não | A versão do PengVIn para Windows, para placas Radeon RX 6000, 7000 e 9000 com Resizable BAR. |
| SHADDER | NVIDIA, AMD, Intel | Proton | Para placas de 6 GB ou mais, com DLSS, XeSS, FSR e geração de quadros. |
| Suspect | NVIDIA | Proton | Um port da linha do VIctory com todos os upscalers no download, taxa de quadros no F9 e ajustes no F10. |
| Tequila | NVIDIA | Proton | Um port da linha do VODKA com launcher próprio e preparação equilibrada de shaders. |
| Vice-Tay | NVIDIA | Proton | Um fork do VIctory ajustado em uma RTX 4090. |
| VIctory lowmem | NVIDIA | Proton | Feito para uma placa de 6 GB e 16 GB de memória. |
| VIctory xmem | AMD | Nativo | Um port só para Linux que mapeia a memória do jogo direto na placa de vídeo. |
| VODKA | NVIDIA, AMD | Proton | Um fork do Larpcity. **Não é mais mantido**; a 0.9.2 é a última versão. |
| Vodka Continued | NVIDIA, AMD | Proton | Dá sequência ao VODKA, principalmente com correções de memória e engasgos. |

## Instalação

Baixe a versão mais nova em [Releases](https://github.com/LuckyHead11/ViceLauncher/releases/latest). O launcher não precisa de mais nada. As ferramentas de que um port precisa são instaladas com ele.

### Windows

Precisa do Windows 10 22H2 de 64 bits ou do Windows 11.

1. Execute **ViceLauncher-Setup-\<version\>.exe**. Ele instala só para você, então não pede administrador.
2. Se o SmartScreen aparecer, escolha **Mais informações** e depois **Executar assim mesmo**. O instalador não é assinado.

Sem instalador? Descompacte **ViceLauncher-\<version\>-portable-win-x64.zip** em qualquer lugar e execute `ViceLauncher.exe`. Mantenha os arquivos e pastas ao lado. As configurações ainda vão para a sua pasta de usuário; coloque um arquivo vazio chamado `portable.txt` ao lado do programa para guardá-las ali também.

### macOS

Precisa de um Mac com chip Apple (M1 ou mais novo) e macOS 15 ou mais novo.

1. Descompacte **ViceLauncher-\<version\>-macos-arm64.zip**, mova o **ViceLauncher** para a pasta **Aplicativos** e abra.
2. O macOS diz que não consegue verificar o app, porque ele não é assinado com uma conta de desenvolvedor da Apple. Feche a mensagem, abra **Ajustes do Sistema, Privacidade e Segurança** e clique em **Abrir Mesmo Assim**.

Estes ports rodam em um Mac:

| Port | Precisa de |
| --- | --- |
| WinMac | Qualquer chip Apple, Rosetta e o Game Porting Toolkit da Apple |
| BareMetalVI | Qualquer chip Apple, sem instalar mais nada |
| larp-macos | M3 ou mais novo, macOS 27, 24 GB de memória e CrossOver Preview |

A medição de quadros e **Encontrar minhas melhores configurações** ainda não funcionam no Mac.

### Linux

Precisa de um sistema de 64 bits como Ubuntu 24.04, Debian 13, Fedora 40 ou mais novo, e um driver de vídeo com Vulkan. Ports de Windows também precisam da Steam com uma versão do Proton.

**AppImage**, que se atualiza sozinho:

```sh
chmod +x ViceLauncher-<version>-linux-x86_64.AppImage
./ViceLauncher-<version>-linux-x86_64.AppImage
```

<details>
<summary><strong>Debian, Ubuntu, Mint, Fedora ou sem root</strong></summary>

**Debian, Ubuntu, Mint:**

```sh
sudo apt install ./ViceLauncher-<version>-linux-x86_64.deb
```

**Fedora:**

```sh
sudo dnf install ./ViceLauncher-<version>-linux-x86_64.rpm
```

**Tarball ou zip**, só para o seu usuário e sem root:

```sh
tar -xzf ViceLauncher-<version>-linux-x86_64.tar.gz
cd ViceLauncher-<version>-linux-x86_64
./install-linux.sh
```

</details>

Os controles podem precisar de permissão uma vez. A página **Configuração** da aba **Controles** faz isso para você e pede a sua senha.

### Steam Deck

Use o AppImage no modo Desktop e clique em **Adicionar o ViceLauncher à Steam** em **Configurações, Geral**. No modo Jogo, o launcher abre em tela cheia com texto e botões maiores. Cada port instalado também pode ser adicionado à Steam. Deixe desligada, nesses itens, a opção da Steam que força uma ferramenta de compatibilidade do Steam Play, porque o launcher já roda o Proton.

### Primeiro início

Uma configuração curta pede duas pastas e algumas escolhas:

1. **A pasta do jogo**, a que contém `game_scarlett_master.exe`.
2. **Uma pasta para os ports** na mesma unidade. O jogo não pode ser ligado a outra unidade.

Depois escolha um port, clique em **Instalar** e em **Jogar**. O primeiro início de um port pode demorar, porque ele monta os shaders.

## Atualização

- **Os ports** mostram um botão de atualizar com as notas da versão. **Configurações, Atualizações** pode verificar de tempos em tempos e atualizar para você.
- **O launcher instalado no Windows, o zip portátil, o app de Mac, o AppImage e o tarball** se atualizam sozinhos e abrem a versão nova ao terminar. Uma atualização grande mostra as mudanças em página inteira; uma de correções, em uma janela pequena.
- **Os pacotes `.deb` e `.rpm`** não fazem isso. Baixe o pacote novo e instale do mesmo jeito.

Vindo da 2.6 ou anterior? Configurações, ports e saves são lidos das mesmas pastas de antes.

## O Vice Board

[O site público](https://luckyhead11.github.io/ViceLauncher/) funciona sem instalar nada. Ele mostra quem está jogando, até onde cada port chegou, avaliações, hardware e os relatórios de sessão que as pessoas quiseram compartilhar. Cada port tem a própria página.

Compartilhar números e avaliações é opcional. [O que é enviado, exatamente](https://luckyhead11.github.io/ViceLauncher/privacy.html) lista cada campo. Você pode mudar a resposta em **Configurações, Geral**.

## Segurança e privacidade

- **Um sinal conta o launcher.** No primeiro início ele envia ao Vice Board um número aleatório, a versão e se roda no Windows, no macOS ou no Linux, antes de você escolher algo sobre compartilhar.
- **Todo o resto é escolha sua.** Com o envio ligado, ele também manda seu hardware, o port que você joga, como rodou e quais mods da lista estavam ligados. Seu nome, conta, pasta do jogo, saves e logs nunca são enviados.
- **O launcher só lê a pasta do jogo.** Os ports recebem links para ela. Se um port alterar um arquivo do jogo por um link, o launcher não consegue impedir, mas verifica quando o port fecha e avisa você.
- **Outras conexões** são o PortWatch, o GitHub e os outros sites que hospedam ports, e as ferramentas de que um port precisa para ser compilado.
- **Relatórios de travamento** abrem no navegador, para você ler e alterar antes de enviar.
- **Todo port e mod passa por verificação de vírus** antes de ser descompactado, com o Microsoft Defender no Windows e o ClamAV no Linux se você tiver. Um port compilado do código-fonte é verificado antes. A página do port mostra o resultado, e dá para desligar em **Configurações, Atualizações**.
- **A aba Online** lê a lista de servidores do PortWatch. Ao entrar, o mod multijogador é baixado do site do autor e conferido com a soma de verificação dele; a AmericasM não publica nenhuma.

## Solução de problemas

- **O teclado não faz nada em um port.** Se você adicionou os dois complementos de teclado, remova um deles; veja [Teclado e mouse](#teclado-e-mouse).
- **Nada acontece ao clicar em Jogar.** Confira a pasta do jogo em **Configurações, Geral** e depois abra o último log nas **Ferramentas** do port.
- **O gerenciador de saves mostra a pasta errada.** Use **Mudar pasta** ali.
- **Uma sessão não tem taxa de quadros.** O port não informa e o launcher não conseguiu medir. O relatório guarda todo o resto.
- **Uma sessão não tem capturas no Linux.** Instale `grim`, `spectacle`, `scrot` ou ImageMagick.
- **O launcher não encontra o Proton.** Instale a Steam e uma versão do Proton, e reinicie o launcher.
- **Outra coisa?** [Abra uma issue](https://github.com/LuckyHead11/ViceLauncher/issues) e anexe o log.

## Para usuários avançados

<details>
<summary><strong>Onde tudo fica</strong></summary>

| O quê | Windows | Linux |
| --- | --- | --- |
| Configurações e logs | `%LOCALAPPDATA%\ViceLauncher` | `~/.local/share/ViceLauncher` |
| Saves com nome e backups | `saves` nessa pasta | igual |
| Relatórios de sessão | `sessions` nessa pasta | igual |
| Ports | a pasta que você escolheu | igual |

Em um Mac, as configurações e os logs ficam em `~/Library/Application Support/ViceLauncher`, e o resto é igual.

Desinstalar o launcher deixa essas pastas no lugar. Exclua você mesmo para remover tudo.

</details>

<details>
<summary><strong>Linha de comando</strong></summary>

O programa instalado também funciona sem janela:

```sh
vicelauncher --list            # ports e o que está instalado
vicelauncher --install <id>    # instala um port
vicelauncher --update <id>     # atualiza um port instalado
vicelauncher --run <id>        # inicia um port e espera ele fechar
vicelauncher --shortcut <id>   # cria um atalho na área de trabalho
vicelauncher --help            # todo o resto
```

</details>

<details>
<summary><strong>Compilar do código-fonte</strong></summary>

O launcher inteiro está em `rust/`. Você precisa do Rust 1.100.1; o `rust/rust-toolchain.toml` escolhe para você.

```sh
cd rust
cargo run -p vicelauncher                 # compilar e iniciar
cargo test --workspace                    # testes
cargo run -p vicelauncher -- --selftest   # autoteste
```

No Ubuntu, instale isto antes:

```sh
sudo apt install build-essential pkg-config libfontconfig-dev libwayland-dev \
  libxkbcommon-dev libxcb1-dev libxkbcommon-x11-dev libvulkan1 libdbus-1-dev
```

Para gerar os pacotes de Linux, rode `cargo build --release --locked -p vicelauncher` em `rust` e depois `./scripts/build-linux.sh --fetch-appimagetool` na pasta principal. Eles ficam em `dist/`.

Os launchers antigos em C# e Python ainda estão em `src/` e `linux/`, mas não recebem mais atualizações.

</details>

## Traduções

Esta página, o launcher e o Vice Board podem ser traduzidos. [Como ajudar](Languages/README.md).

## Histórico de estrelas

<a href="https://www.star-history.com/?repos=luckyhead11%2Fvicelauncher&type=date&legend=top-left">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&theme=light&legend=top-left" />
   <img alt="Gráfico do histórico de estrelas" src="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&legend=top-left" />
 </picture>
</a>

<p align="center">Se o ViceLauncher foi útil para você, <a href="https://github.com/LuckyHead11/ViceLauncher/stargazers">uma estrela</a> ajuda outras pessoas a encontrá-lo.</p>

portwatch-verify-emtqhh5xow8j
