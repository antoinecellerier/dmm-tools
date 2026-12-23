### The shortcuts and gestures help, a dialog opened with ? or F1 or the ?
### button in the top bar (no screenshot in the docs): a title row, then
### four tables (General, Graph navigation (keys), Graph overlays (keys),
### Graph (mouse and touch)) and a note.
###
### Each table row has two columns: the keys or the gesture on the
### left, in a monospace font, and what they do on the right. The key
### column is written by the app as this computer spells the keys, e.g.
### Ctrl+O or ⌘O, and is not translated; these messages are the right-hand
### column, which wraps when the dialog is narrow. Then the message shown
### when Ctrl+T can't keep the window on top.

## The title row.

# The dialog's title.
shortcuts-title = Atalhos e gestos
# The × button at the right end of the title row, which closes the dialog:
# its name for a screen reader.
shortcuts-close =
    .a11y = Fechar os atalhos de teclado

# The button left of the ×, which swaps the tables for the editor below,
# where the keys are changed. Not shown on a phone.
shortcuts-customize = Personalizar…
    .hover = Definir qual tecla faz o quê

## The editor, in the same dialog once Customize… is clicked (no screenshot
## in the docs): a title row, one line of instruction, then a list of the
## actions in groups (General, Graph, Meter buttons). Each row is an action's
## name, as the tables above call it, then one small button per key it has,
## a + button that adds a key, and a ↺ button that puts the default keys
## back, shown only on a row that was changed. A key can be a "global key":
## one the system sends to the app while the user is working in another
## app's window; the others work only while this window has the focus. Under the list, a note and
## the Reset all button. $action is always the row's name, e.g. "Toggle
## recording", and $key a key as the tables write it, e.g. Ctrl+R or F13.

# The dialog's title while the editor shows.
shortcuts-edit-title = Personalizar atalhos
# The button that returns to the tables.
shortcuts-edit-done = Concluído
    .hover = Voltar à lista de atalhos
# Under the title: what the pointer does. × and + are the small buttons
# beside each key and after an action's keys; write them as they are.
shortcuts-edit-intro = Clique em uma tecla para alterá-la, em × para removê-la e em + para adicionar outra.
# The second and third groups' headings: the keys that move the graph's
# view, then the keys that show or hide what is drawn over its line.
shortcuts-edit-graph-navigation = Navegação no gráfico
shortcuts-edit-graph-overlays = Sobreposições no gráfico
# Rows the tables above fold into one ("Shorter / longer time window",
# "Scroll view") or leave out (the key that opens this dialog).
shortcuts-edit-help = Abrir atalhos e gestos
shortcuts-edit-graph-shorter = Janela de tempo mais curta
shortcuts-edit-graph-longer = Janela de tempo mais longa
shortcuts-edit-graph-back = Rolar o gráfico para trás
shortcuts-edit-graph-forward = Rolar o gráfico para a frente
# One of an action's keys, a small button showing $key: what a screen
# reader says for it. Enter, Delete and Backspace are key names.
shortcuts-edit-key =
    .a11y = { $action }: { $key }. Pressione Enter para alterar, Delete ou Backspace para remover
    .hover = Clique e, em seguida, pressione a nova tecla. Delete ou Backspace remove esta tecla.
# The × joined to the right of each key's button: a click takes that key
# from the action.
shortcuts-edit-remove =
    .a11y = { $action }: remover { $key }
    .hover = Remover esta tecla
# The + button at the end of an action's keys.
shortcuts-edit-add =
    .a11y = { $action }: adicionar uma tecla
    .hover = Adicionar outra tecla para esta ação
# The menu the + button opens on a system that has global keys: its two
# choices, with the hover of each. After either, the row waits for the key.
shortcuts-edit-add-key = Adicionar uma tecla
    .hover = Uma tecla que funciona com esta janela em foco
shortcuts-edit-add-global = Adicionar uma tecla global…
    .hover = Uma tecla que funciona mesmo com outro aplicativo em foco
# The second choice's hover on a desktop that picks global keys itself
# (Wayland): the row waits for nothing, the desktop shows a dialog of its
# own in which the user chooses the key.
shortcuts-edit-add-desktop =
    .hover = Uma tecla que funciona mesmo com outro aplicativo em foco. O ambiente de desktop pergunta qual tecla usar.
# A key's button, as shortcuts-edit-key, for a global key, which shows a
# small globe before $key.
shortcuts-edit-global-key =
    .a11y = { $action }: { $key }, funciona mesmo com outro aplicativo em foco. Pressione Enter para alterar, Delete ou Backspace para remover
    .hover = Funciona mesmo com outro aplicativo em foco. Clique e, em seguida, pressione a nova tecla. Delete ou Backspace remove esta tecla.
# The same for a global key the desktop picked (Wayland): $key is that key,
# e.g. Super+Shift+E, or in the desktop's own words where the app can't read
# them, or shortcuts-key-desktop until it has said. The
# app cannot change this key itself; a click opens the desktop's own
# settings for the app's shortcuts.
shortcuts-edit-desktop-key =
    .a11y = { $action }: { $key }, funciona mesmo com outro aplicativo em foco. Pressione Enter para alterar a tecla nas configurações de atalhos de teclado do sistema, Delete ou Backspace para remover
    .hover = Funciona mesmo com outro aplicativo em foco. Clique para alterar a tecla nas configurações de atalhos de teclado do sistema. Delete ou Backspace remove esta tecla.
# The same on a desktop that has no such settings to open, or for a key the
# desktop has not assigned: a click makes the desktop show its dialog again.
shortcuts-edit-desktop-key-ask =
    .a11y = { $action }: { $key }, funciona mesmo com outro aplicativo em foco. Pressione Enter para que o ambiente de desktop volte a perguntar qual tecla usar, Delete ou Backspace para remover
    .hover = Funciona mesmo com outro aplicativo em foco. Clique para que o ambiente de desktop volte a perguntar qual tecla usar. Delete ou Backspace remove esta tecla.
# The ↺ button at the end of a changed row.
shortcuts-edit-reset =
    .a11y = { $action }: redefinir para as teclas padrão
    .hover = Restaurar as teclas padrão desta ação
# What a key's button, or the +, reads while the editor waits for the key
# to use. Keep it short: it is a button's caption.
shortcuts-edit-press = Pressione uma tecla…
    .a11y = { $action }: pressione a tecla que deseja usar, Esc cancela
# Under the row while it waits. A mouse's side buttons are the two under
# the thumb. Esc is a key name.
shortcuts-edit-capture = Pressione a tecla ou o botão lateral do mouse que deseja usar. Esc cancela. Se nada acontecer, é porque o sistema reserva essa tecla para si.
# The same while the row waits for a global key.
shortcuts-edit-capture-global = Pressione a tecla que deve funcionar mesmo com outro aplicativo em foco. Esc cancela. Se nada acontecer, é porque o sistema reserva essa tecla para si.
# Under the row, when the key pressed can't be anyone's shortcut. $key is
# the key pressed. Tab and Enter are key names.
shortcuts-edit-refused-tab = { $key } move o foco entre os controles e não pode ser um atalho.
shortcuts-edit-refused-enter = { $key } aciona o controle que está em foco e não pode ser um atalho.
# Copy, paste, undo and the like.
shortcuts-edit-refused-text = { $key } edita o texto de um campo e não pode ser um atalho.
shortcuts-edit-refused-zoom = { $key } controla o zoom e não pode receber outra função.
shortcuts-edit-refused-close = { $key } fecha esta caixa de diálogo ou a janela e não pode receber outra função.
shortcuts-edit-refused-quit = { $key } encerra o aplicativo e não pode receber outra função.
shortcuts-edit-refused-minimize = { $key } minimiza a janela e não pode receber outra função.
# A side button of the mouse pressed for a global key. $key is the button,
# e.g. Mouse back.
shortcuts-edit-refused-global = { $key } é um botão do mouse; só teclas do teclado podem ser globais.
# Notes in a frame under a row that has a global key, shown for as long as
# they are true. $key is the global key. The first: the key works, and since
# it is one that types (a letter, Space, an arrow) no other app gets it any
# more. Ctrl and Alt are key names.
shortcuts-edit-global-typing = Enquanto este aplicativo estiver em execução, nenhum outro aplicativo recebe a tecla { $key }: não é possível digitá-la em nenhum outro lugar. Para evitar isso, combine a tecla com Ctrl ou Alt, ou use uma tecla de função.
# The second: another app has made the key its own global key first, so
# pressing it does nothing in this app, focused or not.
shortcuts-edit-global-taken = Outro aplicativo já reservou a tecla { $key } como tecla global, então este aplicativo não a recebe, esteja ou não em foco. Escolha outra tecla.
# The others: the system does not send the key to the app from elsewhere,
# and why. The key still works as an ordinary key of this window.
shortcuts-edit-global-no-key = Este teclado não tem uma tecla { $key } que o sistema possa reservar, então ela só funciona com esta janela em foco.
shortcuts-edit-global-failed = O sistema deixou de reservar a tecla { $key }, então ela só funciona com esta janela em foco.
shortcuts-edit-global-unsupported = Este sistema não oferece teclas globais aos aplicativos, então a tecla { $key } só funciona com esta janela em foco.
# On a desktop that decides about global keys itself (Wayland): it was asked
# for the key and has not answered yet. It usually shows the user a dialog
# of its own, which lists the keys the app asks for.
shortcuts-edit-global-pending = Aguardando que o ambiente de desktop confirme a tecla { $key }. Ele pode exibir uma caixa de diálogo própria, na qual também é possível escolher outra tecla.
# The desktop, or the user in its dialog, gave the action another key than
# the one pressed here. $key is the key that was asked for and $granted the
# key that works, e.g. Ctrl+Alt+T, or in the desktop's own words where the
# app can't read them; the key's button shows $granted.
shortcuts-edit-global-granted-as = Foi pedida a tecla { $key }, mas o ambiente de desktop atribuiu { $granted } em seu lugar. Para trocá-la, use as configurações de atalhos de teclado do sistema.
# The desktop's dialog was dismissed, or the key was left out in it.
shortcuts-edit-global-denied = O ambiente de desktop não aceitou a tecla { $key } como global, então ela só funciona com esta janela em foco. Para pedir de novo, remova a tecla e volte a adicioná-la.
# The same notes for a global key the desktop picks, which has no key to
# name here. The first: the desktop was asked and has not answered.
shortcuts-edit-desktop-pending = Aguardando o ambiente de desktop, que exibe uma caixa de diálogo própria para escolher a tecla.
# Its dialog was dismissed, or the action was given no key in it.
shortcuts-edit-desktop-denied = O ambiente de desktop não atribuiu nenhuma tecla a esta ação. Clique na tecla para que ele pergunte de novo.
shortcuts-edit-desktop-failed = O ambiente de desktop não responde mais, então esta ação está sem tecla global.
# The settings ask for a key the desktop picks, and this system has global
# keys but no desktop that picks them: the user chooses the key in this
# dialog instead.
shortcuts-edit-desktop-needs-key = Neste sistema, a tecla global é escolhida aqui: clique na tecla e pressione a que deseja usar.
shortcuts-edit-desktop-unsupported = Este sistema não oferece teclas globais aos aplicativos, então esta tecla não tem efeito aqui.
# A message that pops up briefly after a global key was removed on a desktop
# that picks global keys itself (Wayland): the app has let go of the key,
# but the desktop keeps a list of its own that the app cannot change.
shortcuts-edit-global-left = A tecla global removida ainda pode aparecer nas configurações de atalhos de teclado do sistema: remova-a lá também.
# A message that pops up briefly when the desktop's own dialog for a new
# global key was cancelled, or closed without a key for it (Wayland): the
# app takes the key off the action again. $action is the action's name,
# e.g. "Toggle recording".
shortcuts-edit-desktop-turned-down = O ambiente de desktop não atribuiu nenhuma tecla a “{ $action }”, então a tecla global dessa ação foi removida.
# Under the row, when the key pressed is another action's: $action is that
# other action's name. A question in a frame, with two buttons under it:
# first the one that changes nothing, then Replace; keep its name the same
# as shortcuts-edit-replace.
shortcuts-edit-conflict = A tecla { $key } já está atribuída a “{ $action }”. Ao escolher Substituir, ela passa para esta ação.
shortcuts-edit-replace = Substituir
shortcuts-edit-cancel = Cancelar
# The third group's heading, for the buttons on the meter itself. $model is
# the meter's name, e.g. UNI-T UT61E+.
shortcuts-edit-meter = Teclas do multímetro — { $model }
# The same heading while no meter is connected or picked.
shortcuts-edit-meter-any = Teclas do multímetro
# Small grey text under that heading. Device is the setting where the
# meter's model is picked: write it as settings-device does.
shortcuts-edit-meter-caption = As teclas deste multímetro. Os atalhos definidos para outros modelos são mantidos.
shortcuts-edit-meter-any-caption = Conecte um multímetro, ou escolha um em Dispositivo, para listar também as teclas desse modelo.
# A list under the groups that opens when clicked: keys saved for buttons
# the meter above does not have.
shortcuts-edit-others = Atalhos salvos para outros multímetros
# The button on each of its rows. $button is the button's name in the
# settings file, a lower-case word such as hold or select2.
shortcuts-edit-others-remove = Remover
    .a11y = Remover os atalhos salvos para { $button }
# Small grey text under the list. Ctrl is a key name.
shortcuts-edit-note = Enquanto você escreve uma nota, as teclas pressionadas sem Ctrl entram como texto no campo da nota, sem acionar os atalhos.
# A button in the title row of this dialog, on the tables and on the
# editor, shown while any action's keys are not the defaults. The … says
# that a question follows. .short is the caption where the row has no room
# for the whole one.
shortcuts-reset = Redefinir atalhos…
    .short = Redefinir…
    .hover = Restaurar as teclas padrão de todas as ações, após confirmação
# The prompt that button opens before anything changes: its title, its
# text, and its two buttons, first the one that changes nothing, which has
# the focus, then the one that goes ahead. Name the two differently from the
# button above and from each other.
shortcuts-reset-heading = Restaurar todos os atalhos para o padrão?
shortcuts-reset-text = As teclas que você definiu serão perdidas.
shortcuts-reset-keep = Manter minhas teclas
shortcuts-reset-confirm = Redefinir todos os atalhos
# The message that confirms it was done.
shortcuts-reset-done = Os atalhos voltaram ao padrão
# The same where a global key went with them on a desktop that picks global
# keys itself (Wayland), which keeps a list of its own.
shortcuts-reset-done-desktop = Os atalhos voltaram ao padrão. As teclas globais ainda podem aparecer nas configurações de atalhos de teclado do sistema: remova-as lá também.

# In a table's key column, for an action the user left without a key. Words,
# and in brackets: a dash or any other sign there reads as the name of a key.
shortcuts-no-key = (sem tecla)
# A button's hover with the keys that do the same: $text is the hover's
# sentence, e.g. Start recording, and $keys the keys as this computer writes
# them, e.g. Ctrl+R or ⌘R, or two as [ / ].
shortcuts-key-hint = { $text } ({ $keys })

## The General table: the app's own shortcuts, shown in the left column of
## the dialog when it is wide.

# The table's heading.
shortcuts-general = Geral
# Ctrl+O: connects to the meter, or disconnects while connected.
shortcuts-connect = Conectar / desconectar
# Space: pauses reading the meter, or resumes while paused.
shortcuts-pause = Pausar / continuar
# Ctrl+L: clears the graph and the Statistics panel.
shortcuts-clear = Limpar o gráfico e as estatísticas
# Ctrl+R: starts or stops recording.
shortcuts-record = Alternar a gravação
# Ctrl+E: opens the dialog that saves the recording as a CSV file.
shortcuts-export = Exportar CSV…
# The next four have no key until the user gives them one, and are listed
# here once they have: each opens the same dialog for another file, as the
# entries of the menu on the Export… button's arrow do (export-json and the
# messages after it). JSON and CSV are the file types' names.
shortcuts-export-json = Exportar JSON…
shortcuts-export-replay = Exportar arquivo de reprodução…
# Only the readings the user put a marker on.
shortcuts-export-marked-csv = Exportar leituras marcadas em CSV…
shortcuts-export-marked-json = Exportar leituras marcadas em JSON…
# Ctrl+I: opens the dialog that picks a file to open.
shortcuts-import = Importar um arquivo…
# N: puts a numbered marker on the reading the meter shows now.
shortcuts-add-marker = Adicionar um marcador na leitura exibida
# Ctrl+N: the same, then puts the caret in the marker's note.
shortcuts-add-marker-note = Adicionar um marcador e escrever uma nota
# Ctrl+B: steps the big meter (the reading drawn large) through off, full
# window and a minimal strip.
shortcuts-big-meter = Percorrer os modos da leitura ampliada (desativada / janela inteira / mínima)
# Ctrl+, (⌘, on macOS): opens the settings panel under the top bar, or
# closes it.
shortcuts-settings = Mostrar / ocultar as configurações
# Ctrl+T: keeps the window above other windows, or stops doing so.
shortcuts-always-on-top = Ativar / desativar Sempre visível
# The same row on Wayland, where the window can't do it and the row is
# greyed. Keep the part after the colon the same as
# settings-always-on-top.wayland and shortcuts-always-on-top-toast.
shortcuts-always-on-top-wayland = Sempre visível: não disponível no Wayland: clique com o botão direito na barra de título para manter a janela acima das outras
# Ctrl+D: hides or shows the window's title bar and border.
shortcuts-decorations = Mostrar / ocultar a moldura da janela
# F11 (Ctrl+⌘+F on macOS): fills the screen with the window, or returns.
shortcuts-fullscreen = Alternar a tela inteira
# ⌘M, on macOS only: minimises the window.
shortcuts-minimize = Minimizar a janela
# Ctrl+Plus/Minus: makes everything in the window larger or smaller.
shortcuts-zoom = Ampliar / reduzir
# Ctrl+0: returns everything to its normal size.
shortcuts-zoom-reset = Redefinir o zoom para 100%
# Esc or Ctrl+W: closes this dialog.
shortcuts-close-help = Fechar esta ajuda
# Ctrl+Q or Ctrl+W: closes the app.
shortcuts-quit = Sair
# After the app's own rows, one for each button of the meter the user gave
# a key to, in the editor below: the key presses that button, as a click on it
# under the reading does. $button is the button's name as the meter prints
# it (HOLD, MAX/MIN, Hz/%), never translated; the × that leaves a mode is
# named after its button, e.g. REL ×.
shortcuts-meter-press = Pressionar a tecla { $button } do multímetro

## The two tables of keys that act on the graph, while no button or field
## has the keyboard: the keys that move its view, then, lower down, the keys
## that show or hide what is drawn over its line.

# The first table's heading.
shortcuts-graph-navigation = Navegação no gráfico (teclas)
# [ and ]: pick the next shorter or longer span of time the graph shows.
shortcuts-graph-window = Janela de tempo mais curta / mais longa
# The Left and Right arrow keys: move the graph back or forward in time.
shortcuts-graph-scroll = Rolar o gráfico
# Home: shows the start of the readings.
shortcuts-graph-start = Ir para o início
# End: shows the newest readings and follows them again.
shortcuts-graph-live = Voltar ao vivo
# Ctrl+Left and Ctrl+Right: show whatever the graph draws before or after
# the place it is at along the time axis, and pick it out for a moment: a
# marker, a trigger marker, a gap or an overload, a cursor.
shortcuts-graph-event-previous = Evento anterior
shortcuts-graph-event-next = Próximo evento
# Shift+Left and Shift+Right: the same for markers alone.
shortcuts-graph-marker-previous = Marcador anterior
shortcuts-graph-marker-next = Próximo marcador
# The next six have no key until the user gives them one, and are listed
# here once they have. A trigger: the mark where the line goes through a
# reference line, the "trigger markers" of the T key below.
shortcuts-graph-trigger-previous = Gatilho anterior
shortcuts-graph-trigger-next = Próximo gatilho
# A gap: a stretch with no readings. An overload: one where the meter read
# over its range.
shortcuts-graph-break-previous = Lacuna ou sobrecarga anterior
shortcuts-graph-break-next = Próxima lacuna ou sobrecarga
# The two measurement cursors, named A and B on the graph.
shortcuts-graph-cursor-a = Ir para o cursor A
shortcuts-graph-cursor-b = Ir para o cursor B
# The second table's heading.
shortcuts-graph-overlays = Sobreposições no gráfico (teclas)
# M: shows or hides the line drawn at the mean of the readings.
shortcuts-graph-mean = Mostrar / ocultar a linha da média
# X: shows or hides the band between the lowest and highest readings.
shortcuts-graph-band = Mostrar / ocultar o envelope mín./máx.
# H: shows or hides the histogram beside the graph.
shortcuts-graph-histogram = Mostrar / ocultar o histograma
# R: shows or hides the reference lines, and puts the caret in the field
# where their values are typed.
shortcuts-graph-reference = Mostrar / ocultar as linhas de referência e digitar os valores
# T: shows or hides marks where the readings cross a reference line; Ref is
# the graph's chip that shows the reference lines.
shortcuts-graph-triggers = Mostrar / ocultar os marcadores de gatilho (com Ref. ativado)
# C: shows or hides the two cursors that measure between points.
shortcuts-graph-cursors = Mostrar / ocultar os cursores

## The Graph (mouse and touch) table: what the mouse, or a finger on a
## touchscreen, does on the graph. Each message is what the gesture does;
## its .gesture is the mouse's gesture, in the left column, and its .touch
## the finger's, on a second line under it, where both do the same. Shift and Ctrl are key names: keep them as they are, the
## way the key column spells them.

# The table's heading.
shortcuts-graph-mouse = Gráfico (mouse e toque)
# .swipe is the same on a laptop touchpad: two fingers moved left or right
# together.
shortcuts-mouse-drag = Deslocar o histórico para a esquerda / direita
    .gesture = Arrastar
    .swipe = Deslizar com dois dedos
# The box dragged out sets both the span of time and the range of values
# shown. $shift is the Shift key's name, or ⇧ on a Mac.
shortcuts-mouse-box-zoom = Aplicar zoom ao retângulo delimitador (tempo e valor)
    .gesture = { $shift } + arrastar
# X axis: the time axis. Zooms around the mouse pointer; a pinch is two
# fingers moved apart or together on a touchscreen. $ctrl is the key's
# name: Ctrl, or Cmd or ⌘ on a Mac.
shortcuts-mouse-zoom = Aplicar zoom ao eixo X em torno do ponteiro
    .gesture = { $ctrl } + roda de rolagem
    .touch = Pinça
# The wheel alone scrolls the window's panels, not the graph.
shortcuts-mouse-scroll = Rolar o painel
    .gesture = Roda de rolagem
# Follows the newest readings again and fits the value axis to them.
shortcuts-mouse-reset = Voltar a acompanhar ao vivo, com Y automático
    .gesture = Clicar duas vezes
    .touch = Tocar duas vezes
# While the cursors are shown (C), a click or a tap places cursor A or B on the
# reading nearest to it.
shortcuts-mouse-cursor = Colocar o cursor A / B no ponto mais próximo
    .gesture = Clicar (cursores ativados)
    .touch = Tocar (cursores ativados)
# A long press is a finger held on a touchscreen. Opens a menu to add a marker, copy the reading, place the cursors, set
# reference lines or set an alarm.
shortcuts-mouse-menu = Marcar, copiar, cursores, linhas de referência, alarme
    .gesture = Clicar com o botão direito
    .touch = Tocar e manter pressionado
# On a touchscreen only: a tap leaves the crosshair, the two lines that
# cross on a reading, and the readings shown beside it, where the finger
# was; the × beside the readings takes it away.
shortcuts-touch-pin = Fixar a retícula e as leituras no ponto tocado; toque em × para removê-las
    .gesture = Tocar
# The minimap is the strip under the graph showing all the readings:
# dragging in it moves the view, dragging its edges resizes it.
shortcuts-mouse-minimap = Ir para um instante / redimensionar a área visível
    .gesture = Arrastar no minimapa

## Key names, as the key column above and every hover that names a
## shortcut write them, e.g. Ctrl+O, Esc / Ctrl+W. Use the names printed on
## keyboards in your language. On a Mac the modifiers show as ⌘ ⇧ ⌥ symbols
## where the font has them, and these names aren't used.

shortcuts-key-ctrl = Ctrl
shortcuts-key-shift = Shift
shortcuts-key-alt = Alt
# The key with the Windows logo, as Windows names it in a shortcut
# (Win+Shift+S). Shown on Windows only.
shortcuts-key-win = Win
# The same key as Linux desktops name it (Super+Shift+S). Shown on Linux
# only.
shortcuts-key-super = Super
shortcuts-key-space = Espaço
shortcuts-key-escape = Esc
# The left and right arrow keys.
shortcuts-key-left = Esquerda
shortcuts-key-right = Direita
shortcuts-key-home = Home
shortcuts-key-end = End
# The + and - keys, named together for zooming in and out: Ctrl+Plus/Minus.
shortcuts-key-plus = Mais
shortcuts-key-minus = Menos
# The two thumb buttons on a mouse's side, which browsers use for Back and
# Forward, written where a key's name would be: Ctrl+Mouse back.
shortcuts-key-mouse-back = Voltar (mouse)
shortcuts-key-mouse-forward = Avançar (mouse)
# In a key's place, for a global key that the desktop picks (Wayland) and
# has not named yet. Keep it short: it is a button's caption.
shortcuts-key-desktop = Definida pelo sistema

## The notes in small grey text: one after the last table, one under the
## tables.

# Space, Escape, Up/Down, PgUp/PgDn and Home/End are key names: write them
# the way the key names above do.
shortcuts-note-focused = Quando um botão ou uma lista está em foco, Espaço, as setas e Home/End atuam nesse controle: pressione Esc para tirar o foco dele.
# After it, while a table lists a global key: $mark is the small globe drawn
# before such a key.
shortcuts-note-global = { $mark } indica uma tecla que funciona mesmo com outro aplicativo em foco.
# Last, while some actions have no key: the tables above leave those out.
# $count is how many. The word that follows it, a link that opens the
# editor, is shortcuts-customize.
shortcuts-note-keyless =
    { $count ->
        [one] Mais { $count } ação ainda não tem tecla.
       *[other] Mais { $count } ações ainda não têm tecla.
    }
# Shown under the tables, and only while they are too tall for the
# dialog and scroll.
shortcuts-note-scroll = Use as setas para cima/para baixo, Page Up/Page Down e Home/End para rolar esta ajuda.

## Ctrl+T on Wayland, where a window can't put itself above the others.

# A message that pops up briefly over the window. Keep it the same as
# settings-always-on-top.wayland.
shortcuts-always-on-top-toast = Não disponível no Wayland: clique com o botão direito na barra de título para manter a janela acima das outras

## A key the user gave to one of the meter's buttons, pressed while there
## is no such button to press: messages that pop up briefly over the window.
## $button is the button's name as the meter prints it (HOLD, MAX/MIN, Hz/%),
## never translated; the × that leaves a mode is named after its button,
## e.g. REL ×.

# No meter is connected.
shortcuts-meter-not-connected = Conecte-se ao multímetro para pressionar a tecla { $button }
# The window is playing back a replay file, which no key press reaches.
shortcuts-meter-replay = Durante a reprodução, a tecla { $button } não tem efeito
# Connected, but the meter has not sent its first reading yet.
shortcuts-meter-no-reading = Aguarde a primeira leitura do multímetro para pressionar a tecla { $button }
# The connected meter has no button of that name.
shortcuts-meter-no-button = Este multímetro não tem a tecla { $button }
# The meter has the button, but only for other readings: a key offered in
# some functions only, or the × of a mode that is off.
shortcuts-meter-not-now = A tecla { $button } não se aplica à leitura exibida
