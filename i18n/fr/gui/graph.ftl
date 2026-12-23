### The graph (assets/gui-wide-layout.webp, assets/gui-graph-series.webp,
### assets/gui-graph-histogram.webp): the rows of chips over it, the
### plot with its hover readout and the labels it draws on its lines, the
### histogram beside or under it, the minimap under it, and the menu its
### right-click opens.
###
### A sample is one reading the meter sent; the plotted series is the reading
### the graph draws, the meter's main reading or one of the other values it
### sends (a sub-value, e.g. Frequency or T2); a trace is a series' line. The
### chips sit in tight rows, so keep their labels short. Series names
### ($series) are the meter's own labels, e.g. T2 or Frequency, and units
### ($unit) are symbols, e.g. V or Hz: phrase around them.

## The first row of chips over the graph.

# The chips 5s, 10s, 30s, 1m, 5m and 10m, which pick how much time the graph
# shows; they have no text of their own. $window is the chip's own label, e.g.
# 30s.
graph-window =
    .hover = Afficher les derniers échantillons sur { $window }
# The same choice as one list, in place of the chips on a row too narrow for
# them. Its text is the window shown, e.g. 1m.
graph-window-list =
    .hover = Durée affichée sur le graphique
    .a11y = Fenêtre de temps
# A chip, lit while the graph follows the newest samples; dragging the graph
# turns it off. Keep it short; it is set in small capitals.
graph-live = DIRECT
    .hover = Suivre les échantillons les plus récents (se désactive pendant le défilement)
# The chip for the Y (vertical) axis while its bounds are typed in: Y is the
# axis, Fixed the mode. Clicking it switches to Y:Auto.
graph-y-fixed = Y:fixe
    .hover = Axe Y à bornes fixes : cliquez pour l’ajuster aux données visibles
# The same chip while the Y axis fits the visible readings by itself.
graph-y-auto = Y:auto
    .hover = Axe Y ajusté aux données visibles : cliquez pour saisir des bornes fixes
# The first of the two small fields after Y:Fixed. The text shows greyed
# inside the field while it is empty; the field is about 50 pixels wide.
graph-y-min = Min. de l’axe Y
    .hover = Borne inférieure de l’axe Y fixe
# The second field after Y:Fixed, as graph-y-min.
graph-y-max = Max. de l’axe Y
    .hover = Borne supérieure de l’axe Y fixe
# A button that undoes zooming and panning. "Double-click graph" is the
# gesture that does the same. The second hover shows while it is greyed
# out: "live" is the LIVE chip, "auto-Y" the Y:Auto chip.
graph-reset-zoom = Réinitialiser le zoom
    .hover = Revenir au suivi en direct et à l’axe Y automatique (double-clic sur le graphique)
    .hover-disabled = La vue par défaut est déjà affichée : direct et Y automatique

## The second row, only for meters that send more than one value: Plot:,
## the series the graph plots, then Show:, the traces drawn beside it, each
## in a box of its own. Each box holds one chip per series, labelled with
## the series' name.

# The caption at the start of the first box.
graph-plot = Tracer :
# A Plot: or Show: chip's text where the meter's series are in more than one
# unit: $series is the series' name, e.g. Frequency, $unit its unit, e.g. Hz.
graph-chip-with-unit = { $series } ({ $unit })
# The Plot: chip for the meter's main reading while the meter has no name
# for it; its text also names that reading's trace in the hover and on the
# Show: chip. .a11y is the chip's name for a screen reader, which tells it
# apart from the Show: chip of the same series.
graph-plot-main = Principale
    .hover = Tracer la mesure principale du multimètre
    .a11y = Tracer la mesure principale
# The Plot: chip for the meter's main reading, which the meter calls
# $series, e.g. T1.
graph-plot-main-named =
    .hover = Tracer la mesure { $series } du multimètre
# A Plot: chip for another value the meter sends: $series is its name, e.g.
# Frequency, $unit its unit, e.g. Hz. The .a11y is also that of the main
# reading's chip when the meter names it.
graph-plot-series =
    .hover = Tracer la valeur secondaire { $series } ({ $unit })
    .a11y = Tracer { $series }
# The caption at the start of the second box.
graph-show = Afficher :
# A Show: chip, which draws or hides a trace beside the plotted series:
# $series is its name. $state is full when the graph already has $max axes
# in other units (the chip is greyed out; $max is 4), narrow when the window
# is too narrow for the trace's own axis, shown while it is drawn, hidden
# while it is not. .a11y is its name for a screen reader.
graph-show-chip =
    .hover =
        { $state ->
            [full] { $max } unités au maximum : masquez-en une pour afficher la courbe { $series }
            [narrow] Élargissez la fenêtre pour afficher l’axe de la courbe { $series }, ou cliquez pour la masquer
            [shown] Masquer la courbe { $series }
           *[hidden] Afficher la courbe { $series } en plus de la série tracée
        }
    .a11y = Afficher la courbe { $series }

## The last row: what the graph draws over the trace.

# A chip that draws a line at the mean (average) of the readings in view.
graph-mean = Moyenne
    .hover = Tracer une ligne horizontale à la moyenne des échantillons visibles
# A chip that draws a shaded band between the lowest and highest readings
# over a sliding window of time.
graph-envelope = Min/Max
    .hover = Tracer une bande ombrée entre le min. et le max. glissants
# The small field after Min/Max, about 30 pixels wide: how many seconds the
# band's window spans. The text shows greyed inside the field while it is
# empty; "s" after the field is the symbol for seconds.
graph-envelope-window = Fenêtre Min/Max en secondes
    .hover = Taille de la fenêtre (en secondes) servant au calcul de l’enveloppe Min/Max
# A chip that shows a histogram, bars of how many readings fell at each
# value, beside or under the graph. $state is hidden while the plotted
# trace itself is switched off, so the histogram has nothing to show;
# shown otherwise.
graph-histogram = Histogramme
    .hover =
        { $state ->
            [hidden] Affichez la courbe tracée pour voir son histogramme, ou cliquez pour le désactiver
           *[shown] Afficher la répartition des mesures visibles
        }
# A chip that draws reference lines: horizontal lines at the values typed
# in the field after it. Short for reference.
graph-ref = Réf.
    .hover = Tracer des lignes de référence horizontales aux valeurs du champ suivant
# The field after Ref, about 120 pixels wide. The text shows greyed inside
# the field while it is empty; the numbers in the hover are an example of
# what to type, kept as they are.
graph-ref-values = Valeurs
    .hover = Valeurs de référence, avec une unité ou dans celle du tracé (p. ex. 3.3, 5 V, 4.7k)
# Lines added to the reference values' hover, one for each value that draws
# no line. $entry is the value as typed ("abc").
graph-ref-not-a-number = { $entry } : ce n’est pas un nombre
# $entry is the value as typed, with a word after it that is no unit ("3 x").
graph-ref-unknown-unit = { $entry } : unité inconnue
# $entry is the value as typed ("5 V"), in a unit of another quantity than the
# graph shows; $unit is that quantity's unit ("V"), on whose readings it draws.
graph-ref-other-quantity = { $entry } : ligne tracée sur les mesures en { $unit }
# $entry is a number typed while a reading without a unit (a transistor's
# gain) was plotted, now that one with a unit is.
graph-ref-other-quantity-unitless = { $entry } : ligne tracée sur les mesures sans unité
# A chip, after the reference values, that marks where the trace crosses a
# reference line.
graph-triggers = Déclencheurs
    .hover = Marquer les points où le signal franchit une ligne de référence
# A chip that lets clicks on the graph place two vertical lines, A and B,
# and measure between them.
graph-cursors = Curseurs
    .hover = Cliquer sur le graphique pour placer deux curseurs
# Small text after Cursors until both are placed.
graph-cursors-hint = placez les curseurs sur le graphique

## The plot: what it says while it is empty, the readout by the pointer,
## the labels on its lines, and the flags of markers along its bottom edge.

# In the middle of the plot while it is empty and no meter is connected,
# in small greyed text on one line: keep it short. .a11y is the same for a
# screen reader, the last of the plot's sentences (see
# graph-plot-a11y-no-data), with its full stop.
graph-empty-no-meter = Connectez un multimètre pour tracer ses mesures
    .a11y = Connectez un multimètre pour tracer ses mesures.
# The same while a meter is connecting or connected and has sent no reading
# yet, or after Clear.
graph-empty-waiting = En attente de la première mesure
    .a11y = En attente de la première mesure.

# The × button on the readout of a crosshair that a tap on a touchscreen
# left on the plot: it takes the crosshair and the readout away. Its name
# for a screen reader.
graph-unpin =
    .a11y = Retirer le réticule
# The readout by the pointer, under the time, inside a stretch where the
# meter read over range (showed OL).
graph-hover-overload = surcharge
# The same, with several series listed: $series is the plotted series'
# name.
graph-hover-overload-series = { $series } : surcharge
# One series' row in the readout when several are listed: $series is its
# name, e.g. T2; $value a number; $unit its unit, e.g. V.
graph-hover-series = { $series } : { $value } { $unit }
# The label at the right end of the Mean line. $value is the mean with its
# unit, e.g. 4.5045 V.
graph-mean-line = Moyenne : { $value }
# A marker's flag (a numbered tag under its line) when hovered, and its name
# for a screen reader; a click opens the note. $number is the marker's
# number.
graph-marker-flag = Écrire la note du marqueur { $number }
# What a screen reader says when a key jumps the graph to a marker, which
# the plot then picks out: the marker's number, $number, with its note when
# it has one. $note is what the user wrote.
graph-landed-marker = Marqueur { $number }
# The same for a marker with a note: $number, then $note.
graph-landed-marker-note = Marqueur { $number } : { $note }
# The same for the other things a key jumps to. A gap: a stretch of the
# graph with no readings.
graph-landed-gap = Interruption des mesures
# A stretch where the meter read over its range.
graph-landed-overload = Surcharge
# A trigger marker: a point where the line goes up, or down, through a
# reference line.
graph-landed-trigger-rising = Déclencheur, franchissement vers le haut
graph-landed-trigger-falling = Déclencheur, franchissement vers le bas
# One of the two measurement cursors: $cursor is its letter, A or B.
graph-landed-cursor = Curseur { $cursor }
# Shown for a moment when the key for the previous or the next marker finds
# none that way: the graph stays where it is.
graph-no-marker-before = Aucun marqueur avant ce point
graph-no-marker-after = Aucun marqueur après ce point
# The same for the keys that go to a trigger marker, to a gap
# or an overload, and to whichever of all these comes next.
graph-no-trigger-before = Aucun déclencheur avant ce point
graph-no-trigger-after = Aucun déclencheur après ce point
graph-no-break-before = Aucune interruption ni surcharge avant ce point
graph-no-break-after = Aucune interruption ni surcharge après ce point
graph-no-event-before = Aucun événement avant ce point
graph-no-event-after = Aucun événement après ce point

## What a screen reader hears of the plot: the sentences below, one after
## the other, in this order. Each ends with its own full stop.

# Between two of the sentences.
graph-plot-a11y-separator = {" "}
# The first sentence.
graph-plot-a11y-title = Tracé des mesures.
# The first sentence when the plotted series has a name: $series, e.g. T2.
graph-plot-a11y-title-series = Tracé des mesures de { $series }.
# How much time the plot shows: $seconds is a whole number of seconds.
graph-plot-a11y-window =
    { $seconds ->
        [one] Fenêtre de { $seconds } seconde.
       *[other] Fenêtre de { $seconds } secondes.
    }
# The range of the left axis: $min is a number, $max a number with the
# plotted unit (reading-spoken-amount), e.g. 5.000 volts, or a bare number.
graph-plot-a11y-y-axis = Axe Y de { $min } à { $max }.
# $count is how many samples the graph holds.
graph-plot-a11y-samples =
    { $count ->
        [one] { $count } échantillon.
       *[other] { $count } échantillons.
    }
# Only when other traces are drawn beside the plotted series: $series lists
# them, separated by graph-plot-a11y-also-separator; each is a name, or
# graph-plot-a11y-also-axis.
graph-plot-a11y-also = Le tracé affiche aussi { $series }.
# Between two traces in graph-plot-a11y-also.
graph-plot-a11y-also-separator = {", "}
# One trace in graph-plot-a11y-also, drawn against an axis of its own on the
# right: $series is its name, $unit its unit, e.g. Hz.
graph-plot-a11y-also-axis = { $series } en { $unit } sur un axe à droite
# Only with markers on the readings in view: $count is how many.
graph-plot-a11y-markers =
    { $count ->
        [one] { $count } marqueur visible.
       *[other] { $count } marqueurs visibles.
    }
# Whether the plot follows the newest samples ($state is live) or stays
# where it was panned to (paused). Lowercase in English, as it was written.
graph-plot-a11y-state =
    { $state ->
        [live] en direct.
       *[paused] en pause.
    }
# The last sentence: $value is the meter's last reading as it showed it,
# with its unit (reading-spoken-amount), e.g. 1.6112 volts.
graph-plot-a11y-reading = dernière mesure : { $value }.
# The last sentence while the meter reads over range (shows OL).
graph-plot-a11y-over-range = actuellement hors plage.
# The last sentence before any reading, where the plot shows neither
# graph-empty-no-meter nor graph-empty-waiting.
graph-plot-a11y-no-data = aucune donnée.

## The histogram, beside the plot or under the minimap.

# The bar's range in its hover, and in graph-histogram-a11y-most: from
# $low, a number, to $high, a number with its unit: 3.299 V in the hover,
# 3.299 volts spoken (reading-spoken-amount).
graph-histogram-range = { $low } à { $high }
# A bar when hovered. $range is the values it spans, e.g. "3.200 to 3.299
# V" (see graph-histogram-range); $count how many readings in view fall
# there; $percent what share of them, a number with one decimal.
graph-histogram-bin =
    .hover =
        { $count ->
            [one] { $range } : { $count } mesure ({ $percent }%)
           *[other] { $range } : { $count } mesures ({ $percent }%)
        }
# The line under it while both cursors are placed: the readings from cursor
# A to cursor B (A–B) in that bar. $count and $percent as above.
graph-histogram-bin-interval =
    .hover =
        { $count ->
            [one] A–B : { $count } mesure ({ $percent }%)
           *[other] A–B : { $count } mesures ({ $percent }%)
        }
# The divider between the plot and the histogram beside it, which is
# dragged sideways to resize it: its name for a screen reader. Left/Right
# are the arrow keys.
graph-histogram-divider-side =
    .a11y = Redimensionner l’histogramme (Gauche/Droite pour ajuster)
# The divider over the histogram under the minimap, dragged up or down.
# Up/Down are the arrow keys.
graph-histogram-divider-below =
    .a11y = Redimensionner l’histogramme (Haut/Bas pour ajuster)

## What a screen reader hears of the histogram, one sentence among the
## plot's: graph-histogram-a11y, then the phrases after it, each after
## graph-histogram-a11y-separator (graph-histogram-a11y-interval after
## graph-histogram-a11y-interval-separator), in graph-histogram-a11y-sentence.

# The sentence: $clauses is graph-histogram-a11y and the phrases after it.
graph-histogram-a11y-sentence = { $clauses }.
# Between two phrases.
graph-histogram-a11y-separator = {", "}
# Before graph-histogram-a11y-interval.
graph-histogram-a11y-interval-separator = {" ; "}
# $count is how many readings are in view.
graph-histogram-a11y =
    { $count ->
        [one] Histogramme de { $count } mesure visible
       *[other] Histogramme de { $count } mesures visibles
    }
# After graph-histogram-a11y, and after graph-histogram-a11y-interval: how
# far the readings spread. $value is a number with its unit
# (reading-spoken-amount), e.g. 0.002 volts.
graph-histogram-a11y-sd = écart-type de { $value }
# The bar holding the most readings: $range is its values (see
# graph-histogram-range), $count how many it holds.
graph-histogram-a11y-most = valeurs les plus fréquentes de { $range } ({ $count })
# How many readings in view were over range (OL). $count is that number.
graph-histogram-a11y-over-range =
    { $count ->
        [one] { $count } hors plage
       *[other] { $count } hors plage
    }
# How many readings in view lie above and below the Y axis' ends, out of
# the histogram's reach. $above and $below are those numbers.
graph-histogram-a11y-beyond = { $above } au-dessus et { $below } en dessous de l’axe
# While both cursors are placed: $count is how many samples lie between
# them.
graph-histogram-a11y-interval =
    { $count ->
        [one] { $count } mesure entre les curseurs
       *[other] { $count } mesures entre les curseurs
    }

## The minimap: the strip under the graph showing every sample kept, with
## brackets around the part the graph shows.

# The hover, and its name for a screen reader. Left/Right are the arrow
# keys.
graph-minimap =
    .hover = Minimap : cliquez ou faites glisser pour faire défiler, faites glisser les bords des crochets pour redimensionner la vue
    .a11y = Minimap du graphique : cliquez ou faites glisser pour parcourir la chronologie (Gauche/Droite pour faire défiler), faites glisser les bords des crochets pour redimensionner la fenêtre d’affichage

## The menu a right-click on the plot, its axes or a marker's flag opens:
## what can be done to the reading nearest the click, under a heading
## naming it, then what can be done at the height clicked, under a heading
## naming that. Each entry's .a11y is its name for a screen reader, which
## does not read the headings. A cursor is one of the two vertical lines
## Cursors places, A and B ($cursor); a reference line is one the Ref chip
## draws; a marker is a numbered flag on a reading, with a note; the mean
## is the line the Mean chip draws at the readings' average.

# The heading when no reading is in view, and the hover of the entries
# greyed out then.
graph-menu-no-reading = Aucune mesure visible
# The heading over the reading's entries. $time is the reading's time on the
# graph, e.g. 35.0 s, drawn in a stronger colour.
graph-menu-reading-heading = Mesure à { $time }
# The heading over the height's entries. $height is the height clicked, a
# number with its unit, e.g. 3.29 V, drawn in a stronger colour.
graph-menu-height-heading = À { $height }
# Puts a marker on the reading. $reading is some, with $time the reading's
# time, e.g. 35.0 s; none while no reading is in view (the entry is greyed
# out).
graph-menu-mark = Marquer
    .a11y =
        { $reading ->
            [some] Marquer la mesure à { $time }
           *[none] Marquer une mesure
        }
# Copies the reading while none is in view (greyed out).
graph-menu-copy = Copier
# Copies the reading: $digits are its digits as the meter showed them and
# its unit, e.g. 3.249 V.
graph-menu-copy-digits = Copier { $digits }
# Deletes the marker under the pointer, or the one whose flag was
# right-clicked. $number is its number.
graph-menu-delete-marker = Supprimer le marqueur { $number }
# Puts the first cursor on the reading, while none is placed. $reading and
# $time are as for Mark.
graph-menu-put-cursor = Placer un curseur
    .a11y =
        { $reading ->
            [some] Placer un curseur sur la mesure à { $time }
           *[none] Placer un curseur sur une mesure
        }
# Puts the cursor not yet placed, $cursor, on the reading. $reading and
# $time are as for Mark.
graph-menu-put-cursor-named = Placer le curseur { $cursor }
    .a11y =
        { $reading ->
            [some] Placer le curseur { $cursor } sur la mesure à { $time }
           *[none] Placer le curseur { $cursor } sur une mesure
        }
# Moves cursor $cursor, already placed, to the reading. $reading and $time
# are as for Mark.
graph-menu-move-cursor = Déplacer le curseur { $cursor }
    .a11y =
        { $reading ->
            [some] Déplacer le curseur { $cursor } sur la mesure à { $time }
           *[none] Déplacer le curseur { $cursor } sur une mesure
        }
# Removes the cursor under the pointer, $cursor.
graph-menu-remove-cursor = Retirer le curseur { $cursor }
# Removes both cursors and turns Cursors off.
graph-menu-remove-cursors = Retirer les curseurs
# Draws a reference line at the height clicked, $height (see
# graph-menu-height-heading).
graph-menu-add-ref = Ajouter une ligne de référence
    .a11y = Ajouter une ligne de référence à { $height }
# Removes the reference line under the pointer, at $height, a number with
# its unit.
graph-menu-remove-ref = Retirer la ligne de référence à { $height }
# Hides the mean's line, under the pointer, as its chip does.
graph-menu-hide-mean = Masquer la moyenne
# Sets one of the alarm's two limits at the height clicked: $side is high
# for the upper limit, low for the lower. The alarm, set up beside the
# reading, warns when a reading goes past a limit. $height as above.
graph-menu-set-alarm =
    { $side ->
        [high] Définir la limite haute d’alarme
       *[low] Définir la limite basse d’alarme
    }
    .a11y =
        { $side ->
            [high] Définir la limite haute d’alarme à { $height }
           *[low] Définir la limite basse d’alarme à { $height }
        }
# Removes the alarm limit whose line is under the pointer; $side as above.
graph-menu-remove-alarm =
    { $side ->
        [high] Retirer la limite haute d’alarme
       *[low] Retirer la limite basse d’alarme
    }
