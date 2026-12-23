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
shortcuts-title = Métodos abreviados y gestos
# The × button at the right end of the title row, which closes the dialog:
# its name for a screen reader.
shortcuts-close =
    .a11y = Cerrar los métodos abreviados de teclado

# The button left of the ×, which swaps the tables for the editor below,
# where the keys are changed. Not shown on a phone.
shortcuts-customize = Personalizar…
    .hover = Cambiar la tecla de cada acción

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
shortcuts-edit-title = Personalizar los métodos abreviados
# The button that returns to the tables.
shortcuts-edit-done = Listo
    .hover = Volver a la lista de métodos abreviados
# Under the title: what the pointer does. × and + are the small buttons
# beside each key and after an action's keys; write them as they are.
shortcuts-edit-intro = Haz clic en una tecla para cambiarla, en × para quitarla o en + para agregar otra.
# The second and third groups' headings: the keys that move the graph's
# view, then the keys that show or hide what is drawn over its line.
shortcuts-edit-graph-navigation = Navegación por el gráfico
shortcuts-edit-graph-overlays = Elementos superpuestos al gráfico
# Rows the tables above fold into one ("Shorter / longer time window",
# "Scroll view") or leave out (the key that opens this dialog).
shortcuts-edit-help = Abrir la ayuda de métodos abreviados y gestos
shortcuts-edit-graph-shorter = Acortar la ventana de tiempo
shortcuts-edit-graph-longer = Alargar la ventana de tiempo
shortcuts-edit-graph-back = Desplazar la vista hacia atrás
shortcuts-edit-graph-forward = Desplazar la vista hacia adelante
# One of an action's keys, a small button showing $key: what a screen
# reader says for it. Enter, Delete and Backspace are key names.
shortcuts-edit-key =
    .a11y = { $action }: { $key }. Presiona Intro para cambiar la tecla y Suprimir o Retroceso para quitarla
    .hover = Para cambiar esta tecla, haz clic y presiona la nueva. Para quitarla, presiona Supr o Retroceso.
# The × joined to the right of each key's button: a click takes that key
# from the action.
shortcuts-edit-remove =
    .a11y = { $action }: quitar { $key }
    .hover = Quitar esta tecla
# The + button at the end of an action's keys.
shortcuts-edit-add =
    .a11y = { $action }: agregar una tecla
    .hover = Agregar otra tecla para esta acción
# The menu the + button opens on a system that has global keys: its two
# choices, with the hover of each. After either, the row waits for the key.
shortcuts-edit-add-key = Agregar una tecla
    .hover = Una tecla que funciona mientras esta ventana tiene el foco
shortcuts-edit-add-global = Agregar una tecla global…
    .hover = Una tecla que funciona mientras otra aplicación tiene el foco
# The second choice's hover on a desktop that picks global keys itself
# (Wayland): the row waits for nothing, the desktop shows a dialog of its
# own in which the user chooses the key.
shortcuts-edit-add-desktop =
    .hover = Una tecla que funciona mientras otra aplicación tiene el foco. El entorno de escritorio pregunta qué tecla usar.
# A key's button, as shortcuts-edit-key, for a global key, which shows a
# small globe before $key.
shortcuts-edit-global-key =
    .a11y = { $action }: { $key }, funciona mientras otra aplicación tiene el foco. Presiona Intro para cambiar la tecla y Suprimir o Retroceso para quitarla
    .hover = Esta tecla funciona mientras otra aplicación tiene el foco. Para cambiarla, haz clic y presiona la nueva. Para quitarla, presiona Supr o Retroceso.
# The same for a global key the desktop picked (Wayland): $key is that key,
# e.g. Super+Shift+E, or in the desktop's own words where the app can't read
# them, or shortcuts-key-desktop until it has said. The
# app cannot change this key itself; a click opens the desktop's own
# settings for the app's shortcuts.
shortcuts-edit-desktop-key =
    .a11y = { $action }: { $key }, funciona mientras otra aplicación tiene el foco. Presiona Intro para cambiar la tecla en la configuración de métodos abreviados de teclado del sistema y Suprimir o Retroceso para quitarla
    .hover = Esta tecla funciona mientras otra aplicación tiene el foco. Haz clic para cambiarla en la configuración de métodos abreviados de teclado del sistema. Para quitarla, presiona Supr o Retroceso.
# The same on a desktop that has no such settings to open, or for a key the
# desktop has not assigned: a click makes the desktop show its dialog again.
shortcuts-edit-desktop-key-ask =
    .a11y = { $action }: { $key }, funciona mientras otra aplicación tiene el foco. Presiona Intro para que el entorno de escritorio vuelva a pedir la tecla y Suprimir o Retroceso para quitarla
    .hover = Esta tecla funciona mientras otra aplicación tiene el foco. Haz clic para que el entorno de escritorio vuelva a pedirla. Para quitarla, presiona Supr o Retroceso.
# The ↺ button at the end of a changed row.
shortcuts-edit-reset =
    .a11y = { $action }: restablecer las teclas predeterminadas
    .hover = Volver a las teclas predeterminadas de esta acción
# What a key's button, or the +, reads while the editor waits for the key
# to use. Keep it short: it is a button's caption.
shortcuts-edit-press = Presiona una tecla…
    .a11y = { $action }: presiona la tecla que quieras usar o Esc para cancelar
# Under the row while it waits. A mouse's side buttons are the two under
# the thumb. Esc is a key name.
shortcuts-edit-capture = Presiona la tecla o el botón lateral del mouse que quieras usar. Presiona Esc para cancelar. Si no pasa nada, es que el sistema se reserva esa tecla.
# The same while the row waits for a global key.
shortcuts-edit-capture-global = Presiona la tecla que funcionará cuando otra aplicación tenga el foco. Presiona Esc para cancelar. Si no pasa nada, es que el sistema se reserva esa tecla.
# Under the row, when the key pressed can't be anyone's shortcut. $key is
# the key pressed. Tab and Enter are key names.
shortcuts-edit-refused-tab = { $key } sirve para moverse entre los controles y no se puede usar como método abreviado.
shortcuts-edit-refused-enter = { $key } activa el control que tiene el foco y no se puede usar como método abreviado.
# Copy, paste, undo and the like.
shortcuts-edit-refused-text = { $key } sirve para editar el texto de los campos y no se puede usar como método abreviado.
shortcuts-edit-refused-zoom = { $key } controla el zoom y no se puede reasignar.
shortcuts-edit-refused-close = { $key } cierra este cuadro de diálogo o la ventana y no se puede reasignar.
shortcuts-edit-refused-quit = { $key } cierra la aplicación y no se puede reasignar.
shortcuts-edit-refused-minimize = { $key } minimiza la ventana y no se puede reasignar.
# A side button of the mouse pressed for a global key. $key is the button,
# e.g. Mouse back.
shortcuts-edit-refused-global = { $key } es un botón del mouse y solo las teclas pueden ser globales.
# Notes in a frame under a row that has a global key, shown for as long as
# they are true. $key is the global key. The first: the key works, and since
# it is one that types (a letter, Space, an arrow) no other app gets it any
# more. Ctrl and Alt are key names.
shortcuts-edit-global-typing = Mientras esta aplicación se ejecuta, ninguna otra recibe { $key }, así que no se puede escribir con esa tecla en ningún otro lugar. Para evitarlo, usa una tecla combinada con Ctrl o Alt, o una tecla de función.
# The second: another app has made the key its own global key first, so
# pressing it does nothing in this app, focused or not.
shortcuts-edit-global-taken = Otra aplicación ya usa { $key } como tecla global, así que esta aplicación no la recibe. Elige otra tecla.
# The others: the system does not send the key to the app from elsewhere,
# and why. The key still works as an ordinary key of this window.
shortcuts-edit-global-no-key = El sistema no puede reservar { $key } en este teclado, así que la tecla solo funciona mientras esta ventana tiene el foco.
shortcuts-edit-global-failed = El sistema ya no reserva { $key } para esta aplicación, así que la tecla solo funciona mientras esta ventana tiene el foco.
shortcuts-edit-global-unsupported = Este sistema no ofrece teclas globales a las aplicaciones, así que { $key } solo funciona mientras esta ventana tiene el foco.
# On a desktop that decides about global keys itself (Wayland): it was asked
# for the key and has not answered yet. It usually shows the user a dialog
# of its own, which lists the keys the app asks for.
shortcuts-edit-global-pending = Esperando a que el entorno de escritorio confirme { $key }. Puede que muestre su propio cuadro de diálogo, en el que también se puede elegir otra tecla.
# The desktop, or the user in its dialog, gave the action another key than
# the one pressed here. $key is the key that was asked for and $granted the
# key that works, e.g. Ctrl+Alt+T, or in the desktop's own words where the
# app can't read them; the key's button shows $granted.
shortcuts-edit-global-granted-as = Se pidió { $key } y el entorno de escritorio asignó { $granted } en su lugar. Puedes cambiar la tecla asignada en la configuración de métodos abreviados de teclado del sistema.
# The desktop's dialog was dismissed, or the key was left out in it.
shortcuts-edit-global-denied = El entorno de escritorio no concedió { $key } como tecla global, así que la tecla solo funciona mientras esta ventana tiene el foco. Para volver a pedirla, quítala y agrégala de nuevo.
# The same notes for a global key the desktop picks, which has no key to
# name here. The first: the desktop was asked and has not answered.
shortcuts-edit-desktop-pending = Esperando al entorno de escritorio, que muestra su propio cuadro de diálogo para elegir la tecla.
# Its dialog was dismissed, or the action was given no key in it.
shortcuts-edit-desktop-denied = El entorno de escritorio no asignó ninguna tecla a esta acción. Haz clic en la tecla para que vuelva a preguntar.
shortcuts-edit-desktop-failed = El entorno de escritorio ya no responde, así que esta acción no tiene tecla global.
# The settings ask for a key the desktop picks, and this system has global
# keys but no desktop that picks them: the user chooses the key in this
# dialog instead.
shortcuts-edit-desktop-needs-key = En este sistema, las teclas globales se eligen aquí: haz clic en la tecla y presiona la que quieras usar.
shortcuts-edit-desktop-unsupported = Este sistema no ofrece teclas globales a las aplicaciones, así que esta tecla no hace nada aquí.
# A message that pops up briefly after a global key was removed on a desktop
# that picks global keys itself (Wayland): the app has let go of the key,
# but the desktop keeps a list of its own that the app cannot change.
shortcuts-edit-global-left = Puede que la tecla global siga apareciendo en la configuración de métodos abreviados de teclado del sistema: quítala también allí.
# A message that pops up briefly when the desktop's own dialog for a new
# global key was cancelled, or closed without a key for it (Wayland): the
# app takes the key off the action again. $action is the action's name,
# e.g. "Toggle recording".
shortcuts-edit-desktop-turned-down = El entorno de escritorio no asignó ninguna tecla a “{ $action }”, así que se quitó su tecla global.
# Under the row, when the key pressed is another action's: $action is that
# other action's name. A question in a frame, with two buttons under it:
# first the one that changes nothing, then Replace; keep its name the same
# as shortcuts-edit-replace.
shortcuts-edit-conflict = { $key } es la tecla de “{ $action }”. Si eliges Reemplazar, se quitará de esa acción.
shortcuts-edit-replace = Reemplazar
shortcuts-edit-cancel = Cancelar
# The third group's heading, for the buttons on the meter itself. $model is
# the meter's name, e.g. UNI-T UT61E+.
shortcuts-edit-meter = Botones del multímetro { $model }
# The same heading while no meter is connected or picked.
shortcuts-edit-meter-any = Botones del multímetro
# Small grey text under that heading. Device is the setting where the
# meter's model is picked: write it as settings-device does.
shortcuts-edit-meter-caption = Los botones de este multímetro. Se conservan las teclas asignadas para otros modelos.
shortcuts-edit-meter-any-caption = Conecta un multímetro, o elige uno en Dispositivo, para ver también las teclas de ese modelo.
# A list under the groups that opens when clicked: keys saved for buttons
# the meter above does not have.
shortcuts-edit-others = Teclas guardadas para otros multímetros
# The button on each of its rows. $button is the button's name in the
# settings file, a lower-case word such as hold or select2.
shortcuts-edit-others-remove = Quitar
    .a11y = Quitar las teclas guardadas para el botón { $button }
# Small grey text under the list. Ctrl is a key name.
shortcuts-edit-note = Al escribir una nota, las teclas sin Ctrl insertan texto en lugar de actuar como métodos abreviados.
# A button in the title row of this dialog, on the tables and on the
# editor, shown while any action's keys are not the defaults. The … says
# that a question follows. .short is the caption where the row has no room
# for the whole one.
shortcuts-reset = Restablecer los métodos abreviados…
    .short = Restablecer…
    .hover = Volver a las teclas predeterminadas de todas las acciones. Se pide confirmación antes.
# The prompt that button opens before anything changes: its title, its
# text, and its two buttons, first the one that changes nothing, which has
# the focus, then the one that goes ahead. Name the two differently from the
# button above and from each other.
shortcuts-reset-heading = ¿Volver a los métodos abreviados predeterminados?
shortcuts-reset-text = Se perderán las teclas que asignaste.
shortcuts-reset-keep = Conservar mis teclas
shortcuts-reset-confirm = Restablecer todos los métodos abreviados
# The message that confirms it was done.
shortcuts-reset-done = Se restablecieron los métodos abreviados predeterminados
# The same where a global key went with them on a desktop that picks global
# keys itself (Wayland), which keeps a list of its own.
shortcuts-reset-done-desktop = Se restablecieron los métodos abreviados predeterminados. Puede que la configuración de métodos abreviados de teclado del sistema siga incluyendo las teclas globales: quítalas también allí.

# In a table's key column, for an action the user left without a key. Words,
# and in brackets: a dash or any other sign there reads as the name of a key.
shortcuts-no-key = (sin tecla)
# A button's hover with the keys that do the same: $text is the hover's
# sentence, e.g. Start recording, and $keys the keys as this computer writes
# them, e.g. Ctrl+R or ⌘R, or two as [ / ].
shortcuts-key-hint = { $text } ({ $keys })

## The General table: the app's own shortcuts, shown in the left column of
## the dialog when it is wide.

# The table's heading.
shortcuts-general = General
# Ctrl+O: connects to the meter, or disconnects while connected.
shortcuts-connect = Conectar / desconectar
# Space: pauses reading the meter, or resumes while paused.
shortcuts-pause = Pausar / reanudar
# Ctrl+L: clears the graph and the Statistics panel.
shortcuts-clear = Borrar el gráfico y las estadísticas
# Ctrl+R: starts or stops recording.
shortcuts-record = Activar o desactivar la grabación
# Ctrl+E: opens the dialog that saves the recording as a CSV file.
shortcuts-export = Exportar a CSV…
# The next four have no key until the user gives them one, and are listed
# here once they have: each opens the same dialog for another file, as the
# entries of the menu on the Export… button's arrow do (export-json and the
# messages after it). JSON and CSV are the file types' names.
shortcuts-export-json = Exportar a JSON…
shortcuts-export-replay = Exportar un archivo de reproducción…
# Only the readings the user put a marker on.
shortcuts-export-marked-csv = Exportar las lecturas marcadas a CSV…
shortcuts-export-marked-json = Exportar las lecturas marcadas a JSON…
# Ctrl+I: opens the dialog that picks a file to open.
shortcuts-import = Importar un archivo…
# N: puts a numbered marker on the reading the meter shows now.
shortcuts-add-marker = Agregar un marcador en la lectura mostrada
# Ctrl+N: the same, then puts the caret in the marker's note.
shortcuts-add-marker-note = Agregar un marcador y escribir su nota
# Ctrl+B: steps the big meter (the reading drawn large) through off, full
# window and a minimal strip.
shortcuts-big-meter = Cambiar el modo de lectura grande (desactivado / completo / mínimo)
# Ctrl+, (⌘, on macOS): opens the settings panel under the top bar, or
# closes it.
shortcuts-settings = Mostrar u ocultar la configuración
# Ctrl+T: keeps the window above other windows, or stops doing so.
shortcuts-always-on-top = Activar o desactivar Siempre visible
# The same row on Wayland, where the window can't do it and the row is
# greyed. Keep the part after the colon the same as
# settings-always-on-top.wayland and shortcuts-always-on-top-toast.
shortcuts-always-on-top-wayland = Siempre visible: no disponible en Wayland. Haz clic con el botón derecho en la barra de título para mantener la ventana encima de las demás
# Ctrl+D: hides or shows the window's title bar and border.
shortcuts-decorations = Mostrar u ocultar el marco de la ventana
# F11 (Ctrl+⌘+F on macOS): fills the screen with the window, or returns.
shortcuts-fullscreen = Activar o desactivar la pantalla completa
# ⌘M, on macOS only: minimises the window.
shortcuts-minimize = Minimizar la ventana
# Ctrl+Plus/Minus: makes everything in the window larger or smaller.
shortcuts-zoom = Acercar / alejar
# Ctrl+0: returns everything to its normal size.
shortcuts-zoom-reset = Restablecer el zoom al 100 %
# Esc or Ctrl+W: closes this dialog.
shortcuts-close-help = Cerrar esta ayuda
# Ctrl+Q or Ctrl+W: closes the app.
shortcuts-quit = Salir
# After the app's own rows, one for each button of the meter the user gave
# a key to, in the editor below: the key presses that button, as a click on it
# under the reading does. $button is the button's name as the meter prints
# it (HOLD, MAX/MIN, Hz/%), never translated; the × that leaves a mode is
# named after its button, e.g. REL ×.
shortcuts-meter-press = Presionar el botón { $button } del multímetro

## The two tables of keys that act on the graph, while no button or field
## has the keyboard: the keys that move its view, then, lower down, the keys
## that show or hide what is drawn over its line.

# The first table's heading.
shortcuts-graph-navigation = Navegación por el gráfico (teclas)
# [ and ]: pick the next shorter or longer span of time the graph shows.
shortcuts-graph-window = Acortar / alargar la ventana de tiempo
# The Left and Right arrow keys: move the graph back or forward in time.
shortcuts-graph-scroll = Desplazar la vista
# Home: shows the start of the readings.
shortcuts-graph-start = Ir al inicio
# End: shows the newest readings and follows them again.
shortcuts-graph-live = Volver a la vista en vivo
# Ctrl+Left and Ctrl+Right: show whatever the graph draws before or after
# the place it is at along the time axis, and pick it out for a moment: a
# marker, a trigger marker, a gap or an overload, a cursor.
shortcuts-graph-event-previous = Ir al evento anterior
shortcuts-graph-event-next = Ir al evento siguiente
# Shift+Left and Shift+Right: the same for markers alone.
shortcuts-graph-marker-previous = Ir al marcador anterior
shortcuts-graph-marker-next = Ir al marcador siguiente
# The next six have no key until the user gives them one, and are listed
# here once they have. A trigger: the mark where the line goes through a
# reference line, the "trigger markers" of the T key below.
shortcuts-graph-trigger-previous = Ir al disparo anterior
shortcuts-graph-trigger-next = Ir al disparo siguiente
# A gap: a stretch with no readings. An overload: one where the meter read
# over its range.
shortcuts-graph-break-previous = Ir a la interrupción o sobrecarga anterior
shortcuts-graph-break-next = Ir a la interrupción o sobrecarga siguiente
# The two measurement cursors, named A and B on the graph.
shortcuts-graph-cursor-a = Ir al cursor A
shortcuts-graph-cursor-b = Ir al cursor B
# The second table's heading.
shortcuts-graph-overlays = Elementos superpuestos al gráfico (teclas)
# M: shows or hides the line drawn at the mean of the readings.
shortcuts-graph-mean = Mostrar u ocultar la línea de la media
# X: shows or hides the band between the lowest and highest readings.
shortcuts-graph-band = Mostrar u ocultar la envolvente mín./máx.
# H: shows or hides the histogram beside the graph.
shortcuts-graph-histogram = Mostrar u ocultar el histograma
# R: shows or hides the reference lines, and puts the caret in the field
# where their values are typed.
shortcuts-graph-reference = Mostrar u ocultar las líneas de referencia y escribir sus valores
# T: shows or hides marks where the readings cross a reference line; Ref is
# the graph's chip that shows the reference lines.
shortcuts-graph-triggers = Mostrar u ocultar las marcas de disparo (con Ref. activado)
# C: shows or hides the two cursors that measure between points.
shortcuts-graph-cursors = Mostrar u ocultar los cursores

## The Graph (mouse and touch) table: what the mouse, or a finger on a
## touchscreen, does on the graph. Each message is what the gesture does;
## its .gesture is the mouse's gesture, in the left column, and its .touch
## the finger's, on a second line under it, where both do the same. Shift and Ctrl are key names: keep them as they are, the
## way the key column spells them.

# The table's heading.
shortcuts-graph-mouse = Gráfico (mouse y pantalla táctil)
# .swipe is the same on a laptop touchpad: two fingers moved left or right
# together.
shortcuts-mouse-drag = Desplazar el historial a la izquierda / derecha
    .gesture = Arrastrar
    .swipe = Deslizar con dos dedos
# The box dragged out sets both the span of time and the range of values
# shown. $shift is the Shift key's name, or ⇧ on a Mac.
shortcuts-mouse-box-zoom = Hacer zoom en el rectángulo delimitador (tiempo y valor)
    .gesture = { $shift } + arrastrar
# X axis: the time axis. Zooms around the mouse pointer; a pinch is two
# fingers moved apart or together on a touchscreen. $ctrl is the key's
# name: Ctrl, or Cmd or ⌘ on a Mac.
shortcuts-mouse-zoom = Hacer zoom en el eje X alrededor del puntero
    .gesture = { $ctrl } + rueda del mouse
    .touch = Pellizcar
# The wheel alone scrolls the window's panels, not the graph.
shortcuts-mouse-scroll = Desplazar el panel
    .gesture = Rueda del mouse
# Follows the newest readings again and fits the value axis to them.
shortcuts-mouse-reset = Volver al seguimiento en vivo y al eje Y automático
    .gesture = Doble clic
    .touch = Doble toque
# While the cursors are shown (C), a click or a tap places cursor A or B on the
# reading nearest to it.
shortcuts-mouse-cursor = Colocar el cursor A / B en el punto más cercano
    .gesture = Clic (cursores activados)
    .touch = Toque (cursores activados)
# A long press is a finger held on a touchscreen. Opens a menu to add a marker, copy the reading, place the cursors, set
# reference lines or set an alarm.
shortcuts-mouse-menu = Marcar, copiar, cursores, líneas de referencia, alarma
    .gesture = Clic derecho
    .touch = Mantener presionado
# On a touchscreen only: a tap leaves the crosshair, the two lines that
# cross on a reading, and the readings shown beside it, where the finger
# was; the × beside the readings takes it away.
shortcuts-touch-pin = Fijar la cruz del cursor y sus lecturas en ese punto; × las quita
    .gesture = Toque
# The minimap is the strip under the graph showing all the readings:
# dragging in it moves the view, dragging its edges resizes it.
shortcuts-mouse-minimap = Ir a un momento / cambiar el tamaño del área visible
    .gesture = Arrastrar en el minimapa

## Key names, as the key column above and every hover that names a
## shortcut write them, e.g. Ctrl+O, Esc / Ctrl+W. Use the names printed on
## keyboards in your language. On a Mac the modifiers show as ⌘ ⇧ ⌥ symbols
## where the font has them, and these names aren't used.

shortcuts-key-ctrl = Ctrl
shortcuts-key-shift = Mayús
shortcuts-key-alt = Alt
# The key with the Windows logo, as Windows names it in a shortcut
# (Win+Shift+S). Shown on Windows only.
shortcuts-key-win = Win
# The same key as Linux desktops name it (Super+Shift+S). Shown on Linux
# only.
shortcuts-key-super = Super
shortcuts-key-space = Espacio
shortcuts-key-escape = Esc
# The left and right arrow keys.
shortcuts-key-left = Izquierda
shortcuts-key-right = Derecha
shortcuts-key-home = Inicio
shortcuts-key-end = Fin
# The + and - keys, named together for zooming in and out: Ctrl+Plus/Minus.
shortcuts-key-plus = Más
shortcuts-key-minus = Menos
# The two thumb buttons on a mouse's side, which browsers use for Back and
# Forward, written where a key's name would be: Ctrl+Mouse back.
shortcuts-key-mouse-back = Mouse atrás
shortcuts-key-mouse-forward = Mouse adelante
# In a key's place, for a global key that the desktop picks (Wayland) and
# has not named yet. Keep it short: it is a button's caption.
shortcuts-key-desktop = Según el sistema

## The notes in small grey text: one after the last table, one under the
## tables.

# Space, Escape, Up/Down, PgUp/PgDn and Home/End are key names: write them
# the way the key names above do.
shortcuts-note-focused = Cuando un botón o una lista tiene el foco, las teclas de dirección, Espacio, Inicio y Fin actúan sobre ese control en lugar de funcionar como métodos abreviados. Presiona Esc para quitarle el foco.
# After it, while a table lists a global key: $mark is the small globe drawn
# before such a key.
shortcuts-note-global = { $mark } indica una tecla que funciona mientras otra aplicación tiene el foco.
# Last, while some actions have no key: the tables above leave those out.
# $count is how many. The word that follows it, a link that opens the
# editor, is shortcuts-customize.
shortcuts-note-keyless =
    { $count ->
        [one] Hay { $count } acción más sin tecla asignada.
       *[other] Hay { $count } acciones más sin tecla asignada.
    }
# Shown under the tables, and only while they are too tall for the
# dialog and scroll.
shortcuts-note-scroll = Flecha arriba/Flecha abajo, Re Pág/Av Pág e Inicio/Fin desplazan esta ayuda.

## Ctrl+T on Wayland, where a window can't put itself above the others.

# A message that pops up briefly over the window. Keep it the same as
# settings-always-on-top.wayland.
shortcuts-always-on-top-toast = No disponible en Wayland. Haz clic con el botón derecho en la barra de título para mantener la ventana encima de las demás

## A key the user gave to one of the meter's buttons, pressed while there
## is no such button to press: messages that pop up briefly over the window.
## $button is the button's name as the meter prints it (HOLD, MAX/MIN, Hz/%),
## never translated; the × that leaves a mode is named after its button,
## e.g. REL ×.

# No meter is connected.
shortcuts-meter-not-connected = Conecta el multímetro para presionar el botón { $button }
# The window is playing back a replay file, which no key press reaches.
shortcuts-meter-replay = Una reproducción no responde a las teclas: el botón { $button } no hace nada
# Connected, but the meter has not sent its first reading yet.
shortcuts-meter-no-reading = Espera la primera lectura del multímetro para presionar el botón { $button }
# The connected meter has no button of that name.
shortcuts-meter-no-button = Este multímetro no tiene el botón { $button }
# The meter has the button, but only for other readings: a key offered in
# some functions only, or the × of a mode that is off.
shortcuts-meter-not-now = El botón { $button } no se aplica a la lectura mostrada
