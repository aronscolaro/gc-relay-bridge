# GC Relay Bridge

Aplicação desktop local para receber Art-Net ou MIDI e controlar exclusivamente relés CC de equipamentos Global Caché IP2CC e GC-100 compatíveis.

O desenvolvimento ocorre inicialmente no macOS. Windows 10/11 x64 é a plataforma principal de distribuição e usa build/empacotamento em runner Windows nativo. A trilha macOS é paralela e não bloqueia a release Windows.

## Recursos

- Cadastro de dispositivos, saídas e regras para eventos Art-Net e MIDI.
- Monitor Art-Net de 512 canais, MIDI Learn e painel de diagnóstico.
- Configuração local com importação, exportação e backup.
- Modos Desarmado, Comissionamento e Armado. A aplicação inicia em Desarmado.

O repositório distribui o código-fonte. Consulte o [guia do usuário](docs/user-guide.md) para configurar a interface de rede, o endereço do controlador e os relés.

## Pré-requisitos no Mac

- Node.js 22+
- pnpm 11+
- Rust stable com `rustfmt` e `clippy`
- Xcode Command Line Tools

## Desenvolvimento

```bash
pnpm install
pnpm dev
```

Para abrir o aplicativo Tauri no Mac:

```bash
pnpm tauri dev
```

## Verificações

```bash
pnpm check
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

Build frontend:

```bash
pnpm build
```

Build do aplicativo macOS sem assinatura:

```bash
pnpm tauri build --bundles app
```

O artefato macOS local é apenas de desenvolvimento enquanto assinatura, notarização e testes próprios estiverem pendentes.

## Windows

O instalador Windows deve ser gerado em Windows nativo:

```powershell
pnpm install --frozen-lockfile
pnpm check
cargo test --manifest-path src-tauri/Cargo.toml
pnpm tauri build --bundles nsis
```

`src-tauri/tauri.conf.json` configura instalação NSIS per-user e WebView2 offline. Um instalador sem Authenticode e sem teste em máquina Windows limpa não é artefato de produção.

## Estrutura

```text
src/                    interface React e bridge IPC
src-tauri/src/          núcleo Rust e comandos Tauri
src-tauri/src/config/   schema e validação
src-tauri/src/engine/   motor determinístico e coordenação de saídas
src-tauri/src/integrations/ adaptadores reais de protocolo
src-tauri/src/simulators/ fakes Art-Net, MIDI e Global Caché
public/brand/           derivados dos logos oficiais NOVA XD
docs/adr/               decisões arquiteturais
```

## Segurança operacional

- O renderer não abre sockets de controle.
- O núcleo Rust é a autoridade.
- A primeira execução é desarmada.
- Não existe terminal raw Global Caché.
- Nenhum circuito de rede elétrica deve ser chaveado diretamente.
