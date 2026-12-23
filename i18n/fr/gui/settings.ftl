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
settings-device = Appareil :
    .a11y = Appareil
# The Device dropdown, and its first entry, when no particular meter is
# picked: each kind of meter is tried in turn.
settings-auto-detect = Détection automatique
# The Device dropdown while --device picked the meter for this session.
# $name is the meter, e.g. UNI-T UT61E+, or Auto-detect.
settings-device-pinned = { $name } (--device)
# Beside the greyed Device dropdown while a recording is played back:
# --replay is the command-line option that opened it.
settings-device-replay = (relancez sans --replay pour choisir un multimètre)
# Beside the greyed Device dropdown while the session runs on a simulated
# clock, set by command-line options for testing.
settings-device-clock = (relancez sans les options d’horloge pour choisir un multimètre)

## The Bluetooth device row: which Bluetooth adapter or meter is opened.

# The row's caption; .a11y names its dropdown for a screen reader.
# .hover-chosen is the hover while a device is chosen; $address is its
# Bluetooth address, e.g. 12:34:56:78:9A:BC.
settings-bluetooth-device = Appareil Bluetooth :
    .a11y = Appareil Bluetooth
    .hover = L’adaptateur ou le multimètre Bluetooth à ouvrir
    .hover-chosen = L’adaptateur ou le multimètre Bluetooth à ouvrir, à l’adresse { $address }
# A device in the open list, and under a "no meter found" notice, when
# another in range has the same name. $name is its name, e.g. UT-D07B;
# $address its Bluetooth address.
settings-bluetooth-device-entry = { $name } ({ $address })
# The dropdown and its first entry while no device is chosen: the first one
# in range whose name the meter is known by is opened.
settings-bluetooth-device-auto = Auto (recherche par nom)
# In the open list, while it looks for devices in range.
settings-bluetooth-device-scanning = Recherche…
# In the open list, when the scan heard no device; one that gives no name
# is never listed.
settings-bluetooth-device-none = Aucun appareil détecté à portée
# Beside the greyed dropdown while --adapter, a command-line option, names
# the device this session opens.
settings-bluetooth-device-adapter = (relancez sans --adapter pour en choisir un)
# Beside the greyed dropdown while the meter picked on the Device row is one
# that only connects through a USB cable.
settings-bluetooth-device-no-link = (le multimètre choisi sur la ligne Appareil n’a pas de liaison Bluetooth)
# Beside the greyed dropdown while Bluetooth is not searched. $setting is
# that checkbox's label, e.g. Look for Bluetooth devices.
settings-bluetooth-device-off = (cochez « { $setting } » pour en choisir un)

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
        [yes] Auto (en boucle) (--mock-mode)
       *[no] Auto (en boucle)
    }
    .hover = Parcourir tous les modes simulés
# The chip for the mode --mock-mode picked for this session. $mode is its
# name, e.g. dcv.
settings-mock-mode-pinned = { $mode } (--mock-mode)
settings-mock-mode = Mode simulé :

## How a connection is made: checkboxes on one row.

settings-auto-connect = Se connecter au démarrage
    .hover = Se connecter au multimètre au lancement de l’application
# Asking the meter its name makes it beep.
settings-device-name = Afficher le nom de l’appareil à la connexion (bip sonore)
    .hover = Demander son nom au multimètre après la connexion
# The Bluetooth checkbox while --no-bluetooth switched the search off for
# this session. $setting is the checkbox's own label, e.g. Look for
# Bluetooth devices.
settings-bluetooth-pinned = { $setting } (--no-bluetooth)
settings-bluetooth =
    .hover = Rechercher un adaptateur ou un multimètre Bluetooth à portée quand aucun câble USB ne répond. Prend effet à la prochaine connexion.

## What is kept of the readings.

settings-sample-interval = Intervalle d’échantillonnage :
# The first Sample interval chip; the others are durations, e.g. 300ms or 2s.
settings-interval-every-reading = Chaque mesure
    .hover = Conserver chaque mesure du multimètre, à son propre rythme
# The other Sample interval chips' hover. $unit is second for exactly one
# second, seconds for a whole number of seconds and ms otherwise; $n is how
# many seconds or milliseconds. s and ms are unit symbols.
settings-interval-chip =
    .hover =
        { $unit ->
            [second] Au plus une mesure par seconde : la plus proche de chaque top
            [seconds] Au plus une mesure toutes les { $n } s : la plus proche de chaque top
           *[ms] Au plus une mesure toutes les { $n } ms : la plus proche de chaque top
        }

settings-buffer-size = Taille du tampon :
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
                    [one] Conserver jusqu’à { $samples } échantillon dans le graphique et pour l’export ({ $memory }, environ { $span } à 10 mesures par seconde). Un enregistrement arrêté, s’il est conservé, peut occuper autant de mémoire en plus
                   *[other] Conserver jusqu’à { $samples } échantillons dans le graphique et pour l’export ({ $memory }, environ { $span } à 10 mesures par seconde). Un enregistrement arrêté, s’il est conservé, peut occuper autant de mémoire en plus
                }
           *[interval]
                { $count ->
                    [one] Conserver jusqu’à { $samples } échantillon dans le graphique et pour l’export ({ $memory }, environ { $span } à l’intervalle d’échantillonnage actuel). Un enregistrement arrêté, s’il est conservé, peut occuper autant de mémoire en plus
                   *[other] Conserver jusqu’à { $samples } échantillons dans le graphique et pour l’export ({ $memory }, environ { $span } à l’intervalle d’échantillonnage actuel). Un enregistrement arrêté, s’il est conservé, peut occuper autant de mémoire en plus
                }
        }
# After the Buffer size chips: what the picked size costs. $memory is the
# memory it takes, e.g. ≈194 MB; $span how long it lasts, e.g. 14 h.
settings-buffer-cost = ({ $memory }, environ { $span })

## The Layout section: the window has one, two or three columns by its
## width, and each number of columns has a layout of its own, a list of the
## panels by column. A panel's row has an up and a down arrow, which move
## it, and a checkbox with its name, which shows or hides it.

# The section's heading, which opens it.
layout-heading = Disposition
# After the heading while the section is closed. $count is how many
# columns the window has now, 1 to 3; $panels lists the panels shown, a
# " | " between columns, e.g. Reading · Statistics | Graph · Recording.
layout-heading-caption =
    { $count ->
        [one] { $count } colonne à cette largeur : { $panels }
       *[other] { $count } colonnes à cette largeur : { $panels }
    }
# Under the three layouts' tabs. $window is the window's width, $two and
# $three the widths from which it has two and three columns, all in
# points, e.g. 812.
layout-widths = Cette fenêtre fait { $window } pt de large : 2 colonnes à partir de { $two } pt, 3 à partir de { $three } pt.
# A layout's tab, which shows its panels. $count is its number of
# columns, 1 to 3.
layout-columns =
    { $count ->
        [one] { $count } colonne
       *[other] { $count } colonnes
    }
# What a screen reader says of the tab of the layout the window is drawn
# with now, which shows a dot after its name. $count as in layout-columns.
layout-columns-in-use =
    { $count ->
        [one] { $count } colonne, disposition actuelle
       *[other] { $count } colonnes, disposition actuelle
    }
# The hover of that tab.
layout-in-use =
    .hover = Disposition utilisée à la largeur actuelle de la fenêtre
# Over a column's panels in a layout of two or three columns. $number
# counts from the left, from 1.
layout-column = Colonne { $number }
# Under the heading of a column no panel is in. An arrow on a
# neighbouring column's panel moves it here.
layout-column-empty = Vide
# The reading panel's name, and the hover of its checkbox, which is ticked
# and cannot be changed.
layout-reading = Mesure
    .hover = La mesure est toujours affichée
settings-graph = Graphique
    .hover = Afficher l’évolution des mesures sur un graphique défilant
# σ is the standard deviation, as the Statistics panel writes it.
settings-statistics = Statistiques
    .hover = Afficher Min / Max / Moyenne / σ / intégrale
settings-recording = Enregistrement
    .hover = Afficher les commandes d’enregistrement et le journal des échantillons
# $fields is hidden for the Specifications panel's name in a layout's
# list, shown for the caption of the row of checkboxes for its fields,
# which follow it.
settings-specs =
    { $fields ->
        [shown] Spécifications :
       *[hidden] Spécifications
    }
    .hover = Afficher la précision et la résolution du mode actuel
# The six-dot handle at the end of a panel's row: dragged to move the
# panel, or moved by the arrow keys while it has the focus. What a screen
# reader says of it names the panel and its place: $panel is the panel's
# name, e.g. Statistics, $column counts the columns from the left, $row
# the panels down the column and $rows is how many the column holds.
layout-move =
    .hover = Faites glisser le panneau pour le déplacer, ou utilisez les touches de direction
    .a11y = Déplacer le panneau { $panel } avec les touches de direction : colonne { $column }, position { $row } sur { $rows }
# The sizes on the Reading row, 100% to 300%: how large the reading is
# drawn in this layout. $pct is the size in percent, e.g. 150.
layout-reading-size =
    .hover = Taille d’affichage de la mesure, limitée par la largeur de sa colonne
    .a11y = Taille de la mesure : { $pct } %
# What a screen reader says after a panel is moved. $panel, $column, $row
# and $rows as in layout-move.
layout-moved = Panneau { $panel } : colonne { $column }, position { $row } sur { $rows }
# Under a layout that shows neither the graph nor the recording.
layout-big-meter = Sans le graphique ni l’enregistrement, la mesure occupe toute la fenêtre, avec les spécifications et les statistiques en dessous.
# Before three buttons, 1, 2 and 3: how many columns a window as wide as
# this one has. $count is the button's number.
layout-use-here = Colonnes à cette largeur :
    .hover =
        { $count ->
            [one] { $count } colonne dans une fenêtre de cette largeur
           *[other] { $count } colonnes dans une fenêtre de cette largeur
        }
# At the foot of the section.
layout-reset = Réinitialiser les dispositions
    .hover = Rétablir les panneaux, les colonnes et les largeurs par défaut
layout-reset-toast = Dispositions réinitialisées

## What the Specifications panel shows: a row of checkboxes after the
## Layout section.

# The Specifications fields, as that panel names them.
settings-specs-resolution = Résolution
    .hover = Afficher la résolution dans les spécifications
settings-specs-accuracy = Précision
    .hover = Afficher la précision dans les spécifications
# Input Z is the input impedance.
settings-specs-input-z = Impédance d’entrée
    .hover = Afficher l’impédance d’entrée dans le panneau Spécifications complet
settings-specs-notes = Notes
    .hover = Afficher les notes du manuel dans le panneau Spécifications complet

## The window.

# The Language row's caption, shown once the app speaks more than one
# language. In every language but English, keep the English word in
# parentheses after yours, e.g. Langue (Language):, so someone who can't
# read the window can still find the row. .a11y names its dropdown for a
# screen reader, in your word alone.
settings-language = Langue (Language) :
    .a11y = Langue
    .hover = La langue de l’interface
# The dropdown's first entry: the window speaks the system's language.
# $language is the language that is, by its name in itself, e.g. Français
# or 简体中文. The other entries are each language's name in itself, kept
# as they are.
settings-language-system = Système ({ $language })
    .hover = Suivre la langue du système
# Weak text after your language's name in the dropdown while no native
# speaker has reviewed it yet. Shown only next to your own language's name,
# whatever language the window speaks, so its speakers can read it: e.g.
# Português (Brasil)  tradução automática.
settings-language-machine-translated = traduction automatique
# A screen reader's name for that entry, also in your language whatever the
# window speaks. $language is your language's name in itself, e.g.
# Português (Brasil).
settings-language-machine-translated-entry = { $language }, traduction automatique
# The weak line under the Language row while such a language is spoken,
# then a link that opens the translators' guide on GitHub in the web
# browser; ↗ marks a link.
settings-language-unreviewed = Traduction automatique, pas encore relue.
settings-language-review-link = Aider à la relire ↗
    .hover = Ouvrir le guide des traducteurs sur GitHub
# A toast when Chinese is picked and the computer has no font for it. It
# is always shown in English, which the app's own fonts draw: no need to
# translate it.
settings-language-no-chinese-font = No font for Chinese characters was found. Install a Simplified Chinese font, such as Noto Sans CJK SC, then restart dmm-gui.
# The same toast when Japanese is picked. Always shown in English too: no
# need to translate it.
settings-language-no-japanese-font = No font for Japanese characters was found. Install a Japanese font, such as Noto Sans CJK JP, then restart dmm-gui.

# The Zoom chips are percentages, e.g. 150%.
settings-zoom = Zoom :
# A Zoom chip's hover. $level is its scale in percent, e.g. 150; $step the
# keys that step the zoom.
settings-zoom-chip =
    .hover = Afficher l’interface à { $level } % ({ $step } pour ajuster par paliers)
# The 100% chip's hover. $reset is the keys that go back to 100%, $step
# those that step the zoom.
settings-zoom-reset-chip =
    .hover = Afficher l’interface à 100 % ({ $reset }, ou { $step } pour ajuster par paliers)
# How roomy the buttons are, after Firefox's Density setting: Compact fits
# more on screen, Touch makes every button a finger-sized target. Neither
# changes the text size, which is Zoom's.
settings-density = Densité :
    .hover = Compacte affiche plus d’éléments à l’écran, Tactile agrandit les boutons pour les utiliser au doigt
settings-density-compact = Compacte
settings-density-touch = Tactile
# On Android only, in place of the two checkboxes below: hides the bars
# Android draws at the screen's edges, with the clock and the navigation
# buttons.
settings-full-screen = Plein écran
    .hover = Masquer les barres d’état et de navigation : un balayage depuis le bord de l’écran les fait réapparaître
# Window decorations are the title bar and border.
settings-hide-decorations = Masquer le cadre de la fenêtre
    .hover = Fenêtre sans cadre
# On Wayland the checkbox is greyed: .wayland is its hover there, and
# settings-always-on-top-wayland the note beside it. Keep both the same as
# shortcuts-always-on-top-toast, which Ctrl+T shows there.
settings-always-on-top = Toujours visible
    .hover = Garder la fenêtre au-dessus des autres fenêtres
    .wayland = Non disponible sous Wayland – faites un clic droit sur la barre de titre pour garder la fenêtre au-dessus des autres
# The note after the greyed checkbox on Wayland, in small grey text.
settings-always-on-top-wayland = (Non disponible sous Wayland – faites un clic droit sur la barre de titre pour garder la fenêtre au-dessus des autres)
# The row that opens the keyboard shortcut editor, the shortcut help's
# Customize… view. Not shown on Android. .a11y names its button for a
# screen reader, which hears it without the caption.
settings-shortcuts = Raccourcis :
settings-shortcuts-customize = Personnaliser…
    .hover = Choisir la touche de chaque action
    .a11y = Personnaliser les raccourcis clavier

## The update check, in builds downloaded from GitHub.

settings-check-updates = Rechercher les nouvelles versions
    .hover = Une fois par jour, demander à GitHub si une nouvelle version est sortie. GitHub voit votre adresse IP, mais aucune information sur votre multimètre n’est envoyée.
# The link the top bar shows when a newer release is out; ↗ marks a link.
# $version is the release, e.g. v0.10.0.
settings-update-release = { $version } disponible ↗
# The same for a newer nightly build, which has no version number.
settings-update-dev = Version de développement plus récente ↗
# Its shorter form, when the top bar is short of room.
settings-update-dev-short = Mise à jour ↗

## How a screen reader hears the reading change.

# A screen reader speaks the reading each time it changes; this row sets how
# often at most. Its chips are durations like the Sample interval row's,
# Every reading taking that row's first chip's label, then Never.
settings-announce = Annonces du lecteur d’écran :
settings-announce-every-reading =
    .hover = Annoncer chaque nouvelle mesure. Un lecteur d’écran peut s’interrompre quand les mesures arrivent plus vite qu’il ne les lit.
# The duration chips' hover. $n is a whole number of seconds.
settings-announce-chip =
    .hover =
        { $n ->
            [one] Annoncer la mesure au plus une fois par seconde. Un changement de mode est annoncé aussitôt.
           *[other] Annoncer la mesure au plus une fois toutes les { $n } secondes. Un changement de mode est annoncé aussitôt.
        }
settings-announce-never = Jamais
    .hover = Ne pas annoncer les mesures quand elles changent. Une perte de connexion est toujours annoncée.
# A checkbox at the end of the same row, or under it when the row wraps.
# Focus is keyboard focus, or where the screen reader's cursor is.
settings-announce-focused = Seulement quand la mesure a le focus
    .hover = Annoncer la mesure, au rythme choisi, seulement quand le lecteur d’écran se trouve dessus. La touche Tab permet d’y accéder.

## How the graph's lines look, the last row.

settings-graph-lines = Courbes :
# Sub-value lines are the extra traces a meter that shows several values
# at once draws beside the main one.
settings-graph-lines-patterned = À motifs
    .hover = Valeurs secondaires en tirets et en pointillés, reconnaissables même sans la couleur
settings-graph-lines-solid = Pleines
    .hover = Lignes continues, distinguées par la couleur et la légende

## A toast at launch, when the settings file was there but could not be
## loaded: the window opens with the default settings.

# The file could not be understood, so a copy of it was kept before it is
# written over. $path is the copy's full path, e.g.
# /home/ana/.config/dmm-tools/settings.json.bad.
settings-load-failed-kept = Impossible de lire votre fichier de paramètres : les valeurs par défaut sont utilisées. Une copie de ce fichier est conservée sous { $path }.
# The file could not be opened at all. $path is its full path, e.g.
# /home/ana/.config/dmm-tools/settings.json.
settings-load-failed = Impossible de lire votre fichier de paramètres { $path } : les valeurs par défaut sont utilisées.
