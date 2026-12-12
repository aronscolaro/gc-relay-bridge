# Changelog

## 0.1.1 — 2026-07-24

- Corrigida a persistência no Windows ao atualizar `config.json` e `safety-state.json`.
- O backup agora é aberto com permissão de escrita antes da sincronização, evitando `Acesso negado (os error 5)`.
- Adicionada verificação para garantir que o arquivo temporário seja removido após a gravação atômica.
- Alterações comuns de configuração não tentam mais regravar a inicialização automática quando essa preferência não mudou.

## 0.1.0-dev — 2026-07-24

- Fundação Tauri 2/React/TypeScript/Rust com identidade NOVA XD.
- Motor Art-Net/MIDI com OR ternário, histerese, debounce, startup e failsafe.
- Cliente/sessão Global Caché CC com validação de capacidades e confirmação.
- Compatibilidade com o eco `setstate` observado no firmware IP2CC 710-1008-05.
- Monitores Art-Net 512 canais e MIDI Learn.
- Devices online editáveis, editor de saídas/regras e teste manual On/Off em Comissionamento.
- Configuração atômica, backup, import/export e SafetyState fail-closed.
- Dashboard em tempo real, diagnóstico ZIP, logs rotativos, instância única, bandeja e autostart.
- Simuladores e suíte automatizada sem hardware.
- IP2CC real validado nos três relés e Art-Net real validado até a atuação física.
