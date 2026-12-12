# Release e distribuição

## Windows x64 — entrega principal

O instalador NSIS é per-user e inclui WebView2 offline. Deve ser gerado em runner Windows nativo:

```powershell
pnpm install --frozen-lockfile
pnpm check
cargo test --manifest-path src-tauri/Cargo.toml
pnpm tauri build --bundles nsis
```

Antes de chamar o artefato de produção:

- aprovar instalação/desinstalação em Windows limpo e offline;
- validar firewall em rede privada;
- executar soak;
- assinar com Authenticode e timestamp;
- publicar SHA-256;
- concluir hardware e OEM Code Art-Net.

## macOS

O `.app` debug arm64 é apenas evidência de desenvolvimento. Suporte público exige arquiteturas declaradas, Developer ID, Hardened Runtime, notarização, staple e Gatekeeper.

## Segurança da saída

Sair não envia Off. Se Armado, o menu Sair recusa o encerramento e traz a janela para frente. Fechar pode ocultar para bandeja conforme preferência; o motor continua no processo.
