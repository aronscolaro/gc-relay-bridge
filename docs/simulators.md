# Simuladores de desenvolvimento

Os simuladores existem para desenvolver e provar o comportamento do motor sem depender de equipamentos físicos. Eles não substituem os gates de hardware do plano principal.

## Global Caché fake

`src-tauri/src/simulators/global_cache.rs` oferece:

- perfis IP2CC, GC-100-12 e GC-100-06;
- três relés nos perfis compatíveis;
- `getversion`, `getdevices`, `getstate` e `setstate`;
- framing TCP terminado em `CR`;
- respostas fragmentadas ou agrupadas;
- atraso, timeout silencioso, EOF e erros forçados;
- limite configurável de conexões;
- troca de identidade/capacidades por reconexão;
- reboot com retorno dos relés para Off.

O servidor usa `127.0.0.1` e uma porta efêmera por padrão, evitando exposição na rede local durante testes.

## Gerador Art-Net

`src-tauri/src/simulators/artnet.rs` constrói ArtDmx e envia datagramas UDP. O simulador suporta:

- Port-Address de 15 bits;
- Physical e Sequence;
- sequência desativada com valor zero;
- wrap de sequência `255 → 1`;
- payload ArtDmx válido;
- envio de valor para qualquer canal de 1 a 512;
- socket IPv4 com broadcast habilitado.

Os testes usam loopback e porta efêmera. Nenhum listener de produção é aberto nesta fase.

## MIDI mock

`src-tauri/src/simulators/midi.rs` produz mensagens de CC, Note On, Note Off, Clock e Active Sensing. Eventos realtime retornam ausência de valor de trigger e, portanto, não entram no motor de regras.

## Provas automatizadas

A suite Rust cobre:

- UDP Art-Net até a regra e atuação do fake;
- MIDI mock até a regra e atuação do GC-100-12 fake;
- threshold Art-Net `127/128` e MIDI `63/64`;
- histerese, debounce e OR ternário;
- modos, dwell, override, recuperação manual e persist-before-command;
- respostas TCP fragmentadas/agrupadas e injeção de falhas;
- mudança de capacidades após reconexão;
- 10.000 frames estáveis sem `setstate` adicional.

Execute com:

```text
cargo test --manifest-path src-tauri/Cargo.toml
```
