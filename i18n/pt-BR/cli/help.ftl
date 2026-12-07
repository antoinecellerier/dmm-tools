### The parts of dmm-cli's --help built as it runs: the first line of the
### help of --device, which goes on with a list made from the meters, and
### the notes after the options. What each command and option
### does is in cli-help.ftl.
###
### Words in --flag form, setting names (device_family, mock_mode) and
### environment variables (RUST_LOG, LANG) are typed by the user and stay as
### they are. Command lines, file paths and values arrive as variables.

## --device's help: what -h shows, and the first line of what --help
## shows, before the list of devices.

# $path is where the settings file is on this computer, e.g.
# /home/me/.config/dmm-tools/settings.json; completion scripts get the
# words "the settings file" instead.
help-device = Dispositivo a conectar [auto, ut61eplus, ut8803, ut171, ut181a, mock, ...]. Se omitido, usa `device_family` de { $path } (definido com 'dmm-cli config' ou pelo dmm-gui) e, em seguida, `auto`, que detecta o multímetro conectado
# Before the list of devices.
help-device-intro = Dispositivo a conectar.

## 'dmm-cli config set device_family --help' and 'config set mock_mode
## --help': the line before the list of devices, and before the list of mock
## modes. --device and --mock-mode are command-line options, kept as they
## are.

help-config-device-intro = Identificador de dispositivo no formato aceito por --device, ou `auto` para detectar o multímetro conectado.
help-config-mock-mode-intro = Modo simulado no formato aceito por --mock-mode.

## After the options of dmm-cli -h.

help-see-long-help = Execute com --help para ver a lista completa de dispositivos compatíveis e o caminho do arquivo de configurações compartilhado.
# $setting is NO_COLOR=1.
help-no-color = Defina { $setting } para desativar a saída colorida.

## After the options of dmm-cli --help: two sections, each a heading in
## capitals and indented lines. clap doesn't wrap these lines: keep them
## short.

help-configuration = CONFIGURAÇÃO:
# The settings file's path follows on the next line.
help-settings-file = Arquivo de configurações (compartilhado com o dmm-gui):
# Where --device comes from when the command line doesn't give it: three
# numbered lines in order.
help-device-precedence = Precedência de --device:
help-precedence-flag = Opção de linha de comando
help-precedence-settings = device_family do arquivo de configurações acima
help-precedence-auto = auto: detectar o multímetro conectado
help-environment = AMBIENTE:
# Beside RUST_LOG; each line of the message is a line of the help. $filter
# is the filter that shows everything the library sends and receives.
help-env-rust-log =
    Filtro de log. Sem ele, são exibidos os avisos de dmm_lib e todos os erros.
    Use `{ $filter }` para depurar a comunicação byte a byte.
# Beside NO_COLOR.
help-env-no-color = Defina como 1 para desativar as cores no terminal.
# Beside LANGUAGE; each line of the message is a line of the help. The
# variable names stay as they are. On macOS and Windows the system's
# language applies instead.
help-env-language =
    Idioma das mensagens e da ajuda no Linux, lido pelo gettext nesta ordem:
    LANGUAGE, depois LC_ALL, LC_MESSAGES, LANG. Os ambientes de desktop do
    Debian e do Ubuntu definem LANGUAGE, que tem prioridade sobre LANG.
# Beside LC_ALL; each line of the message is a line of the help. C and
# POSIX are the locale names that mean English, on every system.
help-env-lc-all =
    C ou POSIX na primeira variável definida entre LC_ALL, LC_MESSAGES e LANG
    significa inglês, seja qual for o valor de LANGUAGE.

## After the options of dmm-cli completions --help. The command line for
## each shell follows.

help-completions-install = Instale o preenchimento automático para o seu shell:
