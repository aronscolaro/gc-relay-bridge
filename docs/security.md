# Segurança do aplicativo

## Escopo

Aplicação desktop local em LAN confiável que recebe UDP Art-Net, MIDI local e controla relés Global Caché via TCP 4998.

## Ativos protegidos

- estado físico dos relés;
- configuração e mappings;
- latch `SafetyState`;
- integridade do motor e da fila de comandos;
- logs e pacote de suporte;
- credenciais de assinatura fora do repositório.

## Fronteiras de confiança

1. Renderer React ↔ comandos Tauri.
2. LAN ↔ parser Art-Net UDP.
3. LAN ↔ parser Global Caché TCP.
4. Dispositivo MIDI/driver ↔ adaptador MIDI.
5. Configuração importada ↔ configuração committed.
6. Build local/CI ↔ artefatos distribuídos.

## Ameaças e controles

| Ameaça                                   | Impacto                              | Controle obrigatório                                                       |
| ---------------------------------------- | ------------------------------------ | -------------------------------------------------------------------------- |
| Datagrama Art-Net malformado             | crash ou leitura fora de bounds      | validar assinatura, opcode, versão, length e bounds antes do payload       |
| Fonte Art-Net não autorizada             | atuação inesperada                   | NIC explícita, allowlist opcional e AUTO_LOCK por `sourceKey`              |
| Comando Global Caché injetado pela UI    | atuação arbitrária                   | comandos construídos no Rust; sem terminal raw                             |
| Resposta TCP fragmentada/ambígua         | transação incorreta                  | framing por `\r`, uma transação em voo e resposta terminal explícita       |
| Endpoint/relé duplicado                  | dois controladores para o mesmo alvo | unicidade em criação, importação, migração e runtime                       |
| Comando enfileirado após mudança de modo | atuação fora de contexto             | `modeEpoch`, `configGeneration` e revalidação imediatamente antes do write |
| Configuração parcial/corrompida          | estado inseguro                      | validação completa, temp + sync + rename e backup                          |
| Latch de recuperação perdido             | retomada indevida                    | `SafetyState` separado, atômico, com backup e fail-closed                  |
| Renderer comprometido                    | acesso ampliado ao host              | CSP restritiva, capability mínima, sem shell/filesystem/opener             |
| Log de alta frequência                   | exaustão de disco                    | logs rotativos e nenhum frame Art-Net individual em disco                  |
| Instalação adulterada                    | execução de binário malicioso        | checksums, Authenticode/timestamp e assinatura/notarização macOS           |

## Comportamento do aplicativo

- Capability do renderer contém somente `core:default`.
- CSP não permite rede arbitrária nem scripts externos.
- Aplicação inicia `DISARMED`.
- Snapshot Rust inicial não cria dispositivos ou saídas.
- Dados simulados existem apenas no fallback de preview do navegador.
- `SafetyState` e invariantes de configuração possuem testes unitários.
