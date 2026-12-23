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
    .about = Herramienta de línea de comandos para multímetros digitales USB y Bluetooth
# dmm-cli --lang
dmm-cli--lang =
    .help = Idioma de los mensajes y de la ayuda, o `system` para el del sistema. Si se omite, se usa `language` del archivo de configuración (se define con 'dmm-cli config' o en la fila Idioma de dmm-gui) y, si no, el idioma del sistema
# dmm-cli list
list =
    .about = Mostrar los cables USB conectados y los adaptadores y multímetros Bluetooth al alcance
# dmm-cli info
info =
    .about = Conectar y mostrar la información del dispositivo
# dmm-cli read
read =
    .about = Leer mediciones de forma continua
# dmm-cli read --interval-ms
read--interval-ms =
    .help = Conservar como máximo una lectura por intervalo, en milisegundos (0 = cada lectura que produce el multímetro)
# dmm-cli read --format
# .value-… says what that value does, in --help's list of values.
read--format =
    .help = Formato de salida [predeterminado: text, o el que indique la extensión de -o]
    .value-replay = Las tramas del propio multímetro, para que --replay las reproduzca
# dmm-cli read --output
read--output =
    .help = Archivo de salida (stdout si no se especifica). Si se indica sin nombre, se le da uno a partir del multímetro, su modo y la hora de inicio de la ejecución
# dmm-cli read --marked-only
read--marked-only =
    .help = Escribir solo las lecturas que tengan un marcador, ya venga este de un archivo de --import o --replay, ya lo agregue una alarma (--alarm-high/-low). Si no hay ninguna lectura marcada, no se escribe nada
# dmm-cli read --count
read--count =
    .help = Número de lecturas (0 = ilimitado: hasta Ctrl+C o el final de un archivo de --replay)
# dmm-cli read --no-reconnect
read--no-reconnect =
    .help = Terminar la ejecución si se pierde el enlace con el multímetro, sin intentar reconectar
# dmm-cli read --integrate
read--integrate =
    .help = Mostrar la integral acumulada en el tiempo (carga para los modos de corriente, V·s para la tensión)
# dmm-cli read --scale
read--scale =
    .help = Multiplicar la lectura, tomada en unidades base (V, A, Ω, …), por FACTOR. Para una pinza de 10 mV/A, usa --scale 100; para una sonda 100:1, --scale 100
# dmm-cli read --offset
read--offset =
    .help = Sumar VALUE después de escalar (32 con --scale 1.8 convierte °C en °F)
# dmm-cli read --unit
read--unit =
    .help = Mostrar la lectura escalada con esta unidad en lugar de la unidad base del multímetro. El número no se convierte: el prefijo lo da --scale, así que para leer en mA una pinza de 10 mV/A, usa --scale 100000 --unit mA
# dmm-cli read --alarm-high
read--alarm-high =
    .help = Avisar cuando la lectura supere VALUE, en unidades base (V, A, Ω, …) o, si la lectura está escalada, en la unidad de --unit. Con una unidad (4980mV, 10kohm), la alarma además solo vigila las lecturas de esa magnitud; un prefijo sin unidad (4.7k) solo multiplica el valor
# dmm-cli read --alarm-low
read--alarm-low =
    .help = Avisar cuando la lectura baje de VALUE, en las mismas unidades que --alarm-high
# dmm-cli read --alarm-hysteresis
read--alarm-hysteresis =
    .help = Cuánto debe alejarse una lectura del límite, ya en el lado permitido, antes de que ese mismo límite vuelva a activar la alarma: un valor en la unidad de los límites, o un porcentaje del límite (`1%`) [predeterminado: unas pocas cuentas del último dígito del multímetro]
# dmm-cli read --alarm-bell
read--alarm-bell =
    .help = Hacer sonar la campana de la consola en cada alarma
# dmm-cli read --replay
read--replay =
    .help = Reproducir un archivo escrito por --format replay en lugar de abrir un multímetro; termina al llegar al final del archivo
# dmm-cli read --import
read--import =
    .help = Leer un archivo exportado (CSV, JSON o de reproducción) en lugar de abrir un multímetro, sin esperar, para convertirlo o mostrar su resumen
# dmm-cli command
command =
    .about = Enviar al multímetro un comando equivalente a presionar un botón. Sin argumentos, muestra los comandos disponibles del dispositivo seleccionado
# dmm-cli command <ACTION>
command--action =
    .help = Nombre del comando (omítelo para ver los comandos disponibles)
# dmm-cli get
get =
    .about = Mostrar a qué valores se pueden cambiar los ajustes del multímetro desde su estado actual. Si se omite el argumento, muestra todos los ajustes que ofrecen opciones
# dmm-cli get <SETTING>
get--setting =
    .help = Ajuste que mostrar (omítelo para verlos todos)
# dmm-cli get --format
get--format =
    .help = Formato de salida
# dmm-cli set
set =
    .about = Cambiar un ajuste del multímetro sin tocarlo. Si se omite el valor, muestra a cuáles se puede cambiar ese ajuste desde el estado actual
# dmm-cli set <SETTING>
set--setting =
    .help = Ajuste que cambiar
# dmm-cli set <CHOICE>
set--choice =
    .help = Etiqueta del valor, o un fragmento que la identifique sin ambigüedad, tal como aparece en la lista (omite el valor para verla)
# dmm-cli debug
debug =
    .about = Modo de volcado hexadecimal sin procesar para depurar protocolos
# dmm-cli debug --count
debug--count =
    .help = Número de peticiones que enviar (0 = ilimitado)
# dmm-cli debug --interval-ms
debug--interval-ms =
    .help = Conservar como máximo una lectura por intervalo, en milisegundos (0 = cada lectura)
# dmm-cli config
config =
    .about = Mostrar o cambiar la configuración guardada, compartida con dmm-gui
# dmm-cli config show
config-show =
    .about = Mostrar la configuración guardada y la ubicación de su archivo
# dmm-cli config show --all
config-show--all =
    .help = Mostrar también los ajustes propios de dmm-gui, tal como figuran en el archivo
# dmm-cli config get
config-get =
    .about = Mostrar solo el valor guardado de un ajuste, para usarlo en un script. Si el ajuste no está guardado, no muestra nada y termina con el código de salida 1; si no se puede leer el archivo de configuración, termina con el código 2
# dmm-cli config get <KEY>
config-get--key =
    .help = Ajuste que mostrar
# dmm-cli config set
config-set =
    .about = Guardar un ajuste. Cierra primero dmm-gui, ya que dmm-gui sobrescribe el archivo con su propia copia
# dmm-cli config set device_family
config-set-device_family =
    .about = Multímetro que abrir cuando no se indica --device
# dmm-cli config set device_family <DEVICE>
config-set-device_family--device =
    .help = Un identificador de dispositivo como los que acepta --device, o `auto` para detectar el multímetro conectado
# dmm-cli config set bluetooth
config-set-bluetooth =
    .about = Búsqueda de adaptadores y multímetros Bluetooth
# dmm-cli config set bluetooth <SEARCH>
config-set-bluetooth--search =
    .help = `on` para buscarlos, `off` para usar solo cables
# dmm-cli config set mock_mode
config-set-mock_mode =
    .about = Modo de medición en el que se fija el dispositivo simulado
# dmm-cli config set mock_mode <MOCK_MODE>
config-set-mock_mode--mock-mode =
    .help = Un modo simulado como los que acepta --mock-mode
# dmm-cli config set language
config-set-language =
    .about = Idioma de los mensajes y de la ayuda
# dmm-cli config set language <LANG>
config-set-language--language =
    .help = Un idioma como los que acepta --lang, o `system` para el del sistema
# dmm-cli config set bluetooth_device
config-set-bluetooth_device =
    .about = Dispositivo Bluetooth que abrir en lugar del primero que se reconozca por su nombre
# dmm-cli config set bluetooth_device <ADDRESS>
config-set-bluetooth_device--address =
    .help = La dirección del dispositivo, tal como la muestra `dmm-cli list`
# dmm-cli config unset
config-unset =
    .about = Quitar un ajuste guardado y restablecer su valor predeterminado
# dmm-cli config unset <KEY>
config-unset--key =
    .help = Ajuste que quitar
# dmm-cli completions
completions =
    .about = Generar el autocompletado para el shell
# dmm-cli completions <SHELL>
completions--shell =
    .help = Shell para el que generar el autocompletado
# dmm-cli capture
capture =
    .about = Captura guiada del protocolo para informes de errores y verificación
# dmm-cli capture --output
capture--output =
    .help = Archivo de salida (predeterminado: capture-<device>.yaml)
# dmm-cli capture --steps
capture--steps =
    .help = Ejecutar solo pasos concretos (identificadores separados por comas, p. ej. "dcmv,temp,duty")
# dmm-cli capture --unverified
capture--unverified =
    .help = Ejecutar solo los pasos aún no confirmados con hardware real, además de las capturas adicionales libres
# dmm-cli capture --plan
capture--plan =
    .help = Ejecutar los pasos de un archivo de plan publicado en la incidencia del multímetro, en lugar de los de la lista propia del dispositivo
# dmm-cli capture --sniff
capture--sniff =
    .help = No confiar en nada de lo que dice el analizador: detectar los pasos por cambios en los bytes sin procesar y confirmar cada uno
# dmm-cli capture --no-drive
capture--no-drive =
    .help = No dejar que la herramienta ajuste por sí misma los rangos y los indicadores después de cada paso de modo
# dmm-cli capture --settle
capture--settle =
    .help = Esperar MS antes de muestrear cada paso, para lecturas que tardan en estabilizarse
# dmm-cli capture --list-steps
capture--list-steps =
    .help = Mostrar todos los identificadores de paso disponibles y salir
# dmm-cli capture --format
capture--format =
    .help = Cómo muestra --list-steps la lista (md es la lista de comprobación de la incidencia)
# dmm-cli capture --export-instructions
capture--export-instructions =
    .help = Escribir las instrucciones de los pasos en FILE, para traducirlas y usarlas con --instructions, y salir
# dmm-cli capture --instructions
capture--instructions =
    .help = Mostrar las instrucciones de los pasos de FILE, traducidas a partir de lo que escribió --export-instructions
