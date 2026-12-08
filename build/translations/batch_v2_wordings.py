"""Tin Pan 2: merged wordings, counts with their noun forms, shorter empty states, guide fixes and upload progress."""
import json

known = json.load(open("TinPan/Localization/translations.json", encoding="utf-8"))


def changed(part_of_key, english, others):
    """A long text with words changed: its translations, changed only where the (old, new) pairs say.

    `english` is the pairs for the key; `others` has the pairs for Romanian, Ukrainian and Spanish. Every old
    text must be there exactly once (or as many times as a third number says)."""
    def swap(text, pairs):
        for pair in pairs:
            old, new, times = pair if len(pair) == 3 else (*pair, 1)
            assert text.count(old) == times, (old, text.count(old))
            text = text.replace(old, new)
        return text

    new_keys = [k for k in known if part_of_key in k and all(p[1] in k for p in english)]
    if new_keys:
        # Merged already (a rerun).
        return new_keys[0], known[new_keys[0]]
    keys = [k for k in known if part_of_key in k and all(p[0] in k for p in english)]
    assert len(keys) == 1, (part_of_key, len(keys))
    return swap(keys[0], english), [swap(text, pairs) for text, pairs in zip(known[keys[0]], others)]


T = dict([
    changed("Alt or F10: the menu bar. Every command is in it", [("the buttons on each page work", "the buttons on each tab work")], [
        [("butoanele de pe fiecare pagină merg", "butoanele din fiecare filă merg")],
        [("кнопки на кожній сторінці працюють", "кнопки на кожній вкладці працюють")],
        [("los botones de cada página funcionan", "los botones de cada pestaña funcionan")],
    ]),
    changed("Playback menu, Audio output: choose the output songs play on", [("the Windows default", "the system default", 2)], [
        [("ieșirea implicită Windows", "ieșirea implicită a sistemului", 2)],
        [("типовий вихід Windows", "типовий вихід системи", 2)],
        [("la predeterminada de Windows", "la predeterminada del sistema", 2)],
    ]),
    changed("Enter: play.\nSpace: pause or resume.", [("the app offers Suno's own download instead", "Tin Pan offers Suno's own download instead")], [
        [("aplicația îți oferă descărcarea Suno", "Tin Pan îți oferă descărcarea Suno")],
        [("програма пропонує завантаження через Suno", "Tin Pan пропонує завантаження через Suno")],
        [("la app te ofrece la descarga de Suno", "Tin Pan te ofrece la descarga de Suno")],
    ]),
    changed("In every song list (the Library, a playlist's songs", [("Trending and song windows)", "Trending and the other lists in the Discover tab)")], [
        [("În tendințe și ferestrele cu melodii)", "În tendințe și celelalte liste din fila Descoperă)")],
        [("У тренді та вікна з піснями)", "У тренді та інші списки у вкладці Відкриття)")],
        [("Tendencias y las ventanas de canciones)", "Tendencias y las demás listas de la pestaña Descubrir)")],
    ]),
    changed("opens this window, which stays open beside the Library", [("New song on the Library page", "New song on the Library tab"), ("the app passes it itself", "Tin Pan passes it itself")], [
        [("pe pagina Bibliotecă", "în fila Bibliotecă"), ("aplicația trece singură de el", "Tin Pan trece singur de el")],
        [("на сторінці «Бібліотека»", "на вкладці «Бібліотека»"), ("програма проходить її сама", "Tin Pan проходить її сам")],
        [("en la página Biblioteca", "en la pestaña Biblioteca"), ("la app lo pasa sola", "Tin Pan lo pasa solo")],
    ]),
    changed("Sign in opens Suno's own sign-in page", [("or the same as Windows.", "or the same as your system.")], [
        [("ori aceeași ca Windows.", "ori aceeași ca a sistemului.")],
        [("або як у Windows.", "або як у системі.")],
        [("o el mismo que Windows.", "o el mismo que el sistema.")],
    ]),
    # Tin Pan 1's text, which says what happens to WMA files; Tin Pan 2 converts them on Windows only.
    changed("Library menu, Upload a song (Alt+U on the Library", [
        ("(Alt+U on the Library page)", "(Alt+U on the Library tab)"),
        ("; WMA and other files Windows can play are converted to M4A first.", "; on Windows, WMA files are converted to M4A first."),
    ], [
        [("(Alt+C în pagina Bibliotecă)", "(Alt+C în fila Bibliotecă)"), ("; WMA și alte fișiere pe care Windows le poate reda sunt întâi convertite în M4A.", "; pe Windows, fișierele WMA sunt întâi convertite în M4A.")],
        [("(Alt+Н на сторінці «Бібліотека»)", "(Alt+Н на вкладці «Бібліотека»)"), ("; WMA та інші файли, які може відтворити Windows, спершу перетворюються на M4A.", "; у Windows файли WMA спершу перетворюються на M4A.")],
        [("(Alt+U en la página Biblioteca)", "(Alt+U en la pestaña Biblioteca)"), ("; WMA y otros archivos que Windows puede reproducir se convierten primero a M4A.", "; en Windows, los archivos WMA se convierten primero a M4A.")],
    ]),
    changed("In the Create window, Takes makes 1, 2, 3 or 5 takes at once", [("the Cover, Extend, Remaster and Use as inspiration forms, changes", "the Cover, Extend and Use as inspiration forms, changes")], [
        [("Cover, Extinde, Remasterizează și Folosește ca inspirație, schimbă", "Cover, Extinde și Folosește ca inspirație, schimbă")],
        [("«Кавер», «Продовжити», «Ремастер» і «Взяти за натхнення» замінює", "«Кавер», «Продовжити» і «Взяти за натхнення» замінює")],
        [("Cover, Extender, Remasterizar y Usar de inspiración, cambia", "Cover, Extender y Usar de inspiración, cambia")],
    ]),
    changed("Contact the author lists Ernesto's email", [("your Windows user name is taken out first.", "your user name is taken out first.")], [
        [("numele de utilizator Windows este eliminat", "numele de utilizator este eliminat")],
        [("ім’я користувача Windows спершу", "ім’я користувача спершу")],
        [("nombre de usuario de Windows.", "nombre de usuario.")],
    ]),
    changed("Tin Pan also checks by itself when it starts and every 6 hours", [("swaps in the new TinPan.exe and opens it again", "swaps in the new version and opens it again")], [
        [("pune noul TinPan.exe în locul celui vechi și îl redeschide", "pune noua versiune în locul celei vechi și îl redeschide")],
        [("замінює TinPan.exe новим і знову відкриває", "замінює його новою версією і знову відкриває")],
        [("pone el nuevo TinPan.exe en su lugar y lo vuelve a abrir", "pone la nueva versión en su lugar y lo vuelve a abrir")],
    ]),
])

T.update({
    # The same sentence as "That song isn't on Suno anymore.", spelled as the other texts spell it.
    "That song isn't on Suno any more.": ["Melodia aceea nu mai e pe Suno.", "Цієї пісні вже немає на Suno.", "Esa canción ya no está en Suno."],

    # Words that had no translation.
    "sounds": ["sunete", "звуки", "sonidos"],
    "From": ["De la", "Від", "Desde"],
    "To": ["Până la", "До", "Hasta"],
    "Automatic (system language)": ["Automat (limba sistemului)", "Автоматично (мова системи)", "Automático (idioma del sistema)"],

    # Counts with their noun forms.
    "Making {0} song. You'll hear when it's ready.|Making {0} songs. You'll hear when they're ready.": [
        "Se face {0} melodie. Vei auzi când e gata.|Se fac {0} melodii. Vei auzi când sunt gata.|Se fac {0} de melodii. Vei auzi când sunt gata.",
        "Створюю {0} пісню. Ви почуєте, коли вона буде готова.|Створюю {0} пісні. Ви почуєте, коли вони будуть готові.|Створюю {0} пісень. Ви почуєте, коли вони будуть готові.",
        "Creando {0} canción. Oirás cuando esté lista.|Creando {0} canciones. Oirás cuando estén listas.",
    ],
    "Starting {0} ({1}).": ["Se pornesc {0} ({1}).", "Запускаю {0} ({1}).", "Iniciando {0} ({1})."],
    "{0} take|{0} takes": ["{0} dublă|{0} duble|{0} de duble", "{0} дубль|{0} дублі|{0} дублів", "{0} toma|{0} tomas"],
    "{0} follower|{0} followers": ["{0} urmăritor|{0} urmăritori|{0} de urmăritori", "{0} підписник|{0} підписники|{0} підписників", "{0} seguidor|{0} seguidores"],
    "Suno is training {0} on {1}. It joins your model list when it's ready.": [
        "Suno antrenează {0} pe {1}. Apare în lista ta de modele când e gata.",
        "Suno навчає {0} ({1}). Вона з'явиться у вашому списку моделей, коли буде готова.",
        "Suno está entrenando {0} con {1}. Se sumará a tu lista de modelos cuando esté listo.",
    ],
    "This one earns {0} credit.|This one earns {0} credits.": [
        "Aceasta aduce {0} credit.|Aceasta aduce {0} credite.|Aceasta aduce {0} de credite.",
        "Це завдання дає {0} кредит.|Це завдання дає {0} кредити.|Це завдання дає {0} кредитів.",
        "Esta da {0} crédito.|Esta da {0} créditos.",
    ],
    "Suno counts it as 1 of your {0} download left.|Suno counts it as 1 of your {0} downloads left.": [
        "Suno o socotește ca singura descărcare rămasă ({0}).|Suno o socotește ca 1 din cele {0} descărcări rămase.|Suno o socotește ca 1 din cele {0} de descărcări rămase.",
        "Suno зарахує її як 1 з {0} завантаження, що залишилося.|Suno зарахує її як 1 з {0} завантажень, що залишилися.|Suno зарахує її як 1 з {0} завантажень, що залишилися.",
        "Suno la cuenta como tu única descarga restante ({0}).|Suno la cuenta como 1 de tus {0} descargas restantes.",
    ],

    # Empty lists say only that they're empty.
    "You have no personas yet.": ["Încă nu ai persona.", "У вас ще немає персон.", "Aún no tienes personas."],
    "No stems have been made from {0} yet.": ["Încă nu s-au făcut stem-uri din {0}.", "Зі {0} ще не зроблено стемів.", "Aún no se han hecho stems de {0}."],

    # Premier upload and batch edit progress: "part" throughout, "turned down", and a period at the end.
    "Suno says too many requests. Trying part {0} again in {1}.": [
        "Suno spune că sunt prea multe cereri. Partea {0} se reîncearcă peste {1}.",
        "Suno каже, що забагато запитів. До нової спроби частини {0}: {1}.",
        "Suno dice que hay demasiadas solicitudes. La parte {0} se reintenta en {1}.",
    ],
    "{0} second|{0} seconds": ["{0} secundă|{0} secunde|{0} de secunde", "{0} секунда|{0} секунди|{0} секунд", "{0} segundo|{0} segundos"],
    "Uploading part {0} of {1}.": ["Se încarcă partea {0} din {1}.", "Надсилаю частину {0} із {1}.", "Subiendo la parte {0} de {1}."],
    "Suno turned down part {0}. Trying it again at {1} seconds long.": [
        "Suno a refuzat partea {0}. Se reîncearcă cu o lungime de {1} secunde.",
        "Suno відхилив частину {0}. Пробую ще раз із тривалістю {1} с.",
        "Suno rechazó la parte {0}. Se reintenta con {1} segundos de duración.",
    ],
    "Suno turned down the audio at {0}. Skipping that part and carrying on.": [
        "Suno a refuzat sunetul de la {0}. Partea aceea se sare și încărcarea continuă.",
        "Suno відхилив аудіо на {0}. Пропускаю цю частину й надсилаю далі.",
        "Suno rechazó el audio en {0}. Se salta esa parte y la subida sigue.",
    ],
    "Suno turned down every part of the audio.": [
        "Suno a refuzat toate părțile sunetului.",
        "Suno відхилив усі частини аудіо.",
        "Suno rechazó todas las partes del audio.",
    ],
    "All parts uploaded; {0} that Suno turned down was skipped.|All parts uploaded; {0} that Suno turned down were skipped.": [
        "Toate părțile s-au încărcat; {0} parte refuzată de Suno a fost sărită.|Toate părțile s-au încărcat; {0} părți refuzate de Suno au fost sărite.|Toate părțile s-au încărcat; {0} de părți refuzate de Suno au fost sărite.",
        "Усі частини надіслано; {0} частину, яку відхилив Suno, пропущено.|Усі частини надіслано; {0} частини, які відхилив Suno, пропущено.|Усі частини надіслано; {0} частин, які відхилив Suno, пропущено.",
        "Todas las partes subidas; se saltó {0} que Suno rechazó.|Todas las partes subidas; se saltaron {0} que Suno rechazó.",
    ],
    "Arranging the song in Suno Studio.": ["Se aranjează melodia în Suno Studio.", "Упорядковую пісню в Suno Studio.", "Organizando la canción en Suno Studio."],
    "Updating song {0} of {1}.": ["Se actualizează melodia {0} din {1}.", "Оновлюю пісню {0} із {1}.", "Actualizando la canción {0} de {1}."],
})
