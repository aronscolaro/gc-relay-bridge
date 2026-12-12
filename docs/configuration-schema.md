# Schema de configuração

Versão inicial: `1`

O código de autoridade está em `src-tauri/src/config/mod.rs`. A configuração operacional e o estado mínimo de segurança são persistidos separadamente.

## AppConfig

```text
AppConfig
  schemaVersion = 1
  locale = "pt-BR"
  network
    selectedIpv4InterfaceId?
    artnetSourceAllowlist[]
  artnet
    bindPort = 6454
    acceptLegacyDirectedBroadcast = true
    displayUniverseOneBased = false
  midi
    preferredInputFingerprints[]
  devices[]
  outputs[]
  runtimePreferences
    autoArm = false
    startWithUser = false
    closeToTray = false
```

## GlobalCacheDeviceConfig

```text
id
name
host
port = 4998
enabled
discoveryUuid?
```

Invariantes:

- `(host normalizado, port)` é único;
- `discoveryUuid`, quando presente, é único;
- endpoint vazio ou porta zero é inválido;
- resolução de hostnames distintos para o mesmo IPv4/porta será validada também em runtime.

## RelayOutputConfig

```text
id
name
deviceId
module
port
enabled
signalLossPolicy = HOLD_LAST | OFF | ON
signalLossTimeoutMs = 5000
recoveryPolicy = RECONCILE_IMMEDIATELY | REQUIRE_MANUAL_REARM
minimumDwellMs
commissioned
rules[]
```

Existe no máximo uma saída por `(deviceId, module, port)`.

## Regras

O enum `RuleConfig` é serializado com tag `kind`:

- `art-net-level`
- `midi-cc-level`
- `midi-note-level`

Validações iniciais:

- canal Art-Net `1..512`;
- canal MIDI `1..16`;
- CC `0..119`;
- note `0..127`;
- `offThreshold < onThreshold`;
- Port-Address permanece valor bruto.

Campos de debounce, source policy e startup policy entram na Fase 1, junto do motor puro, antes de qualquer configuração ser persistida em produção.

## SafetyState

Arquivo separado:

```text
SafetyState
  schemaVersion = 1
  recoveryPendingOutputIds[]
```

Esse estado:

- não participa de export/import da configuração operacional;
- não é limpo por desarmar, rearmar, crash, restart, update ou auto-arm;
- exige acknowledgement explícito da saída ou remoção da saída em transação `DISARMED`;
- será gravado atomicamente antes de qualquer failsafe `RequireManualRearm`;
- deve falhar fechado se arquivo e backup estiverem corrompidos.

Nesta fase a estrutura e a semântica de latch estão testadas; o repositório atômico em disco entra antes da atuação real.
