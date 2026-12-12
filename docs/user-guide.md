# Guia do usuário

## Primeiro uso

1. Abra o aplicativo. Confirme `DESARMADO` no topo.
2. Em **Global Caché**, informe nome, IP/hostname e porta 4998.
3. Use **Testar conexão e capacidades**. Esse teste é somente leitura.
4. Adicione o equipamento à configuração.
5. Um equipamento já cadastrado aparece com estado Online/Offline, firmware e
   relés detectados. Use **Editar** para trocar nome, IP, porta ou habilitação;
   teste novamente antes de salvar.
6. Em **Configurações**, escolha a interface IPv4 Art-Net e salve.
7. Em **Saídas e regras**, escolha dispositivo e um relé validado, configure segurança e adicione regras.
8. Use **Editar** em uma saída existente para mudar o relé ou qualquer trigger
   sem criar uma cópia. O ID da saída e os IDs das regras são preservados.
9. Marque a saída como comissionada somente após revisão.
10. Observe valores em **Art-Net** ou **MIDI** antes de armar.

## Regras

- Art-Net usa Port-Address bruto, canal 1–512, thresholds On/Off, debounce e Auto Lock ou HTP.
- MIDI CC usa porta, canal 1–16, CC 0–119 e thresholds.
- MIDI Note usa porta, canal 1–16 e nota 0–127.
- Várias regras da mesma saída são combinadas por OR.
- `Aguardar primeiro evento` é o padrão seguro.

## Modos

- **Desarmado:** monitora e calcula, nunca envia comando físico.
- **Comissionamento:** permite **Testar On/Off** após confirmação explícita;
  automação permanece suspensa.
- **Armado:** permite automação somente de saídas comissionadas e validadas.
- A transição entre Comissionamento e Armado sempre passa por Desarmado.

## Diagnóstico e backup

- **Configurações** exporta/importa JSON. Importação só é aplicada em Desarmado.
- **Diagnóstico** mostra saúde e gera um ZIP. O SafetyState nunca é exportado.
- Logs ficam na pasta de dados exibida na tela.

## Limites da versão de desenvolvimento

- Descoberta AMXB está implementada no núcleo, mas o fluxo visual de descoberta ainda não foi liberado.
- Valide a identificação e os relés de cada controlador antes de comissionar.
- Não use relés diretamente em circuitos de rede elétrica; use somente carga segura/baixa tensão durante ensaios.
