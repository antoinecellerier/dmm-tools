### dmm-cli's --help: what each command and option does.
###
### Generated from the doc comments in crates/dmm-cli/src/cli.rs by
### `UPDATE_L10N=1 cargo test -p dmm-cli cli_help_ftl`: edit those, not this
### file. The run names each ID whose English changed. When the meaning changed
### too, delete that message from every language's cli-help.ftl, so it shows in
### English until it is translated again.
###
### IDs follow the command tree: read.about is what the read command does,
### read--interval-ms.help what its --interval-ms option does. clap wraps each
### paragraph to the terminal's width: keep a paragraph on one line. Option
### names (--device), values (auto, mock) and command lines ('dmm-cli list')
### stay as they are. clap's own words around these texts (Usage:, Options:,
### [default: …], [possible values: …]) are in shared.ftl.

# dmm-cli
dmm-cli =
    .about = Ferramenta de linha de comando para multímetros digitais USB e Bluetooth
# dmm-cli --lang
dmm-cli--lang =
    .help = Idioma das mensagens e da ajuda, ou `system` para o idioma do sistema. Se omitido, usa `language` do arquivo de configurações (definido com 'dmm-cli config' ou pela opção Idioma do dmm-gui) e, em seguida, o idioma do sistema
# dmm-cli list
list =
    .about = Listar os cabos USB conectados e os adaptadores e multímetros Bluetooth ao alcance
# dmm-cli info
info =
    .about = Conectar e exibir as informações do dispositivo
# dmm-cli read
read =
    .about = Ler as medições continuamente
# dmm-cli read --interval-ms
read--interval-ms =
    .help = Manter no máximo uma leitura por intervalo, em milissegundos (0 = todas as leituras que o multímetro produz)
# dmm-cli read --format
# .value-… says what that value does, in --help's list of values.
read--format =
    .help = Formato de saída [padrão: text, ou o que a extensão de -o indicar]
    .value-replay = Os próprios quadros do multímetro, para reproduzir com --replay
# dmm-cli read --output
read--output =
    .help = Arquivo de saída (stdout se não especificado). Usada sem nome de arquivo, a opção gera um nome com o multímetro, o modo e a hora de início da execução
# dmm-cli read --marked-only
read--marked-only =
    .help = Incluir na saída só as leituras com marcador, vindo de um arquivo de --import ou --replay ou de um alarme de --alarm-high/-low. Se nenhuma leitura for marcada, nada é gravado
# dmm-cli read --count
read--count =
    .help = Número de leituras (0 = ilimitado: até Ctrl+C ou até o fim de um arquivo --replay)
# dmm-cli read --no-reconnect
read--no-reconnect =
    .help = Encerrar a execução se a conexão com o multímetro cair, em vez de reconectar
# dmm-cli read --integrate
read--integrate =
    .help = Exibir a integral acumulada no tempo (carga nos modos de corrente, V·s para tensão)
# dmm-cli read --scale
read--scale =
    .help = Multiplicar a leitura, tomada em unidades de base (V, A, Ω, …), por FACTOR. Para um alicate de 10 mV/A, use --scale 100; para uma ponta de prova 100:1, também --scale 100
# dmm-cli read --offset
read--offset =
    .help = Somar VALUE após o ajuste de escala (32 com --scale 1.8 converte °C em °F)
# dmm-cli read --unit
read--unit =
    .help = Rotular a leitura com ajuste de escala com esta unidade, em vez da unidade de base do multímetro. O número não é convertido: o prefixo vem de --scale; para ler em mA um alicate de 10 mV/A, use --scale 100000 --unit mA
# dmm-cli read --alarm-high
read--alarm-high =
    .help = Avisar quando a leitura ultrapassar VALUE, em unidades de base (V, A, Ω, …) ou, se a leitura tiver ajuste de escala, na unidade de --unit. Com uma unidade (4980mV, 10kohm), o alarme também passa a valer só para as leituras dessa grandeza; um prefixo sozinho (4.7k) apenas multiplica o valor
# dmm-cli read --alarm-low
read--alarm-low =
    .help = Avisar quando a leitura cair abaixo de VALUE, como em --alarm-high
# dmm-cli read --alarm-hysteresis
read--alarm-hysteresis =
    .help = Quanto uma leitura precisa voltar para dentro do limite antes que o mesmo limite dispare o alarme de novo: um valor na unidade dos limites, ou uma porcentagem do limite (`1%`) [padrão: algumas contagens do último dígito do multímetro]
# dmm-cli read --alarm-bell
read--alarm-bell =
    .help = Tocar o sinal sonoro do terminal a cada alarme
# dmm-cli read --replay
read--replay =
    .help = Reproduzir um arquivo gravado por --format replay em vez de abrir um multímetro; para no fim do arquivo
# dmm-cli read --import
read--import =
    .help = Ler, sem esperar, um arquivo exportado (CSV, JSON ou de reprodução) em vez de abrir um multímetro, para convertê-lo ou exibir o resumo
# dmm-cli command
command =
    .about = Enviar ao multímetro um comando equivalente a pressionar uma tecla. Execute sem argumentos para listar os comandos do dispositivo selecionado
# dmm-cli command <ACTION>
command--action =
    .help = Nome do comando (execute sem argumentos para ver os comandos disponíveis)
# dmm-cli get
get =
    .about = Listar as opções que as configurações do multímetro oferecem a partir do estado atual. Execute sem argumento para ver todas as configurações que oferecem opções
# dmm-cli get <SETTING>
get--setting =
    .help = Configuração a listar (omita para listar todas)
# dmm-cli get --format
get--format =
    .help = Formato de saída
# dmm-cli set
set =
    .about = Alterar uma das configurações do multímetro sem tocar nele. Execute sem valor para listar os valores que essa configuração aceita a partir do estado atual
# dmm-cli set <SETTING>
set--setting =
    .help = Configuração a alterar
# dmm-cli set <CHOICE>
set--choice =
    .help = Rótulo de um valor da listagem, ou um trecho que identifique um único rótulo (execute sem ele para vê-los)
# dmm-cli debug
debug =
    .about = Modo de despejo hexadecimal bruto para depuração do protocolo
# dmm-cli debug --count
debug--count =
    .help = Número de solicitações a enviar (0 = ilimitado)
# dmm-cli debug --interval-ms
debug--interval-ms =
    .help = Manter no máximo uma leitura por intervalo, em milissegundos (0 = todas as leituras)
# dmm-cli config
config =
    .about = Exibir ou alterar as configurações salvas, compartilhadas com o dmm-gui
# dmm-cli config show
config-show =
    .about = Exibir as configurações salvas e o local do arquivo
# dmm-cli config show --all
config-show--all =
    .help = Exibir também as configurações próprias do dmm-gui, tal como estão no arquivo
# dmm-cli config get
config-get =
    .about = Exibir apenas o valor salvo de uma configuração, para uso em scripts. Não exibe nada e termina com o código de saída 1 se a configuração não estiver salva, ou com o código 2 se o arquivo de configurações não puder ser lido
# dmm-cli config get <KEY>
config-get--key =
    .help = Configuração a exibir
# dmm-cli config set
config-set =
    .about = Salvar uma configuração. Feche o dmm-gui primeiro, pois ele sobrescreve o arquivo com sua própria cópia das configurações
# dmm-cli config set device_family
config-set-device_family =
    .about = Multímetro a abrir quando --device não for informado
# dmm-cli config set device_family <DEVICE>
config-set-device_family--device =
    .help = Identificador de dispositivo no formato aceito por --device, ou `auto` para detectar o multímetro conectado
# dmm-cli config set bluetooth
config-set-bluetooth =
    .about = Ativar ou desativar a procura de adaptadores e multímetros Bluetooth
# dmm-cli config set bluetooth <SEARCH>
config-set-bluetooth--search =
    .help = `on` para procurá-los, `off` para usar apenas cabos
# dmm-cli config set mock_mode
config-set-mock_mode =
    .about = Modo de medição em que o dispositivo simulado fica fixo
# dmm-cli config set mock_mode <MOCK_MODE>
config-set-mock_mode--mock-mode =
    .help = Modo simulado no formato aceito por --mock-mode
# dmm-cli config set language
config-set-language =
    .about = Idioma das mensagens e da ajuda
# dmm-cli config set language <LANG>
config-set-language--language =
    .help = Idioma no formato aceito por --lang, ou `system` para o idioma do sistema
# dmm-cli config set bluetooth_device
config-set-bluetooth_device =
    .about = Dispositivo Bluetooth a abrir em vez do primeiro encontrado pelo nome
# dmm-cli config set bluetooth_device <ADDRESS>
config-set-bluetooth_device--address =
    .help = Endereço do dispositivo, tal como aparece em `dmm-cli list`
# dmm-cli config unset
config-unset =
    .about = Remover uma configuração salva, para que volte ao valor padrão
# dmm-cli config unset <KEY>
config-unset--key =
    .help = Configuração a remover
# dmm-cli completions
completions =
    .about = Gerar o preenchimento automático do shell
# dmm-cli completions <SHELL>
completions--shell =
    .help = Shell de destino do preenchimento automático
# dmm-cli capture
capture =
    .about = Captura guiada do protocolo para relatórios de bugs e verificação
# dmm-cli capture --output
capture--output =
    .help = Arquivo de saída (padrão: capture-<device>.yaml)
# dmm-cli capture --steps
capture--steps =
    .help = Executar apenas etapas específicas (IDs separados por vírgula, por exemplo "dcmv,temp,duty")
# dmm-cli capture --unverified
capture--unverified =
    .help = Executar apenas as etapas ainda não confirmadas em um multímetro real, além das capturas adicionais
# dmm-cli capture --plan
capture--plan =
    .help = Executar as etapas de um arquivo de plano, disponível na issue do multímetro, em vez da lista própria do dispositivo
# dmm-cli capture --sniff
capture--sniff =
    .help = Não confiar em nada que o analisador diga: detectar as etapas pelas mudanças nos bytes brutos e confirmar cada uma
# dmm-cli capture --no-drive
capture--no-drive =
    .help = Não deixar o aplicativo ajustar faixas e indicadores por conta própria após cada etapa de modo
# dmm-cli capture --settle
capture--settle =
    .help = Esperar MS antes de amostrar cada etapa, para leituras que se estabilizam devagar
# dmm-cli capture --list-steps
capture--list-steps =
    .help = Listar todos os IDs de etapa disponíveis e sair
# dmm-cli capture --format
capture--format =
    .help = Como --list-steps exibe a lista (md é a lista de verificação da issue)
# dmm-cli capture --export-instructions
capture--export-instructions =
    .help = Gravar as instruções das etapas em FILE, para traduzir e usar com --instructions, e sair
# dmm-cli capture --instructions
capture--instructions =
    .help = Exibir em cada etapa as instruções lidas de FILE, traduzidas a partir do arquivo gravado por --export-instructions
