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
shortcuts-title = Raccourcis et gestes
# The × button at the right end of the title row, which closes the dialog:
# its name for a screen reader.
shortcuts-close =
    .a11y = Fermer l’aide des raccourcis clavier

# The button left of the ×, which swaps the tables for the editor below,
# where the keys are changed. Not shown on a phone.
shortcuts-customize = Personnaliser…
    .hover = Choisir la touche de chaque action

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
shortcuts-edit-title = Personnaliser les raccourcis
# The button that returns to the tables.
shortcuts-edit-done = Terminé
    .hover = Revenir à la liste des raccourcis
# Under the title: what the pointer does. × and + are the small buttons
# beside each key and after an action's keys; write them as they are.
shortcuts-edit-intro = Cliquez sur une touche pour la changer, sur × pour la retirer ou sur + pour en ajouter une.
# The second and third groups' headings: the keys that move the graph's
# view, then the keys that show or hide what is drawn over its line.
shortcuts-edit-graph-navigation = Navigation dans le graphique
shortcuts-edit-graph-overlays = Éléments superposés au graphique
# Rows the tables above fold into one ("Shorter / longer time window",
# "Scroll view") or leave out (the key that opens this dialog).
shortcuts-edit-help = Ouvrir l’aide des raccourcis et des gestes
shortcuts-edit-graph-shorter = Raccourcir la fenêtre de temps
shortcuts-edit-graph-longer = Allonger la fenêtre de temps
shortcuts-edit-graph-back = Faire défiler la vue vers l’arrière
shortcuts-edit-graph-forward = Faire défiler la vue vers l’avant
# One of an action's keys, a small button showing $key: what a screen
# reader says for it. Enter, Delete and Backspace are key names.
shortcuts-edit-key =
    .a11y = { $action } : { $key }. Appuyez sur Entrée pour changer cette touche, sur Supprimer ou Retour arrière pour la retirer
    .hover = Pour changer cette touche, cliquez puis appuyez sur la nouvelle. Pour la retirer, appuyez sur Suppr ou Retour arrière.
# The × joined to the right of each key's button: a click takes that key
# from the action.
shortcuts-edit-remove =
    .a11y = { $action } : retirer la touche { $key }
    .hover = Retirer cette touche
# The + button at the end of an action's keys.
shortcuts-edit-add =
    .a11y = { $action } : ajouter une touche
    .hover = Ajouter une autre touche à cette action
# The menu the + button opens on a system that has global keys: its two
# choices, with the hover of each. After either, the row waits for the key.
shortcuts-edit-add-key = Ajouter une touche
    .hover = Touche qui fonctionne quand cette fenêtre a le focus
shortcuts-edit-add-global = Ajouter un raccourci global…
    .hover = Touche qui fonctionne quand une autre application a le focus
# The second choice's hover on a desktop that picks global keys itself
# (Wayland): the row waits for nothing, the desktop shows a dialog of its
# own in which the user chooses the key.
shortcuts-edit-add-desktop =
    .hover = Touche qui fonctionne quand une autre application a le focus. L’environnement de bureau vous demande quelle touche utiliser.
# A key's button, as shortcuts-edit-key, for a global key, which shows a
# small globe before $key.
shortcuts-edit-global-key =
    .a11y = { $action } : { $key }, touche qui fonctionne quand une autre application a le focus. Appuyez sur Entrée pour la changer, sur Supprimer ou Retour arrière pour la retirer
    .hover = Cette touche fonctionne quand une autre application a le focus. Pour la changer, cliquez puis appuyez sur la nouvelle. Pour la retirer, appuyez sur Suppr ou Retour arrière.
# The same for a global key the desktop picked (Wayland): $key is that key,
# e.g. Super+Shift+E, or in the desktop's own words where the app can't read
# them, or shortcuts-key-desktop until it has said. The
# app cannot change this key itself; a click opens the desktop's own
# settings for the app's shortcuts.
shortcuts-edit-desktop-key =
    .a11y = { $action } : { $key }, touche qui fonctionne quand une autre application a le focus. Appuyez sur Entrée pour la changer dans les paramètres de raccourcis clavier du système, sur Supprimer ou Retour arrière pour la retirer
    .hover = Cette touche fonctionne quand une autre application a le focus. Cliquez pour la changer dans les paramètres de raccourcis clavier du système. Pour la retirer, appuyez sur Suppr ou Retour arrière.
# The same on a desktop that has no such settings to open, or for a key the
# desktop has not assigned: a click makes the desktop show its dialog again.
shortcuts-edit-desktop-key-ask =
    .a11y = { $action } : { $key }, touche qui fonctionne quand une autre application a le focus. Appuyez sur Entrée pour que l’environnement de bureau vous redemande la touche, sur Supprimer ou Retour arrière pour la retirer
    .hover = Cette touche fonctionne quand une autre application a le focus. Cliquez pour que l’environnement de bureau vous redemande la touche. Pour la retirer, appuyez sur Suppr ou Retour arrière.
# The ↺ button at the end of a changed row.
shortcuts-edit-reset =
    .a11y = { $action } : rétablir les touches par défaut
    .hover = Rétablir les touches par défaut de cette action
# What a key's button, or the +, reads while the editor waits for the key
# to use. Keep it short: it is a button's caption.
shortcuts-edit-press = Appuyez sur une touche…
    .a11y = { $action } : appuyez sur la touche à utiliser, Échap pour annuler
# Under the row while it waits. A mouse's side buttons are the two under
# the thumb. Esc is a key name.
shortcuts-edit-capture = Appuyez sur la touche à utiliser, ou sur un bouton latéral de la souris. Appuyez sur Échap pour annuler. Si rien ne se passe, c’est que le système se réserve cette touche.
# The same while the row waits for a global key.
shortcuts-edit-capture-global = Appuyez sur la touche à utiliser quand une autre application a le focus. Appuyez sur Échap pour annuler. Si rien ne se passe, c’est que le système se réserve cette touche.
# Under the row, when the key pressed can't be anyone's shortcut. $key is
# the key pressed. Tab and Enter are key names.
shortcuts-edit-refused-tab = { $key } fait passer d’un élément à l’autre et ne peut pas servir de raccourci.
shortcuts-edit-refused-enter = { $key } active l’élément qui a le focus et ne peut pas servir de raccourci.
# Copy, paste, undo and the like.
shortcuts-edit-refused-text = { $key } agit sur le texte des champs de saisie et ne peut pas servir de raccourci.
shortcuts-edit-refused-zoom = { $key } commande le zoom et ne peut pas servir à une autre action.
shortcuts-edit-refused-close = { $key } ferme cette boîte de dialogue ou la fenêtre et ne peut pas servir à une autre action.
shortcuts-edit-refused-quit = { $key } quitte l’application et ne peut pas servir à une autre action.
shortcuts-edit-refused-minimize = { $key } réduit la fenêtre et ne peut pas servir à une autre action.
# A side button of the mouse pressed for a global key. $key is the button,
# e.g. Mouse back.
shortcuts-edit-refused-global = { $key } est un bouton de la souris : seule une touche du clavier peut servir de raccourci global.
# Notes in a frame under a row that has a global key, shown for as long as
# they are true. $key is the global key. The first: the key works, and since
# it is one that types (a letter, Space, an arrow) no other app gets it any
# more. Ctrl and Alt are key names.
shortcuts-edit-global-typing = Tant que cette application est ouverte, aucune autre application ne reçoit la touche { $key }, qui ne peut donc plus servir à écrire ailleurs. Une touche combinée à Ctrl ou Alt, ou une touche de fonction, évite ce problème.
# The second: another app has made the key its own global key first, so
# pressing it does nothing in this app, focused or not.
shortcuts-edit-global-taken = Une autre application s’est déjà réservé la touche { $key } : cette application ne la reçoit donc pas, même quand elle a le focus. Choisissez une autre touche.
# The others: the system does not send the key to the app from elsewhere,
# and why. The key still works as an ordinary key of this window.
shortcuts-edit-global-no-key = Ce clavier n’a pas de touche { $key } que le système puisse réserver : ce raccourci ne fonctionne donc que quand cette fenêtre a le focus.
shortcuts-edit-global-failed = Le système ne réserve plus la touche { $key } : elle ne fonctionne donc que quand cette fenêtre a le focus.
shortcuts-edit-global-unsupported = Ce système ne permet pas aux applications d’avoir des raccourcis globaux : la touche { $key } ne fonctionne donc que quand cette fenêtre a le focus.
# On a desktop that decides about global keys itself (Wayland): it was asked
# for the key and has not answered yet. It usually shows the user a dialog
# of its own, which lists the keys the app asks for.
shortcuts-edit-global-pending = L’environnement de bureau doit encore confirmer la touche { $key }. Il peut afficher sa propre boîte de dialogue, où vous pouvez aussi choisir une autre touche.
# The desktop, or the user in its dialog, gave the action another key than
# the one pressed here. $key is the key that was asked for and $granted the
# key that works, e.g. Ctrl+Alt+T, or in the desktop's own words where the
# app can't read them; the key's button shows $granted.
shortcuts-edit-global-granted-as = La touche { $key } a été demandée, mais l’environnement de bureau a attribué { $granted } à la place. Vous pouvez changer cette touche dans les paramètres de raccourcis clavier du système.
# The desktop's dialog was dismissed, or the key was left out in it.
shortcuts-edit-global-denied = L’environnement de bureau n’a pas accepté la touche { $key } comme raccourci global : elle ne fonctionne donc que quand cette fenêtre a le focus. Pour la redemander, retirez-la puis ajoutez-la de nouveau.
# The same notes for a global key the desktop picks, which has no key to
# name here. The first: the desktop was asked and has not answered.
shortcuts-edit-desktop-pending = En attente de l’environnement de bureau, qui affiche sa propre boîte de dialogue pour que vous choisissiez la touche.
# Its dialog was dismissed, or the action was given no key in it.
shortcuts-edit-desktop-denied = L’environnement de bureau n’a attribué aucune touche à cette action. Cliquez sur la touche pour qu’il vous la redemande.
shortcuts-edit-desktop-failed = L’environnement de bureau ne répond plus : cette action n’a donc plus de raccourci global.
# The settings ask for a key the desktop picks, and this system has global
# keys but no desktop that picks them: the user chooses the key in this
# dialog instead.
shortcuts-edit-desktop-needs-key = Sur ce système, les raccourcis globaux se choisissent ici : cliquez sur la touche, puis appuyez sur la touche voulue.
shortcuts-edit-desktop-unsupported = Ce système ne permet pas aux applications d’avoir des raccourcis globaux : ce raccourci global est donc sans effet ici.
# A message that pops up briefly after a global key was removed on a desktop
# that picks global keys itself (Wayland): the app has let go of the key,
# but the desktop keeps a list of its own that the app cannot change.
shortcuts-edit-global-left = Les paramètres de raccourcis clavier du système peuvent encore afficher le raccourci global retiré : supprimez-le là aussi.
# A message that pops up briefly when the desktop's own dialog for a new
# global key was cancelled, or closed without a key for it (Wayland): the
# app takes the key off the action again. $action is the action's name,
# e.g. "Toggle recording".
shortcuts-edit-desktop-turned-down = L’environnement de bureau n’a attribué aucune touche à « { $action } » : le raccourci global de cette action a donc été retiré.
# Under the row, when the key pressed is another action's: $action is that
# other action's name. A question in a frame, with two buttons under it:
# first the one that changes nothing, then Replace; keep its name the same
# as shortcuts-edit-replace.
shortcuts-edit-conflict = La touche { $key } est déjà attribuée à « { $action } ». Cliquez sur Remplacer pour la lui retirer.
shortcuts-edit-replace = Remplacer
shortcuts-edit-cancel = Annuler
# The third group's heading, for the buttons on the meter itself. $model is
# the meter's name, e.g. UNI-T UT61E+.
shortcuts-edit-meter = Touches du multimètre { $model }
# The same heading while no meter is connected or picked.
shortcuts-edit-meter-any = Touches du multimètre
# Small grey text under that heading. Device is the setting where the
# meter's model is picked: write it as settings-device does.
shortcuts-edit-meter-caption = Seules les touches de ce multimètre figurent ici. Les raccourcis définis pour d’autres modèles sont conservés.
shortcuts-edit-meter-any-caption = Connectez un multimètre, ou choisissez-en un dans Appareil, pour afficher aussi les touches de ce modèle.
# A list under the groups that opens when clicked: keys saved for buttons
# the meter above does not have.
shortcuts-edit-others = Raccourcis enregistrés pour d’autres multimètres
# The button on each of its rows. $button is the button's name in the
# settings file, a lower-case word such as hold or select2.
shortcuts-edit-others-remove = Retirer
    .a11y = Retirer les raccourcis enregistrés pour la touche { $button }
# Small grey text under the list. Ctrl is a key name.
shortcuts-edit-note = Pendant la saisie d’une note, une touche sans Ctrl s’écrit dans le champ au lieu de déclencher son action.
# A button in the title row of this dialog, on the tables and on the
# editor, shown while any action's keys are not the defaults. The … says
# that a question follows. .short is the caption where the row has no room
# for the whole one.
shortcuts-reset = Réinitialiser les raccourcis…
    .short = Réinitialiser…
    .hover = Rétablir les touches par défaut de toutes les actions, après confirmation
# The prompt that button opens before anything changes: its title, its
# text, and its two buttons, first the one that changes nothing, which has
# the focus, then the one that goes ahead. Name the two differently from the
# button above and from each other.
shortcuts-reset-heading = Rétablir tous les raccourcis par défaut ?
shortcuts-reset-text = Les touches que vous avez définies seront perdues.
shortcuts-reset-keep = Garder mes touches
shortcuts-reset-confirm = Rétablir tous les raccourcis
# The message that confirms it was done.
shortcuts-reset-done = Les raccourcis par défaut sont rétablis
# The same where a global key went with them on a desktop that picks global
# keys itself (Wayland), which keeps a list of its own.
shortcuts-reset-done-desktop = Les raccourcis par défaut sont rétablis. Les paramètres de raccourcis clavier du système peuvent encore afficher les raccourcis globaux : supprimez-les là aussi.

# In a table's key column, for an action the user left without a key. Words,
# and in brackets: a dash or any other sign there reads as the name of a key.
shortcuts-no-key = (aucune touche)
# A button's hover with the keys that do the same: $text is the hover's
# sentence, e.g. Start recording, and $keys the keys as this computer writes
# them, e.g. Ctrl+R or ⌘R, or two as [ / ].
shortcuts-key-hint = { $text } ({ $keys })

## The General table: the app's own shortcuts, shown in the left column of
## the dialog when it is wide.

# The table's heading.
shortcuts-general = Général
# Ctrl+O: connects to the meter, or disconnects while connected.
shortcuts-connect = Connecter / déconnecter
# Space: pauses reading the meter, or resumes while paused.
shortcuts-pause = Mettre en pause / reprendre
# Ctrl+L: clears the graph and the Statistics panel.
shortcuts-clear = Effacer le graphique et les statistiques
# Ctrl+R: starts or stops recording.
shortcuts-record = Démarrer / arrêter l’enregistrement
# Ctrl+E: opens the dialog that saves the recording as a CSV file.
shortcuts-export = Exporter en CSV…
# The next four have no key until the user gives them one, and are listed
# here once they have: each opens the same dialog for another file, as the
# entries of the menu on the Export… button's arrow do (export-json and the
# messages after it). JSON and CSV are the file types' names.
shortcuts-export-json = Exporter en JSON…
shortcuts-export-replay = Exporter un fichier de relecture…
# Only the readings the user put a marker on.
shortcuts-export-marked-csv = Exporter les mesures marquées en CSV…
shortcuts-export-marked-json = Exporter les mesures marquées en JSON…
# Ctrl+I: opens the dialog that picks a file to open.
shortcuts-import = Importer un fichier…
# N: puts a numbered marker on the reading the meter shows now.
shortcuts-add-marker = Ajouter un marqueur sur la mesure affichée
# Ctrl+N: the same, then puts the caret in the marker's note.
shortcuts-add-marker-note = Ajouter un marqueur et écrire sa note
# Ctrl+B: steps the big meter (the reading drawn large) through off, full
# window and a minimal strip.
shortcuts-big-meter = Changer le mode grand affichage (désactivé / plein / minimal)
# Ctrl+, (⌘, on macOS): opens the settings panel under the top bar, or
# closes it.
shortcuts-settings = Afficher / masquer les paramètres
# Ctrl+T: keeps the window above other windows, or stops doing so.
shortcuts-always-on-top = Activer / désactiver Toujours visible
# The same row on Wayland, where the window can't do it and the row is
# greyed. Keep the part after the colon the same as
# settings-always-on-top.wayland and shortcuts-always-on-top-toast.
shortcuts-always-on-top-wayland = Toujours visible : non disponible sous Wayland – faites un clic droit sur la barre de titre pour garder la fenêtre au-dessus des autres
# Ctrl+D: hides or shows the window's title bar and border.
shortcuts-decorations = Afficher / masquer le cadre de la fenêtre
# F11 (Ctrl+⌘+F on macOS): fills the screen with the window, or returns.
shortcuts-fullscreen = Activer / quitter le plein écran
# ⌘M, on macOS only: minimises the window.
shortcuts-minimize = Réduire la fenêtre
# Ctrl+Plus/Minus: makes everything in the window larger or smaller.
shortcuts-zoom = Zoom avant / arrière
# Ctrl+0: returns everything to its normal size.
shortcuts-zoom-reset = Réinitialiser le zoom à 100 %
# Esc or Ctrl+W: closes this dialog.
shortcuts-close-help = Fermer cette aide
# Ctrl+Q or Ctrl+W: closes the app.
shortcuts-quit = Quitter
# After the app's own rows, one for each button of the meter the user gave
# a key to, in the editor below: the key presses that button, as a click on it
# under the reading does. $button is the button's name as the meter prints
# it (HOLD, MAX/MIN, Hz/%), never translated; the × that leaves a mode is
# named after its button, e.g. REL ×.
shortcuts-meter-press = Appuyer sur la touche { $button } du multimètre

## The two tables of keys that act on the graph, while no button or field
## has the keyboard: the keys that move its view, then, lower down, the keys
## that show or hide what is drawn over its line.

# The first table's heading.
shortcuts-graph-navigation = Navigation dans le graphique (touches)
# [ and ]: pick the next shorter or longer span of time the graph shows.
shortcuts-graph-window = Raccourcir / allonger la fenêtre de temps
# The Left and Right arrow keys: move the graph back or forward in time.
shortcuts-graph-scroll = Faire défiler la vue
# Home: shows the start of the readings.
shortcuts-graph-start = Aller au début
# End: shows the newest readings and follows them again.
shortcuts-graph-live = Revenir au direct
# Ctrl+Left and Ctrl+Right: show whatever the graph draws before or after
# the place it is at along the time axis, and pick it out for a moment: a
# marker, a trigger marker, a gap or an overload, a cursor.
shortcuts-graph-event-previous = Aller à l’événement précédent
shortcuts-graph-event-next = Aller à l’événement suivant
# Shift+Left and Shift+Right: the same for markers alone.
shortcuts-graph-marker-previous = Aller au marqueur précédent
shortcuts-graph-marker-next = Aller au marqueur suivant
# The next six have no key until the user gives them one, and are listed
# here once they have. A trigger: the mark where the line goes through a
# reference line, the "trigger markers" of the T key below.
shortcuts-graph-trigger-previous = Aller au déclencheur précédent
shortcuts-graph-trigger-next = Aller au déclencheur suivant
# A gap: a stretch with no readings. An overload: one where the meter read
# over its range.
shortcuts-graph-break-previous = Aller à l’interruption ou à la surcharge précédente
shortcuts-graph-break-next = Aller à l’interruption ou à la surcharge suivante
# The two measurement cursors, named A and B on the graph.
shortcuts-graph-cursor-a = Aller au curseur A
shortcuts-graph-cursor-b = Aller au curseur B
# The second table's heading.
shortcuts-graph-overlays = Éléments superposés au graphique (touches)
# M: shows or hides the line drawn at the mean of the readings.
shortcuts-graph-mean = Afficher / masquer la moyenne
# X: shows or hides the band between the lowest and highest readings.
shortcuts-graph-band = Afficher / masquer l’enveloppe min/max
# H: shows or hides the histogram beside the graph.
shortcuts-graph-histogram = Afficher / masquer l’histogramme
# R: shows or hides the reference lines, and puts the caret in the field
# where their values are typed.
shortcuts-graph-reference = Afficher / masquer les lignes de référence et saisir leurs valeurs
# T: shows or hides marks where the readings cross a reference line; Ref is
# the graph's chip that shows the reference lines.
shortcuts-graph-triggers = Afficher / masquer les déclencheurs (avec Réf. activé)
# C: shows or hides the two cursors that measure between points.
shortcuts-graph-cursors = Afficher / masquer les curseurs

## The Graph (mouse and touch) table: what the mouse, or a finger on a
## touchscreen, does on the graph. Each message is what the gesture does;
## its .gesture is the mouse's gesture, in the left column, and its .touch
## the finger's, on a second line under it, where both do the same. Shift and Ctrl are key names: keep them as they are, the
## way the key column spells them.

# The table's heading.
shortcuts-graph-mouse = Graphique (souris et écran tactile)
# .swipe is the same on a laptop touchpad: two fingers moved left or right
# together.
shortcuts-mouse-drag = Faire défiler l’historique vers la gauche / la droite
    .gesture = Glisser
    .swipe = Balayage à deux doigts
# The box dragged out sets both the span of time and the range of values
# shown. $shift is the Shift key's name, or ⇧ on a Mac.
shortcuts-mouse-box-zoom = Zoomer sur le rectangle tracé (temps et valeur)
    .gesture = { $shift } + glisser
# X axis: the time axis. Zooms around the mouse pointer; a pinch is two
# fingers moved apart or together on a touchscreen. $ctrl is the key's
# name: Ctrl, or Cmd or ⌘ on a Mac.
shortcuts-mouse-zoom = Zoomer sur l’axe X autour du pointeur
    .gesture = { $ctrl } + molette
    .touch = Pincer
# The wheel alone scrolls the window's panels, not the graph.
shortcuts-mouse-scroll = Faire défiler le panneau
    .gesture = Molette
# Follows the newest readings again and fits the value axis to them.
shortcuts-mouse-reset = Revenir au suivi en direct et à l’axe Y auto
    .gesture = Double-clic
    .touch = Appuyer deux fois
# While the cursors are shown (C), a click or a tap places cursor A or B on the
# reading nearest to it.
shortcuts-mouse-cursor = Placer le curseur A / B sur le point le plus proche
    .gesture = Clic (curseurs activés)
    .touch = Appuyer (curseurs activés)
# A long press is a finger held on a touchscreen. Opens a menu to add a marker, copy the reading, place the cursors, set
# reference lines or set an alarm.
shortcuts-mouse-menu = Marqueur, copie, curseurs, lignes de référence, alarme
    .gesture = Clic droit
    .touch = Appuyer de manière prolongée
# On a touchscreen only: a tap leaves the crosshair, the two lines that
# cross on a reading, and the readings shown beside it, where the finger
# was; the × beside the readings takes it away.
shortcuts-touch-pin = Garder le réticule et ses mesures à l’endroit touché (× pour les retirer)
    .gesture = Appuyer
# The minimap is the strip under the graph showing all the readings:
# dragging in it moves the view, dragging its edges resizes it.
shortcuts-mouse-minimap = Aller à un instant / redimensionner la fenêtre d’affichage
    .gesture = Glisser (minimap)

## Key names, as the key column above and every hover that names a
## shortcut write them, e.g. Ctrl+O, Esc / Ctrl+W. Use the names printed on
## keyboards in your language. On a Mac the modifiers show as ⌘ ⇧ ⌥ symbols
## where the font has them, and these names aren't used.

shortcuts-key-ctrl = Ctrl
shortcuts-key-shift = Maj
shortcuts-key-alt = Alt
# The key with the Windows logo, as Windows names it in a shortcut
# (Win+Shift+S). Shown on Windows only.
shortcuts-key-win = Win
# The same key as Linux desktops name it (Super+Shift+S). Shown on Linux
# only.
shortcuts-key-super = Super
shortcuts-key-space = Espace
shortcuts-key-escape = Échap
# The left and right arrow keys.
shortcuts-key-left = Gauche
shortcuts-key-right = Droite
shortcuts-key-home = Origine
shortcuts-key-end = Fin
# The + and - keys, named together for zooming in and out: Ctrl+Plus/Minus.
shortcuts-key-plus = Plus
shortcuts-key-minus = Moins
# The two thumb buttons on a mouse's side, which browsers use for Back and
# Forward, written where a key's name would be: Ctrl+Mouse back.
shortcuts-key-mouse-back = Précédent (souris)
shortcuts-key-mouse-forward = Suivant (souris)
# In a key's place, for a global key that the desktop picks (Wayland) and
# has not named yet. Keep it short: it is a button's caption.
shortcuts-key-desktop = Choix du système

## The notes in small grey text: one after the last table, one under the
## tables.

# Space, Escape, Up/Down, PgUp/PgDn and Home/End are key names: write them
# the way the key names above do.
shortcuts-note-focused = Quand un bouton ou une liste a le focus, Espace, les touches de direction et Origine/Fin n’agissent que sur cet élément : appuyez sur Échap pour lui retirer le focus.
# After it, while a table lists a global key: $mark is the small globe drawn
# before such a key.
shortcuts-note-global = { $mark } signale une touche qui fonctionne quand une autre application a le focus.
# Last, while some actions have no key: the tables above leave those out.
# $count is how many. The word that follows it, a link that opens the
# editor, is shortcuts-customize.
shortcuts-note-keyless =
    { $count ->
        [one] { $count } autre action n’a pas encore de touche.
       *[other] { $count } autres actions n’ont pas encore de touche.
    }
# Shown under the tables, and only while they are too tall for the
# dialog and scroll.
shortcuts-note-scroll = Haut/Bas, Pg préc/Pg suiv et Origine/Fin font défiler cette aide.

## Ctrl+T on Wayland, where a window can't put itself above the others.

# A message that pops up briefly over the window. Keep it the same as
# settings-always-on-top.wayland.
shortcuts-always-on-top-toast = Non disponible sous Wayland – faites un clic droit sur la barre de titre pour garder la fenêtre au-dessus des autres

## A key the user gave to one of the meter's buttons, pressed while there
## is no such button to press: messages that pop up briefly over the window.
## $button is the button's name as the meter prints it (HOLD, MAX/MIN, Hz/%),
## never translated; the × that leaves a mode is named after its button,
## e.g. REL ×.

# No meter is connected.
shortcuts-meter-not-connected = Connectez-vous au multimètre pour appuyer sur la touche { $button }
# The window is playing back a replay file, which no key press reaches.
shortcuts-meter-replay = Impossible d’appuyer sur la touche { $button } pendant une relecture
# Connected, but the meter has not sent its first reading yet.
shortcuts-meter-no-reading = Attendez la première mesure du multimètre pour appuyer sur la touche { $button }
# The connected meter has no button of that name.
shortcuts-meter-no-button = Ce multimètre n’a pas de touche { $button }
# The meter has the button, but only for other readings: a key offered in
# some functions only, or the × of a mode that is off.
shortcuts-meter-not-now = La touche { $button } ne s’applique pas à la mesure affichée
