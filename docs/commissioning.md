# Guia de comissionamento

## Preparação

- Use PC/Mac e Global Caché na mesma LAN.
- No Windows, marque a rede como privada e permita o aplicativo no firewall somente para redes privadas.
- Feche iHelp/iTest no primeiro ensaio do GC-100.
- Use multímetro ou carga de baixa tensão. Não conecte rede elétrica.

## Global Caché

1. Mantenha o sistema Desarmado.
2. Teste endpoint e registre versão, `getdevices` e módulos RELAY.
3. Compare módulo/porta configurados com as capacidades reais. No IP2CC
   validado os relés são `1:1`–`1:3`; no GC-100 o endereço pode ser diferente.
4. Entre em Comissionamento.
5. No Dashboard, use **Testar On** e **Testar Off** em um relé por vez, após a
   advertência elétrica e a confirmação.
6. Valide On/Off eletricamente, reconexão e comportamento após reboot.

Para repetir somente a inspeção segura pelo cliente do projeto:

```sh
cd src-tauri
cargo run --example inspect_global_cache -- <IP> 4998
```

Esse diagnóstico envia apenas `getversion`, `getdevices` e `getstate`; ele não
envia `setstate`.

## Art-Net

1. Selecione a NIC correta.
2. Prefira unicast para o computador.
3. Confirme Port-Address e canais 1 e 512 no monitor.
4. Cruze 127/128 e verifique desejado sem armar.
5. Pare a transmissão e confirme stale/política.
6. Arme somente após todas as saídas estarem corretas.

## MIDI

1. Conecte a porta.
2. Inicie Learn e mova/pressione exatamente um controle.
3. Confirme o candidato; o evento de captura não deve atuar.
4. Teste CC 0/127, Note On, Note Off e velocity zero.
5. Remova/reconecte USB e confirme identificação da porta.

## Evidência

Registre firmware, latências e resultados dos ensaios no seu relatório de comissionamento.
