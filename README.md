<div align="center">

<img src="assets/icon.png" alt="YASCT Icon" width="144" height="144" />

# YASCT — Yet Another Screen Capture Tool

**Ferramenta de captura de tela rápida, leve e 100% offline em Rust puro para a bandeja do sistema do Windows.**

Escrita em Rust nativo com **Win32 + Direct2D + DirectWrite + WIC + WinRT** (~900 KB de executável, baixíssimo uso de RAM, zero dependências externas).

<br />

![Demonstração de captura e anotações vetoriais do YASCT](assets/demo-capture.gif)

</div>

---

## Recursos

- **Sempre na bandeja do sistema (System Tray):** abre silenciosamente ao lado do relógio, sem janela de console, com `PerMonitorV2` DPI awareness e proteção de instância única.
- **Visual nativo do Windows 11 (Fluent):** janelas com fundo Mica que seguem o tema claro ou escuro e a cor de destaque do sistema. Onde o Mica não existe (Windows 10), o fundo é uma cor lisa.
- **Ativação instantânea no ícone da bandeja (sem delay de duplo clique):**
  - **Clique esquerdo (1 clique):** inicia imediatamente a captura configurada como principal (**Seleção de Área** por padrão; configurável para **Tela Inteira** pelo menu).
  - **Clique direito:** menu com **Selecionar Área**, **Capturar Tela Inteira**, **Clique principal** (*Selecionar Área* / *Tela Inteira*), **Atalhos...**, **Iniciar com o Windows** (marcado por padrão), **Atualizações**, **Sobre o YASCT** e **Fechar App**.
- **Atalhos globais configuráveis (`Atalhos...`):**
  - Nenhum atalho vem pré-cadastrado; configure livremente atalhos globais para **Capturar área** e **Tela inteira**.
  - Proteção dupla contra conflitos: bloqueia atalhos padrão do Windows/sistema e testa em tempo real via `RegisterHotKey`, impedindo sobrescrever qualquer atalho já em uso pelo Windows ou por outro aplicativo.
- **Camada vetorial de anotações (qualidade SVG sem perda ao redimensionar):**
  - **Selecionar / Mover / Redimensionar (`↖`):** clique em qualquer marcação sobre a imagem para selecionar, arraste para reposicionar, redimensione pelos **8 handles (pontos)** — segure **`Shift`** para manter a proporção — ou remova individualmente clicando no **botão `×` vermelho** no canto da marcação (ou pressionando **`Delete`**).
  - **Formas com alternância vazado/preenchido no mesmo botão:** **Retângulo**, **Círculo (1:1)**, **Elipse**, **Estrela** e **Coração** (clique novamente no botão já ativo para alternar entre vazado e preenchido; opção rápida de opacidade `100%` / `35%`).
  - **Seta** com ponta proporcional à espessura, 3 espessuras de traço (padrão mais fina), paleta rápida e seletor de cor nativo do Windows (`ChooseColorW`).
  - **Área de captura e formas redimensionáveis/móveis:** arraste qualquer um dos **8 pontos (handles)** para redimensionar naquela direção (`Shift` mantém a proporção) ou clique na **aresta entre os pontos** (cursor de mover) para reposicionar toda a forma ou toda a área selecionada (com `Ctrl+Z` / `Ctrl+Y`).
  - **Desfazer (`Ctrl+Z`), Refazer (`Ctrl+Y`) e Limpar tudo:** todas as operações (desenhar, mover, redimensionar, trocar estilo, recortar e limpar tudo) são reversíveis.
- **Barras flutuantes inteligentes com ícones mnemônicos e tooltips:**
  - **Ferramentas:** aparecem à **direita** da área selecionada (fora da imagem e do delimitador); se ultrapassarem a borda da tela, aparecem automaticamente **por cima da imagem**.
  - **Ações:** aparecem **abaixo do canto inferior** (fora da imagem e do delimitador); se ultrapassarem a borda inferior, aparecem **por cima da imagem** sem sobrepor as ferramentas.
- **Ações nativas do Windows:**
  - **Copiar (`Ctrl+C`):** grava simultaneamente `CF_DIB` e formato `PNG` na área de transferência para colar em qualquer aplicativo (WhatsApp, Discord, Slack, Word, Paint, navegadores).
  - **Salvar como arquivo (`Ctrl+S`):** diálogo nativo com suporte a `PNG`, `JPEG`, `BMP` e `WebP`.
  - **Compartilhar:** abre o **Share Sheet nativo do Windows 10/11** (`DataTransferManager`) e minimiza automaticamente o editor para a barra de tarefas, liberando a visualização do app de destino (WhatsApp, E-mail, Teams, Proximidade, etc.).
  - **Minimizar para a barra de tarefas (`—`):** botão ao lado de Fechar que minimiza a sessão de edição atual para a barra de tarefas; ao clicar novamente no ícone da barra de tarefas, ele some e você retorna exatamente para a captura e marcações em andamento.

---

## Texto com Seletor de Fontes e Redimensionamento Vetorial

<div align="center">

![Seletor de fontes com filtro, prévia ao vivo e redimensionamento vetorial do texto](assets/demo-fonts-zoom.gif)

</div>

- **Inserção de texto com fontes instaladas no Windows:**
  - **Dropdown rolável** (scroll do mouse ou barra de rolagem clicável/arrastável) exibindo o **nome da fonte** ao lado da prévia **`Lorem ipsum`** renderizada na própria fonte.
  - **Filtro instantâneo por digitação:** com a lista aberta, basta digitar qualquer trecho do nome da fonte para filtrar.
  - **Prévia ao vivo sobre a imagem:** passar o mouse sobre cada fonte na lista atualiza o texto sobre a captura em tempo real antes mesmo de clicar.
  - **Edição completa:** cursor móvel (setas, `Home`/`End`, `Ctrl+←`/`Ctrl+→` ou clique no texto), colar com `Ctrl+V` e emojis coloridos (`Win+.`).
  - Suporte a **tamanho**, **negrito**, **itálico**, **cor** e **esticamento vetorial (estilo SVG)** pelas bordas/cantos (`Shift` mantém a proporção).
- **Zoom (`25%` a `800%`) e Pan sem alterar o resultado final:**
  - Role o **scroll do mouse** (ou `+` / `-` / `Ctrl+0`) para aproximar/afastar mantendo o ponto sob o cursor fixo; segure **`Espaço + arrastar`** ou o **botão do meio** para mover.
  - Todas as marcações são armazenadas em coordenadas reais da imagem — dar zoom nunca desloca marcações e a exportação (**Copiar / Salvar / Compartilhar / QR / OCR**) é sempre renderizada em resolução nativa **`1:1`**.

---

## Leitor de QR Code e OCR Offline Integrados

<div align="center">

![QR Code de Wi-Fi e tabela lidos offline, com cópia e troca de idioma do OCR](assets/demo-qr-ocr.gif)

</div>

- **Ler QR Code (`rqrr`):**
  - Decodificação robusta com fallback invertido (QR Code claro em telas em modo escuro) e upscale 2× automático para códigos pequenos.
  - Ações inteligentes no diálogo: **Links** (abrir no navegador), **Wi-Fi** (exibe SSID/senha e adiciona a rede direto ao Windows via `netsh wlan add profile`), **PIX / Texto / vCard** com cópia inteligente e *Salvar como*.
- **Detectar Texto / OCR Offline (`Windows.Media.Ocr`):**
  - Usa o motor nativo do Windows 10/11 — **0 MB extras** no executável, **100% offline** e rápido (<150 ms).
  - O botão de OCR é exibido e habilitado **automaticamente apenas quando o `Windows.Media.Ocr` está disponível** no sistema.
  - Suporte prioritário a **Português (Brasil) `PT-BR`** e **Inglês `EN-US`** com troca instantânea de idioma direto no diálogo de resultado.
  - **Preservação de estrutura e colunas:** reconstrói automaticamente o alinhamento horizontal de tabelas, colunas e indentação a partir das coordenadas (`BoundingRect`) de cada palavra retornada pelo motor, exibido em fonte monoespaçada (`Consolas`) com rolagem horizontal.
- **Atualizações pelo GitHub Releases (opcional):**
  - Desativada por padrão (mantém o app **100% offline** até você optar por verificar).
  - Suporte a verificação manual ou automática a cada 12 horas via redirecionamento `releases/latest` (sem consumir cota da API do GitHub, com persistência de horário/ETag e backoff automático em caso de rate-limit), bolinha laranja no ícone da bandeja e validação obrigatória de integridade **`SHA-256`** contra `SHA256SUMS.txt` (sem ela, a atualização é cancelada).

---

## Atalhos de Teclado e Mouse

| Atalho | Ação |
| --- | --- |
| **Clique esquerdo** no ícone da bandeja | Captura instantânea (Área ou Tela Inteira, configurável no menu) |
| **Clique direito** no ícone | Abrir menu de opções |
| **Scroll do mouse** / `+` / `-` | Zoom centrado no cursor (`25%` – `800%`) |
| `Ctrl+0` | Redefinir zoom para `100%` |
| `Espaço + arrastar` ou **botão do meio** | Mover (pan) a imagem ampliada |
| `Shift` + arrastar handle | Redimensionar mantendo a proporção |
| `Delete` / `Backspace` | Remover marcação selecionada |
| `Ctrl+Z` / `Ctrl+Y` | Desfazer / Refazer |
| `Ctrl+C` | Copiar imagem final (`1:1`) |
| `Ctrl+S` | Salvar imagem como arquivo |
| `ESC` | Cancelar / fechar editor ou janela |

---

## Download e Instalação

A cada release publicada (tag `v*`), o GitHub Actions gera automaticamente:
- **Instalador Windows (`yasct-setup-x64.exe`):** instala por usuário (sem exigir admin), com opção de iniciar com o Windows e atualização silenciosa.
- **Executável Portátil (`yasct-portable-x64.exe`):** pronto para rodar de qualquer pasta, com auto-atualização no próprio arquivo.
- **`SHA256SUMS.txt`:** hashes SHA-256 para validação de integridade.

---

## ⚠️ Problemas Conhecidos

### Erro ao salvar em Documentos / Imagens / Área de Trabalho (Acesso Controlado a Pastas)

Se o **Acesso Controlado a Pastas** (proteção contra ransomware do Windows Defender) estiver ativo, o Windows bloqueia o YASCT de gravar nas pastas protegidas, inclusive quando estão no OneDrive. Nesse caso aparece um erro enganoso, como *"Arquivo não encontrado"* ou *"O sistema não pode encontrar o arquivo especificado"* (`os error 2`).

Para confirmar, veja o Visualizador de Eventos em `Microsoft-Windows-Windows Defender/Operational`, Event ID `1123`.

Para resolver, escolha uma das opções:

1. **Pela interface:** Segurança do Windows → Proteção contra vírus e ameaças → Gerenciar proteção contra ransomware → **Permitir um app por meio de Acesso a pastas controladas** → **Adicionar um aplicativo permitido** → *Aplicativos bloqueados recentemente*.

   > Ao ver o aviso de bloqueio do YASCT, clicar em **Sim** abre diretamente a página de proteção contra ransomware.

2. **Pelo PowerShell (como Administrador):**

   ```powershell
   Add-MpPreference -ControlledFolderAccessAllowedApplications "$env:LOCALAPPDATA\Programs\YASCT\yasct.exe"
   ```

   Para desfazer:

   ```powershell
   Remove-MpPreference -ControlledFolderAccessAllowedApplications "$env:LOCALAPPDATA\Programs\YASCT\yasct.exe"
   ```

3. **Ou** salve em uma pasta não protegida (por exemplo, `Downloads` ou outra unidade).

> [!NOTE]
> O caminho acima é o local padrão do instalador (`%LOCALAPPDATA%\Programs\YASCT\yasct.exe`, instalação por usuário). A permissão vale para o **caminho exato** do executável: o executável portátil (`yasct-portable-x64.exe`, na pasta onde você o salvou), o build de desenvolvimento (`target\release\yasct.exe`) e instalações em outra pasta precisam ser liberados separadamente, informando o caminho completo de cada um.
>
> O YASCT **não** se adiciona sozinho à lista de permitidos (nem pelo instalador): isso exigiria privilégios de administrador. A liberação é sempre uma decisão manual do usuário.

---

## Como compilar

Requisitos: [Rust](https://rustup.rs/) (toolchain `x86_64-pc-windows-msvc`) no Windows 10 ou Windows 11.

```powershell
# Compilar executável otimizado (~900 KB)
cargo build --release
```

O executável final será gerado em:

```text
target\release\yasct.exe
```

## Testes

O projeto possui **53 testes automatizados** cobrindo transformações de zoom/pan, camada vetorial (hit-test, mover, redimensionar marcações e a própria área de captura com e sem `Shift`, remover individualmente, limpar tudo, desfazer/refazer), layout inteligente sem sobreposição das barras, filtro e scrollbar do dropdown de fontes, renderização offscreen `1:1` bit-a-bit exata (Estrela, Coração, Seta e Texto), decodificação de QR Code, OCR offline ponta a ponta com reconstrução de tabelas/colunas (`Windows.Media.Ocr`), validação de atalhos globais, contraste e cores do tema das janelas, diagnóstico de bloqueio por Acesso Controlado a Pastas ao salvar e atualizador (`semver`, redirect `releases/latest`, agendamento/backoff e `SHA-256`):

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
```

Os dois comandos também rodam no GitHub Actions a cada push na `main` e em cada pull request.

## Estrutura do projeto

```text
├── .github/workflows/
│   ├── ci.yml               # Clippy, testes e validação do instalador em push/PR
│   └── release.yml          # Build automático do portátil, instalador e GitHub Release
├── installer/
│   └── setup.iss            # Script Inno Setup do instalador Windows
├── winget/
│   └── manifests/           # Manifestos do winget (novas tags são enviadas pelo release.yml)
├── assets/
│   ├── app.ico              # Ícone multi-resolução embutido no .exe
│   ├── icon.png             # Ícone 256×256 para documentação
│   ├── demo-capture.gif     # Demonstração de captura, formas e redimensionamento
│   ├── demo-fonts-zoom.gif  # Demonstração de filtro de fontes e redimensionamento vetorial
│   └── demo-qr-ocr.gif      # Demonstração de leitura de QR Code e OCR offline
├── src/
│   ├── main.rs              # Ponto de entrada, DPI PerMonitorV2, WinRT STA e instância única
│   ├── tray.rs              # Bandeja do sistema (clique instantâneo configurável, menu e badge)
│   ├── capture.rs           # Captura da tela virtual multi-monitor (BGRA 32-bit)
│   ├── editor/
│   │   ├── mod.rs           # Overlay interativo, eventos de mouse/teclado e estado do editor
│   │   ├── model.rs         # Camada vetorial, zoom/pan, handles, Shift-proporção e histórico
│   │   ├── layout.rs        # Posicionamento inteligente das barras e dropdown de fontes
│   │   ├── text_edit.rs     # Texto em edição: cursor, emojis, palavras e linhas
│   │   ├── icons.rs         # Ícones mnemônicos vetoriais em Direct2D
│   │   └── renderer.rs      # Pipeline unificado Direct2D + DirectWrite + WIC offscreen 1:1
│   ├── clipboard.rs         # Área de transferência (copiar/colar com nova tentativa se ocupada)
│   ├── registry.rs          # Leitura e escrita de configurações no Registro do Windows
│   ├── export.rs            # Copiar (CF_DIB + PNG), Salvar como e Share Sheet nativo WinRT
│   ├── fluent.rs            # Visual Windows 11 dos diálogos (Mica, tema, cor de destaque, Direct2D)
│   ├── hotkeys.rs           # Atalhos globais (validação de conflitos Windows/apps + diálogo)
│   ├── qr.rs                # Decodificação de QR Code (rqrr), parser Link/Wi-Fi/Texto
│   ├── ocr.rs               # OCR offline nativo via Windows.Media.Ocr (pt-BR / en-US)
│   ├── dialog.rs            # Janelas Sobre, Atualizações, QR Code, OCR e avisos
│   ├── updater.rs           # Verificador/instalador via GitHub Releases + WinHTTP + SHA-256
│   └── win_util.rs          # Utilitários Win32 (ChooseColorW, diálogos, ícones)
├── LICENSE                  # Licença MIT
├── app.manifest             # Manifesto Common-Controls v6 + PerMonitorV2
├── build.rs                 # Incorporação do ícone, manifesto e metadados de build
├── Cargo.lock               # Versões exatas das dependências (builds reproduzíveis)
└── Cargo.toml               # Dependências e perfil release otimizado para tamanho
```
