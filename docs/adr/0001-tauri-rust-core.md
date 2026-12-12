# ADR 0001 — Tauri 2 com núcleo Rust

- Status: aceito
- Data: 2026-07-23

## Contexto

O produto precisa receber UDP Art-Net, MIDI 1.0 e TCP Global Caché continuamente, manter uma máquina de estados determinística e continuar operando quando a janela é ocultada. A entrega principal é Windows x64, com macOS paralelo.

## Decisão

Usar:

- Tauri 2 para o shell desktop;
- React + TypeScript para a interface;
- Rust para rede, MIDI, regras, persistência, diagnóstico e atuação;
- IPC Tauri validado entre renderer e núcleo;
- builds nativos separados para Windows e macOS.

O renderer recebe snapshots limitados e não abre sockets Art-Net, MIDI ou Global Caché.

## Consequências

### Positivas

- Motor independente da renderização.
- Um único modelo de concorrência para protocolos e regras.
- Binário menor que uma distribuição Electron típica.
- `midir` pode usar CoreMIDI no macOS e WinMM no Windows sem addon Node/Electron.
- Tipos e invariantes críticos podem ser testados como Rust puro.

### Custos

- Rust é um pré-requisito adicional.
- Build e empacotamento precisam ser nativos por plataforma.
- A interface depende de contratos IPC explícitos.

## Alternativa registrada

Electron é fallback somente se um bloqueio técnico reproduzível tornar Tauri inviável. Preferência pessoal, familiaridade ou conveniência não atendem esse critério. Qualquer mudança exige novo ADR e atualização da especificação principal.

## Evidência inicial

- Scaffold oficial Tauri 2 criado no macOS.
- Janela e CSP configuradas.
- Snapshot inicial serializado pelo núcleo Rust.
- Workflow macOS/Windows definido.

O gate Windows permanece não comprovado até o workflow executar em runner Windows.
