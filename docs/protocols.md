# Protocolos

## Art-Net

- Porta UDP padrão: 6454.
- ArtDmx: valida cabeçalho, opcode, versão, comprimento par de 2 a 512 bytes e Port-Address de 15 bits.
- Canais são 1–512; pacote curto deixa canal ausente como desconhecido, nunca como zero.
- Sequência zero é aceita como sem ordenação; duplicatas/antigos/gaps são contabilizados.
- `AUTO_LOCK`: primeira fonte válida permanece até o timeout configurado.
- `HTP_MERGE`: máximo de duas fontes, maior valor por canal e retenção de 10 s.
- ArtPollReply permanece desabilitado sem OEM Code oficial. Fixtures cobrem 1, 4, 5 e 255 universos e rejeitam 256.

## MIDI

- Entradas enumeradas por `midir`.
- Aceitos: Control Change 0–119, Note On e Note Off.
- Note On com velocity 0 é Note Off.
- SysEx, realtime, transport e Channel Mode são ignorados.
- Silêncio não torna MIDI inválido enquanto a porta continuar conectada.
- Learn dura 15 s e exige confirmação explícita.

## Global Caché CC

- TCP, porta padrão 4998, framing por `CR`.
- Comandos internos permitidos: `getversion`, `getdevices`, `getstate`, `setstate`.
- Apenas módulos declarados como `RELAY` são elegíveis.
- IP2CC e GC-100 compatíveis usam a capacidade observada; o nome do modelo não autoriza portas.
- No IP2CC real validado, `getdevices` declarou `device,1,3 RELAY`; portanto os
  conectores são `1:1`, `1:2` e `1:3`. No GC-100-12/18, o módulo de relés costuma
  ser 3, mas a aplicação sempre obedece à resposta do equipamento.
- A confirmação de `setstate` aceita a resposta oficial `state,<conector>,<estado>`
  e o eco literal observado no IP2CC `setstate,<conector>,<estado>`. Conector e
  estado precisam coincidir exatamente; nenhuma linha genérica é tratada como sucesso.
- A sessão serializa solicitações, faz health check, backoff e bloqueia mappings se as capacidades mudarem.
- Não há terminal raw.
