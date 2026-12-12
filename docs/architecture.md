# Arquitetura implementada

## Autoridade e fluxo

O núcleo Rust é a única autoridade de controle. A interface React edita configuração e lê snapshots; ela não abre sockets.

```text
Art-Net UDP ─┐
             ├─> AutomationCore -> OutputCoordinator -> sessão TCP serial -> Global Caché
MIDI/midir ──┘          │                    │
                       │                    └─ confirmação getstate/setstate
                       └─ snapshot limitado -> IPC Tauri -> React
```

## Componentes

- `integrations/artnet`: parser ArtDmx, sequência, Auto Lock/HTP, monitor, ArtPollReply e serviço UDP.
- `integrations/midi`: parser CC/Note, portas, hot-plug, monitor e Learn com supressão do evento capturado.
- `integrations/global_cache`: protocolo tipado, descoberta AMXB, cliente e uma sessão serial por endpoint.
- `engine/automation_core`: regras de nível/nota, startup, freshness, OR ternário e ligação com saídas.
- `engine/output_coordinator`: modos, elegibilidade, dwell, deduplicação, override e recuperação.
- `engine/automation_runtime`: ator assíncrono, sessões, revalidação de comandos e métricas.
- `config/repository`: JSON versionado, gravação atômica, backup, importação e exportação.
- `safety`: latch separado e fail-closed para `REQUIRE_MANUAL_REARM`.

## Invariantes de segurança

- O processo sempre inicia `DISARMED`.
- `WAIT_FOR_FIRST_EVENT` não é interpretado como perda de sinal.
- Um comando só é enviado em `ARMED`, para saída habilitada, comissionada, conectada e validada nas capacidades.
- Mudança de modo/configuração invalida comandos ainda não escritos.
- `setstate` é construído internamente e exige confirmação exata. O cliente
  aceita `state` conforme a API e o eco `setstate` observado no IP2CC, sempre
  conferindo conector e estado.
- O evento capturado pelo MIDI Learn não é encaminhado ao motor.
- Fechar a janela com operação em bandeja não encerra o motor; Sair é recusado enquanto Armado.
