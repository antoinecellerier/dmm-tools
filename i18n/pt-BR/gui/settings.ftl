### The settings panel, which the ⚙ button at the top bar's right end opens
### under the bar (assets/gui-settings.webp): rows of checkboxes and of
### chips, each row led by its caption, in groups a rule apart. The colour
### and theme rows have a file of their own.
###
### Rows wrap on a narrow window, so keep the chips short. Text in parentheses
### starting with -- names a command-line option, kept as it is, that set the
### row for this session only.

## The meter: which one, how the mock runs, and how a connection is made.

# The Device row's caption; .a11y names its dropdown for a screen reader.
settings-device = Dispositivo:
    .a11y = Dispositivo
# The Device dropdown, and its first entry, when no particular meter is
# picked: each kind of meter is tried in turn.
settings-auto-detect = Detecção automática
# The Device dropdown while --device picked the meter for this session.
# $name is the meter, e.g. UNI-T UT61E+, or Auto-detect.
settings-device-pinned = { $name } (--device)
# Beside the greyed Device dropdown while a recording is played back:
# --replay is the command-line option that opened it.
settings-device-replay = (reinicie sem --replay para escolher um multímetro)
# Beside the greyed Device dropdown while the session runs on a simulated
# clock, set by command-line options for testing.
settings-device-clock = (reinicie sem as opções de relógio para escolher um multímetro)

## The Bluetooth device row: which Bluetooth adapter or meter is opened.

# The row's caption; .a11y names its dropdown for a screen reader.
# .hover-chosen is the hover while a device is chosen; $address is its
# Bluetooth address, e.g. 12:34:56:78:9A:BC.
settings-bluetooth-device = Dispositivo Bluetooth:
    .a11y = Dispositivo Bluetooth
    .hover = Adaptador ou multímetro Bluetooth a abrir
    .hover-chosen = Adaptador ou multímetro Bluetooth a abrir, no endereço { $address }
# A device in the open list, and under a "no meter found" notice, when
# another in range has the same name. $name is its name, e.g. UT-D07B;
# $address its Bluetooth address.
settings-bluetooth-device-entry = { $name } ({ $address })
# The dropdown and its first entry while no device is chosen: the first one
# in range whose name the meter is known by is opened.
settings-bluetooth-device-auto = Auto (procura pelo nome)
# In the open list, while it looks for devices in range.
settings-bluetooth-device-scanning = Procurando…
# In the open list, when the scan heard no device; one that gives no name
# is never listed.
settings-bluetooth-device-none = Nenhum dispositivo detectado ao alcance
# Beside the greyed dropdown while --adapter, a command-line option, names
# the device this session opens.
settings-bluetooth-device-adapter = (reinicie sem --adapter para escolher um dispositivo)
# Beside the greyed dropdown while the meter picked on the Device row is one
# that only connects through a USB cable.
settings-bluetooth-device-no-link = (o multímetro escolhido em Dispositivo não se conecta via Bluetooth)
# Beside the greyed dropdown while Bluetooth is not searched. $setting is
# that checkbox's label, e.g. Look for Bluetooth devices.
settings-bluetooth-device-off = (marque “{ $setting }” para escolher um dispositivo)

## The open Device dropdown: Auto-detect, then every meter under its brand.

# An entry's hover and screen-reader name. $name is the meter, e.g. UNI-T
# UT61E+; $tag how far its support is verified, e.g. partly verified.
settings-device-entry = { $name } ({ $tag })

## The Mock mode row, shown while a simulated meter is picked. Its other
## chips are the simulated modes' names, kept as they are.

# The first chip: the simulated meter steps through every mode. $pinned is
# yes when --mock-mode picked it for this session, no otherwise.
settings-mock-auto =
    { $pinned ->
        [yes] Auto (em ciclo) (--mock-mode)
       *[no] Auto (em ciclo)
    }
    .hover = Percorrer todos os modos simulados
# The chip for the mode --mock-mode picked for this session. $mode is its
# name, e.g. dcv.
settings-mock-mode-pinned = { $mode } (--mock-mode)
settings-mock-mode = Modo simulado:

## How a connection is made: checkboxes on one row.

settings-auto-connect = Conectar ao iniciar
    .hover = Conectar ao multímetro quando o aplicativo iniciar
# Asking the meter its name makes it beep.
settings-device-name = Mostrar o nome do dispositivo ao conectar (com bip)
    .hover = Consultar o nome do multímetro depois de conectar
# The Bluetooth checkbox while --no-bluetooth switched the search off for
# this session. $setting is the checkbox's own label, e.g. Look for
# Bluetooth devices.
settings-bluetooth-pinned = { $setting } (--no-bluetooth)
settings-bluetooth =
    .hover = Procurar um adaptador ou multímetro Bluetooth ao alcance quando nenhum cabo USB responder. Vale a partir da próxima conexão.

## What is kept of the readings.

settings-sample-interval = Intervalo de amostragem:
# The first Sample interval chip; the others are durations, e.g. 300ms or 2s.
settings-interval-every-reading = Todas as leituras
    .hover = Manter todas as leituras que o multímetro envia, no ritmo dele
# The other Sample interval chips' hover. $unit is second for exactly one
# second, seconds for a whole number of seconds and ms otherwise; $n is how
# many seconds or milliseconds. s and ms are unit symbols.
settings-interval-chip =
    .hover =
        { $unit ->
            [second] No máximo uma leitura por segundo: a mais próxima de cada marca de tempo
            [seconds] No máximo uma leitura a cada { $n } s: a mais próxima de cada marca de tempo
           *[ms] No máximo uma leitura a cada { $n } ms: a mais próxima de cada marca de tempo
        }

settings-buffer-size = Tamanho do buffer:
# A Buffer size chip's hover; the chips are sample counts written short,
# e.g. 500K. $count is the chip's number of samples and $samples the same
# number written short. $memory is what they take, e.g. ≈194 MB, and $span
# how long they last, e.g. 14 h. $pace is every-reading when the Sample
# interval keeps every reading, whose pace the estimate can't know, and
# interval otherwise.
settings-buffer-size-chip =
    .hover =
        { $pace ->
            [every-reading]
                { $count ->
                    [one] Manter até { $samples } amostra no gráfico e para exportação: { $memory }, cerca de { $span } a 10 leituras por segundo. Se houver também uma gravação parada, ela pode ocupar a mesma quantidade de memória
                   *[other] Manter até { $samples } amostras no gráfico e para exportação: { $memory }, cerca de { $span } a 10 leituras por segundo. Se houver também uma gravação parada, ela pode ocupar a mesma quantidade de memória
                }
           *[interval]
                { $count ->
                    [one] Manter até { $samples } amostra no gráfico e para exportação: { $memory }, cerca de { $span } com o intervalo de amostragem atual. Se houver também uma gravação parada, ela pode ocupar a mesma quantidade de memória
                   *[other] Manter até { $samples } amostras no gráfico e para exportação: { $memory }, cerca de { $span } com o intervalo de amostragem atual. Se houver também uma gravação parada, ela pode ocupar a mesma quantidade de memória
                }
        }
# After the Buffer size chips: what the picked size costs. $memory is the
# memory it takes, e.g. ≈194 MB; $span how long it lasts, e.g. 14 h.
settings-buffer-cost = ({ $memory }, cerca de { $span })

## The Layout section: the window has one, two or three columns by its
## width, and each number of columns has a layout of its own, a list of the
## panels by column. A panel's row has an up and a down arrow, which move
## it, and a checkbox with its name, which shows or hides it.

# The section's heading, which opens it.
layout-heading = Layout
# After the heading while the section is closed. $count is how many
# columns the window has now, 1 to 3; $panels lists the panels shown, a
# " | " between columns, e.g. Reading · Statistics | Graph · Recording.
layout-heading-caption =
    { $count ->
        [one] { $count } coluna na largura atual: { $panels }
       *[other] { $count } colunas na largura atual: { $panels }
    }
# Under the three layouts' tabs. $window is the window's width, $two and
# $three the widths from which it has two and three columns, all in
# points, e.g. 812.
layout-widths = Esta janela tem { $window } pt de largura: são 2 colunas a partir de { $two } pt e 3 a partir de { $three } pt.
# A layout's tab, which shows its panels. $count is its number of
# columns, 1 to 3.
layout-columns =
    { $count ->
        [one] { $count } coluna
       *[other] { $count } colunas
    }
# What a screen reader says of the tab of the layout the window is drawn
# with now, which shows a dot after its name. $count as in layout-columns.
layout-columns-in-use =
    { $count ->
        [one] { $count } coluna, em uso
       *[other] { $count } colunas, em uso
    }
# The hover of that tab.
layout-in-use =
    .hover = Layout usado na largura atual da janela
# Over a column's panels in a layout of two or three columns. $number
# counts from the left, from 1.
layout-column = Coluna { $number }
# Under the heading of a column no panel is in. An arrow on a
# neighbouring column's panel moves it here.
layout-column-empty = Vazia
# The reading panel's name, and the hover of its checkbox, which is ticked
# and cannot be changed.
layout-reading = Leitura
    .hover = A leitura é sempre exibida
settings-graph = Gráfico
    .hover = Mostrar o gráfico contínuo das leituras ao longo do tempo
# σ is the standard deviation, as the Statistics panel writes it.
settings-statistics = Estatísticas
    .hover = Mostrar Mín. / Máx. / Média / σ / integral
settings-recording = Gravação
    .hover = Mostrar os controles de gravação e a lista de amostras
# $fields is hidden for the Specifications panel's name in a layout's
# list, shown for the caption of the row of checkboxes for its fields,
# which follow it.
settings-specs =
    { $fields ->
        [shown] Especificações:
       *[hidden] Especificações
    }
    .hover = Mostrar a precisão e a resolução do modo atual
# The six-dot handle at the end of a panel's row: dragged to move the
# panel, or moved by the arrow keys while it has the focus. What a screen
# reader says of it names the panel and its place: $panel is the panel's
# name, e.g. Statistics, $column counts the columns from the left, $row
# the panels down the column and $rows is how many the column holds.
layout-move =
    .hover = Arraste para mover ou use as teclas de seta
    .a11y = Mover o painel { $panel } com as teclas de seta: coluna { $column }, linha { $row } de { $rows }
# The sizes on the Reading row, 100% to 300%: how large the reading is
# drawn in this layout. $pct is the size in percent, e.g. 150.
layout-reading-size =
    .hover = Tamanho da leitura, limitado pela largura da coluna
    .a11y = Tamanho da leitura: { $pct }%
# What a screen reader says after a panel is moved. $panel, $column, $row
# and $rows as in layout-move.
layout-moved = { $panel }: coluna { $column }, linha { $row } de { $rows }
# Under a layout that shows neither the graph nor the recording.
layout-big-meter = Sem o gráfico nem a gravação, a leitura ocupa a janela, com as especificações e as estatísticas abaixo dela.
# Before three buttons, 1, 2 and 3: how many columns a window as wide as
# this one has. $count is the button's number.
layout-use-here = Colunas nesta largura:
    .hover =
        { $count ->
            [one] { $count } coluna quando a janela tem esta largura
           *[other] { $count } colunas quando a janela tem esta largura
        }
# At the foot of the section.
layout-reset = Redefinir layouts
    .hover = Restaurar os painéis, as colunas e as larguras padrão
layout-reset-toast = Layouts redefinidos

## What the Specifications panel shows: a row of checkboxes after the
## Layout section.

# The Specifications fields, as that panel names them.
settings-specs-resolution = Resolução
    .hover = Mostrar a resolução nas especificações
settings-specs-accuracy = Precisão
    .hover = Mostrar a precisão nas especificações
# Input Z is the input impedance.
settings-specs-input-z = Z de entrada
    .hover = Mostrar a impedância de entrada no painel Especificações, quando expandido
settings-specs-notes = Notas
    .hover = Mostrar as notas do manual no painel Especificações, quando expandido

## The window.

# The Language row's caption, shown once the app speaks more than one
# language. In every language but English, keep the English word in
# parentheses after yours, e.g. Langue (Language):, so someone who can't
# read the window can still find the row. .a11y names its dropdown for a
# screen reader, in your word alone.
settings-language = Idioma (Language):
    .a11y = Idioma
    .hover = O idioma da interface
# The dropdown's first entry: the window speaks the system's language.
# $language is the language that is, by its name in itself, e.g. Français
# or 简体中文. The other entries are each language's name in itself, kept
# as they are.
settings-language-system = Sistema ({ $language })
    .hover = Seguir o idioma do sistema
# Weak text after your language's name in the dropdown while no native
# speaker has reviewed it yet. Shown only next to your own language's name,
# whatever language the window speaks, so its speakers can read it: e.g.
# Português (Brasil)  tradução automática.
settings-language-machine-translated = tradução automática
# A screen reader's name for that entry, also in your language whatever the
# window speaks. $language is your language's name in itself, e.g.
# Português (Brasil).
settings-language-machine-translated-entry = { $language }, tradução automática
# The weak line under the Language row while such a language is spoken,
# then a link that opens the translators' guide on GitHub in the web
# browser; ↗ marks a link.
settings-language-unreviewed = Tradução automática, ainda não revisada.
settings-language-review-link = Ajudar a revisar ↗
    .hover = Abrir o guia para tradutores no GitHub
# A toast when Chinese is picked and the computer has no font for it. It
# is always shown in English, which the app's own fonts draw: no need to
# translate it.
settings-language-no-chinese-font = No font for Chinese characters was found. Install a Simplified Chinese font, such as Noto Sans CJK SC, then restart dmm-gui.
# The same toast when Japanese is picked. Always shown in English too: no
# need to translate it.
settings-language-no-japanese-font = No font for Japanese characters was found. Install a Japanese font, such as Noto Sans CJK JP, then restart dmm-gui.

# The Zoom chips are percentages, e.g. 150%.
settings-zoom = Zoom:
# A Zoom chip's hover. $level is its scale in percent, e.g. 150; $step the
# keys that step the zoom.
settings-zoom-chip =
    .hover = Exibir a interface em { $level }% ({ $step } para mudar passo a passo)
# The 100% chip's hover. $reset is the keys that go back to 100%, $step
# those that step the zoom.
settings-zoom-reset-chip =
    .hover = Exibir a interface em 100% ({ $reset }, ou { $step } para mudar passo a passo)
# How roomy the buttons are, after Firefox's Density setting: Compact fits
# more on screen, Touch makes every button a finger-sized target. Neither
# changes the text size, which is Zoom's.
settings-density = Densidade:
    .hover = Compacta mostra mais conteúdo na tela, e Toque deixa os botões maiores para usar com o dedo
settings-density-compact = Compacta
settings-density-touch = Toque
# On Android only, in place of the two checkboxes below: hides the bars
# Android draws at the screen's edges, with the clock and the navigation
# buttons.
settings-full-screen = Tela inteira
    .hover = Ocultar as barras de status e de navegação; deslize a partir da borda da tela para mostrá-las
# Window decorations are the title bar and border.
settings-hide-decorations = Ocultar a moldura da janela
    .hover = Janela sem moldura
# On Wayland the checkbox is greyed: .wayland is its hover there, and
# settings-always-on-top-wayland the note beside it. Keep both the same as
# shortcuts-always-on-top-toast, which Ctrl+T shows there.
settings-always-on-top = Sempre visível
    .hover = Manter a janela acima das outras janelas da área de trabalho
    .wayland = Não disponível no Wayland: clique com o botão direito na barra de título para manter a janela acima das outras
# The note after the greyed checkbox on Wayland, in small grey text.
settings-always-on-top-wayland = (Não disponível no Wayland: clique com o botão direito na barra de título para manter a janela acima das outras)
# The row that opens the keyboard shortcut editor, the shortcut help's
# Customize… view. Not shown on Android. .a11y names its button for a
# screen reader, which hears it without the caption.
settings-shortcuts = Atalhos:
settings-shortcuts-customize = Personalizar…
    .hover = Definir qual tecla faz o quê
    .a11y = Personalizar os atalhos de teclado

## The update check, in builds downloaded from GitHub.

settings-check-updates = Verificar novas versões
    .hover = Uma vez por dia, consultar o GitHub para saber se há uma versão mais recente. O GitHub vê seu endereço IP; nenhuma informação sobre o multímetro é enviada.
# The link the top bar shows when a newer release is out; ↗ marks a link.
# $version is the release, e.g. v0.10.0.
settings-update-release = { $version } disponível ↗
# The same for a newer nightly build, which has no version number.
settings-update-dev = Nova versão dev ↗
# Its shorter form, when the top bar is short of room.
settings-update-dev-short = Atualizar ↗

## How a screen reader hears the reading change.

# A screen reader speaks the reading each time it changes; this row sets how
# often at most. Its chips are durations like the Sample interval row's,
# Every reading taking that row's first chip's label, then Never.
settings-announce = Anúncios do leitor de tela:
settings-announce-every-reading =
    .hover = Anunciar cada nova leitura. O leitor de tela pode cortar a própria fala quando as leituras chegam mais rápido do que ele consegue lê-las.
# The duration chips' hover. $n is a whole number of seconds.
settings-announce-chip =
    .hover =
        { $n ->
            [one] Anunciar a leitura no máximo uma vez por segundo. Mudanças de modo são anunciadas imediatamente.
           *[other] Anunciar a leitura no máximo uma vez a cada { $n } segundos. Mudanças de modo são anunciadas imediatamente.
        }
settings-announce-never = Nunca
    .hover = Não anunciar as leituras quando elas mudam. A perda de conexão continua sendo anunciada.
# A checkbox at the end of the same row, or under it when the row wraps.
# Focus is keyboard focus, or where the screen reader's cursor is.
settings-announce-focused = Somente enquanto a leitura tiver o foco
    .hover = Anunciar a leitura somente enquanto o leitor de tela estiver nela, no ritmo escolhido. A tecla Tab leva até ela.

## How the graph's lines look, the last row.

settings-graph-lines = Linhas do gráfico:
# Sub-value lines are the extra traces a meter that shows several values
# at once draws beside the main one.
settings-graph-lines-patterned = Tracejadas
    .hover = Linhas dos valores secundários tracejadas e pontilhadas, distinguíveis sem cor
settings-graph-lines-solid = Contínuas
    .hover = Linhas contínuas, distinguidas pela cor e pela legenda

## A toast at launch, when the settings file was there but could not be
## loaded: the window opens with the default settings.

# The file could not be understood, so a copy of it was kept before it is
# written over. $path is the copy's full path, e.g.
# /home/ana/.config/dmm-tools/settings.json.bad.
settings-load-failed-kept = Não foi possível ler o arquivo de configurações, então o aplicativo está usando os valores padrão. Uma cópia do arquivo foi salva como { $path }.
# The file could not be opened at all. $path is its full path, e.g.
# /home/ana/.config/dmm-tools/settings.json.
settings-load-failed = Não foi possível ler o arquivo de configurações { $path }, então o aplicativo está usando os valores padrão.
