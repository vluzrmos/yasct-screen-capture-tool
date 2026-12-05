<div align="center">

<img src="assets/icon.png" alt="YASCT Icon" width="128" height="128" />

# YASCT — Yet Another Screen Capture Tool

**Ferramenta de captura de tela rápida, leve e offline em Rust puro para Windows (Direct2D + DirectWrite + WinRT).**

</div>

---

## Recursos

- **Bandeja do Sistema (System Tray):**
  - **1 clique esquerdo:** ativa a captura por **seleção de área** (multi-monitor e `PerMonitorV2`).
  - **2 cliques esquerdos:** captura a **tela inteira** e abre diretamente no editor.
  - **Clique direito:** menu com **Selecionar Área**, **Capturar Tela Inteira**, **Atualizações**, **Sobre o YASCT** e **Fechar App**.
- **Ferramentas de Marcação Vetorial (barra à direita, com flip automático sobre a imagem se sair da tela):**
  - Retângulo (sem preenchimento e com preenchimento)
  - Seta
  - Círculo 1:1 (sem preenchimento e com preenchimento)
  - Elipse livre (sem preenchimento e com preenchimento)
  - Texto com **fontes instaladas no Windows**, tamanho, **negrito**, *itálico* e cor (paleta + seletor nativo)
  - Recortar área (ideal após capturar a tela inteira)
  - **Ler QR Code** (normal, modo escuro invertido e upscale 2×, com ações inteligentes para Links, Wi-Fi `netsh` e Texto)
  - **Detectar Texto / OCR Offline** via `Windows.Media.Ocr` (`pt-BR` e `en-US` — exibido automaticamente apenas quando disponível no Windows)
- **Ações Nativas (barra abaixo do canto inferior, com flip automático sobre a imagem se sair da tela):**
  - **Copiar** (`Ctrl+C`) — copia em `CF_DIB` + `PNG` para máxima compatibilidade
  - **Salvar como arquivo** (`Ctrl+S`) — `PNG`, `JPEG`, `BMP`, `WebP`
  - **Compartilhar** — abre o diálogo nativo de compartilhamento do Windows (`DataTransferManager`)
  - **Desfazer / Refazer** (`Ctrl+Z` / `Ctrl+Y`)
- **Zoom e Pan sem deslocamento:**
  - Role o scroll do mouse (ou `+` / `-` / `Ctrl+0`) para dar zoom de `25%` a `800%`, e segure `Espaço + arrastar` ou `botão do meio` para mover.
  - Todas as marcações ficam em coordenadas reais da imagem — dar zoom nunca desloca marcações e nunca altera o resultado final `1:1` copiado, salvo ou compartilhado.

## Como compilar e testar

```powershell
# Rodar testes automatizados
cargo test

# Compilar executável otimizado
cargo build --release
```

Executável final: `target\release\yasct.exe`
